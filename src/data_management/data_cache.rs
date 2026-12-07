use rustc_hash::FxHashMap;
use crate::data_management::constants_cache::ConstantsCache;
use crate::numerical::lookup_table::TableRegistry;
use crate::model_inputs::dynamic_input::OptimizedExpressionNode;
use crate::tid::utils::{u64_to_iso_datetime_string, u64_to_year_month_day_and_seconds};
use crate::timeseries::Timeseries;

/// Flat arena for expression runtime state: program locals now; ring buffers,
/// deques, and accumulators for the stateful builtins in later phases (per
/// structured_expressions_architecture.md §1).
///
/// Regions are allocated at lowering time — each program or stateful call
/// instance receives an `(offset, len)` range baked into its lowered node —
/// and the whole arena resets to its init template in two memcpys at run
/// start. Hot-path access is a plain indexed read/write; all bookkeeping is
/// load-time.
#[derive(Default, Clone, Debug)]
pub struct ExprStateArena {
    /// f64 state: locals slots, ring-buffer storage, accumulators.
    pub f: Vec<f64>,
    /// usize state: ring heads, deque indices, last-advanced step guards.
    pub u: Vec<usize>,
    /// Templates: the arena's contents at run start.
    init_f: Vec<f64>,
    init_u: Vec<usize>,
}

impl ExprStateArena {
    /// Allocate a region of f64 state, returning its offset. `init` is both
    /// the initial contents and the value restored on every `reset()`.
    pub fn alloc_f(&mut self, init: &[f64]) -> usize {
        let offset = self.init_f.len();
        self.init_f.extend_from_slice(init);
        self.f.extend_from_slice(init);
        offset
    }

    /// Allocate a region of usize state, returning its offset.
    pub fn alloc_u(&mut self, init: &[usize]) -> usize {
        let offset = self.init_u.len();
        self.init_u.extend_from_slice(init);
        self.u.extend_from_slice(init);
        offset
    }

    /// Restore every region to its init template. Called at run start.
    pub fn reset(&mut self) {
        self.f.copy_from_slice(&self.init_f);
        self.u.copy_from_slice(&self.init_u);
    }

    /// Discard all regions. Called when the model is (re)configured, in the
    /// same lifecycle position as the series wipe in `DataCache::initialize`.
    pub fn clear(&mut self) {
        self.f.clear();
        self.u.clear();
        self.init_f.clear();
        self.init_u.clear();
    }
}

/// What the cache keeps for counting lookbacks and for holding part of a run
/// at a time. None of it is read for each value or for each step. It is kept
/// out of `DataCache` itself because making that struct larger slowed runs
/// that do not stream by about 0.2%, with no more instructions run
/// (ADR-0028).
#[derive(Default, Clone)]
struct Window {
    /// The furthest back that any expression in the model reads a series, in
    /// steps, and the furthest forward. An offset is a whole number written in
    /// the expression, so both are known once the model's expressions are
    /// built. They only grow: replacing an expression with one that reaches
    /// less far leaves them as they were, which keeps more than is needed and
    /// never less.
    max_lookback: usize,
    max_lookahead: usize,

    /// The value of `step_in_series` at which every series is full, and the
    /// oldest steps must be released before the run goes on. It is 0 while
    /// each series holds the whole run.
    full_at: usize,

    /// The number of steps released each time the series fill.
    steps_released_at_a_time: usize,

    /// The step of the run that the first value of each series is for.
    first_step_held: usize,

    /// The series that were known in full before the run, which are the
    /// inputs and the outputs that name a static property. While part of the
    /// run is held, each is kept whole here and the cache's own series holds
    /// the steps around the current one. `is_held_whole` is the same fact for
    /// each series index.
    held_whole: Vec<(usize, Vec<f64>)>,
    is_held_whole: Vec<bool>,

    /// The indices of the series that `set_series_values` has filled, which
    /// is how a series comes to be known in full before the run.
    known_in_full: Vec<usize>,
}

/// Run-constant expression subtrees, read at load, run start and in
/// `set_param`, never for a step.
#[derive(Default, Clone)]
pub struct Hoisted {
    /// Each subtree and the expr_state slot its value lives in.
    pub entries: Vec<(usize, OptimizedExpressionNode)>,

    /// For each constant index, the `entries` that read it.
    by_const: FxHashMap<usize, Vec<usize>>,

    /// Constants and static-property versions the values were computed from
    /// (see `hoisted_is_current`).
    from: (u64, u64),
}

// Fields are grouped for reading, hot then cold; the order sets no layout.
// With the default repr, rustc chooses the offsets (per ADR-0004 §3.4).
#[derive(Default)]
#[derive(Clone)]
pub struct DataCache {
    series: Vec<Timeseries>,

    /// The number of steps since the start of the run. It is a clock as well
    /// as a count: moving-window functions and once-a-step guards compare
    /// against it (ADR-0027 §7). Read it freely, and change it only through
    /// `set_current_step` and `increment_current_step`.
    pub current_step: usize,

    /// Where the current step's value sits in each series. Every read and
    /// write of a value within a timestep goes by this and not by
    /// `current_step`. The two are equal while each series holds the whole
    /// run from its first step.
    step_in_series: usize,

    pub start_timestamp: u64,
    pub current_timestamp: u64,
    pub step_size: u64,

    // These vars for model components (incl nodes) to use if they need to know the date
    timestamp_year: i32,
    timestamp_month: u32,
    timestamp_day: u32,
    timestamp_seconds: u32, //seconds past midnight

    // Calendar-boundary flags for the sim.* namespace (structured_expressions_design.md §7).
    // Each is true when this step's calendar field differs from the previous step's,
    // and at step 0 (run start counts as a boundary). Recomputed once per step in
    // update_calendar_flags so expressions never recompute a calendar fact
    // (ADR-0004 §3.5).
    new_day: bool,
    new_month: bool,
    new_year: bool,

    /// Set at expression lowering when any sim.new_* flag is referenced, so
    /// update_calendar_flags only computes the flags for models that read
    /// them. Public so flag-machinery unit tests can opt in explicitly.
    pub needs_calendar_flags: bool,

    /// Expression runtime state (program locals; stateful-builtin state).
    /// Slot ranges are allocated during expression lowering. Hot for models
    /// using programs or stateful functions; the Vec headers live here, the
    /// slots on the heap.
    pub expr_state: ExprStateArena,

    /// Constants cache. Expression subtrees built only from constants are
    /// hoisted: a direct write here reaches them at the next run start, or
    /// after `refresh_hoisted` (`set_param` refreshes them itself). Debug
    /// builds panic on evaluating a stale hoisted value.
    pub constants: ConstantsCache,

    /// Static properties cache - internal index for expression resolution
    pub static_properties: ConstantsCache,

    // --- Cold from here down: touched at load/initialise, not per step ---

    pub series_name: Vec<String>,
    pub is_critical: Vec<bool>,

    /// Read by an expression as a series computed during the run
    /// (`node.*`, `var.*`, `acc.*`, `ras.*`).
    pub referenced_by_expression: Vec<bool>,

    /// Claimed by the node recorder or var block that writes it.
    pub has_writer: Vec<bool>,

    /// Case-insensitive name -> index lookup (keys lowercased). Mirrors
    /// series_name so that series resolution - which nodes do for every
    /// recorder on every initialise, and the optimiser once per evaluation -
    /// is O(1) instead of a linear scan over every series name.
    name_lookup: FxHashMap<String, usize>,

    /// Named lookup tables ([table.*] sections), resolved by expressions at
    /// model load. Arc-shared, so cloning the cache is cheap.
    pub tables: TableRegistry,

    /// User-defined functions ([fn] section), inlined into expressions at
    /// lowering. Arc-shared defs, so cloning the cache is cheap.
    pub fns: crate::functions::fn_registry::FnRegistry,

    /// Everything that is read only at load, between stretches of a run or
    /// on a cold path. It is behind a pointer so that the fields a step reads
    /// keep the places they had before a run could stream.
    window: Box<Window>,

    /// Run-constant expression subtrees; recomputed at every run start
    /// (refresh_hoisted). Behind a pointer: no step reads it (ADR-0028).
    pub hoisted: Box<Hoisted>,
}


/*
==========
DATA CACHE
==========

The data cache is an amalgamation of the input data, result manager and function variable manager.

Everything in the data cache is a timeseries. Every series has equivalent accessibility regardless
of where the data comes from (a timeseries input, model result, or function result). Nodes access
series based on the name during initialisation, and subsequently by integer. An optional offset
specifies the temporal offset, if you don’t want today’s value. Anything more complex (e.g. maximum
value over last 365 days) needs to be done using a function.

==========================
About dates and timestamps
==========================

For the benefit of simplicity and speed, I think I want all series in the data_cache to have the
same shape. This means they all have the same start date, and length. By having it like this, I
don’t need to worry about the timestamps for each series. The data cache can know what index we are
up to simply counting the timesteps.

One implication of this is that loading data in is probably a two-step process:
   (1) Read the data files into timeseries and then,
   (2) copy the relevant values into the data cache.
That is fine as an initial implementation.

The data_cache should keep track of the number of model steps that have passed, and the timestamp
(integer representation). Nodes can get these values from the data_cache if they ever need them.

==========
Data names
==========

The names of series in the data cache must be unique. These names (maybe I should refer to them as
“data paths”) may only contain alphanumeric chars (a-z and 0-9), periods (.), and underscores
(_). They must begin with an alphabetical character (a-z) and must not have multiple periods in
succession (e.g. ..). This should give us the ability to have conceptual folders using periods as
the delimiter.

Note: we should be similarly restrictive with node names, disallowing "." so that node names may be
used within a data path without interfering with the syntax for folder structure.
 */
impl DataCache {

    /*
    Constructor
    */
    pub fn new() -> DataCache {
        DataCache {
            constants: ConstantsCache::new(),
            ..Default::default()
        }
    }


    /*
    Delete all recorders (including data) from the result manager, and set the starting
    date for 
     */
    pub fn initialize(&mut self, start_timestamp: u64) {
        self.series = vec![];
        self.series_name = vec![];
        self.is_critical = vec![];
        self.referenced_by_expression = vec![];
        self.has_writer = vec![];
        self.name_lookup.clear();
        self.expr_state.clear();
        self.window.max_lookback = 0;
        self.window.max_lookahead = 0;
        self.window.full_at = 0;
        self.window.steps_released_at_a_time = 0;
        self.window.first_step_held = 0;
        self.window.held_whole.clear();
        self.window.is_held_whole.clear();
        self.window.known_in_full.clear();
        self.hoisted.entries.clear();
        self.hoisted.by_const.clear();

        // Set up the timing
        self.start_timestamp = start_timestamp;
        self.set_current_step(0); //Reset the step counter to 0

        // Validate the constants cache
        if let Err(s) = self.constants.assert_all_constants_have_assigned_values() {
            panic!("{}", s);
        }
    }


    /*
    This updates:
      - current_timestamp on the basis of the start_timestamp, current_step, and step_size
      - timestamp_year, timestamp_month, timestamp_day, timestamp_seconds
     */
    fn update_current_timestamp(&mut self) {
        // Capture the previous call's decomposed date before overwriting it, so
        // the calendar-boundary flags can compare against it.
        let (prev_year, prev_month, prev_day) =
            (self.timestamp_year, self.timestamp_month, self.timestamp_day);

        self.current_timestamp = self.start_timestamp + self.step_size * self.current_step as u64;
        (self.timestamp_year, self.timestamp_month, self.timestamp_day, self.timestamp_seconds) =
            u64_to_year_month_day_and_seconds(self.current_timestamp);

        self.update_calendar_flags(prev_year, prev_month, prev_day);
    }

    /// Sets new_year, new_month and new_day by comparing the date now held
    /// with the previous step's.
    #[inline(always)]
    fn update_calendar_flags(&mut self, prev_year: i32, prev_month: u32, prev_day: u32) {
        // Calendar-boundary flags (structured_expressions_design.md §7). Step 0 is
        // an implicit boundary — the run start always counts. This makes the flags
        // independent of any stale prev values left over from a previous run, since
        // every run begins at set_current_step(0).
        // Calendar-boundary flags cost ~5% of a lean model's step (measured on
        // 1_sacramento_long, July 2026), so only models that actually lowered
        // a sim.new_* reference pay for them — for everyone else this branch
        // predicts never-taken.
        if self.needs_calendar_flags {
            if self.current_step == 0 {
                self.new_year = true;
                self.new_month = true;
                self.new_day = true;
            } else {
                self.new_year = self.timestamp_year != prev_year;
                self.new_month = self.new_year || self.timestamp_month != prev_month;
                self.new_day = self.new_month || self.timestamp_day != prev_day;
            }
        }
    }


    /*
    Set the step counter.
    This updates:
      - current_step which counts the model steps (from 0)
      - current_timestamp
     */
    pub fn set_current_step(&mut self, value: usize) {
        // The place in the series is counted from the first step they hold,
        // which is the first step of the run unless steps have been released.
        debug_assert!(value >= self.window.first_step_held, "a step that was released cannot be gone back to");
        self.current_step = value;
        self.step_in_series = value - self.window.first_step_held;
        self.update_current_timestamp();
    }

    /// Recompute every hoisted run-constant subtree into its slot. Called at
    /// run start, after the expression-state reset: constants may have
    /// changed since the last run (the optimiser sets them between runs).
    /// A caller that writes `constants` directly (not through `set_param`)
    /// and evaluates without a run must call this first; debug builds check.
    pub fn refresh_hoisted(&mut self) {
        // By index, so a panicking evaluation cannot leave the list taken.
        for i in 0..self.hoisted.entries.len() {
            self.refresh_hoisted_entry(i);
        }
        self.hoisted.from = self.hoisted_sources();
    }

    fn refresh_hoisted_entry(&mut self, i: usize) {
        let value = self.hoisted.entries[i].1.evaluate(self);
        let slot = self.hoisted.entries[i].0;
        self.expr_state.f[slot] = value;
    }

    /// Register a hoisted subtree, whose value is already in `slot`.
    pub fn push_hoisted(&mut self, slot: usize, node: OptimizedExpressionNode) {
        let entry = self.hoisted.entries.len();
        node.for_each_constant_ref(&mut |idx| {
            let entries = self.hoisted.by_const.entry(idx).or_default();
            if entries.last() != Some(&entry) {
                entries.push(entry);
            }
        });
        self.hoisted.entries.push((slot, node));
    }

    /// Were the hoisted values computed from the constants and static
    /// properties as they are now?
    pub fn hoisted_is_current(&self) -> bool {
        self.hoisted.entries.is_empty() || self.hoisted.from == self.hoisted_sources()
    }

    fn hoisted_sources(&self) -> (u64, u64) {
        (self.constants.version(), self.static_properties.version())
    }


    /*
     */
    pub fn set_start_and_stepsize(&mut self, start_timestep: u64, stepsize: u64) {
        self.start_timestamp = start_timestep;
        self.step_size = stepsize;
        self.update_current_timestamp();

        // All series within the data cache are also going to have the same start and stepsize
        for ts in &mut self.series {
            ts.start_timestamp = start_timestep;
            ts.step_size = stepsize;
        }
    }


    /*
    Gets the current calendar year
     */
    pub fn get_timestamp_year(&self) -> i32 {
        self.timestamp_year
    }


    /*
    Gets the current month 1-12
    */
    pub fn get_timestamp_month(&self) -> u32 {
        self.timestamp_month
    }


    /*
    Gets the current day of the month 1-31
     */
    pub fn get_timestamp_day(&self) -> u32 {
        self.timestamp_day
    }


    /*
    Gets the current number of seconds since midnight
     */
    pub fn get_timestamp_seconds(&self) -> u32 {
        self.timestamp_seconds
    }


    /// True when this step begins a new calendar day relative to the previous
    /// step (and at step 0). At daily timesteps this is every step; at hourly
    /// timesteps only the first step of each day. See §7 of the structured
    /// expressions design.
    pub fn is_new_day(&self) -> bool {
        self.new_day
    }


    /// True when this step begins a new calendar month relative to the previous
    /// step (and at step 0).
    pub fn is_new_month(&self) -> bool {
        self.new_month
    }


    /// True when this step begins a new calendar year relative to the previous
    /// step (and at step 0).
    pub fn is_new_year(&self) -> bool {
        self.new_year
    }


    /// Gets the current day of year (1-366)
    ///
    /// Accounts for leap years when calculating the day of year.
    pub fn get_day_of_year(&self) -> u32 {
        // Cumulative days at the start of each month (0-indexed month)
        // Index 0 = days before Jan, Index 1 = days before Feb, etc.
        const DAYS_BEFORE_MONTH: [u32; 12] = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];

        let month_idx = (self.timestamp_month - 1) as usize;
        let mut day_of_year = DAYS_BEFORE_MONTH[month_idx] + self.timestamp_day;

        // Add 1 for leap year if we're past February
        if self.timestamp_month > 2 && Self::is_leap_year(self.timestamp_year) {
            day_of_year += 1;
        }

        day_of_year
    }

    /// Check if a year is a leap year
    fn is_leap_year(year: i32) -> bool {
        (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
    }


    /// Moves to the next step. The date is advanced from the one held, without
    /// working it out again from the timestamp, when the step stays within the
    /// day or lands on the next day of the same month. Days 1 to 27 are
    /// followed by the next day in every month, so only those take the short
    /// way to the next day. A step from day 28 or later, or one that lands
    /// beyond the next day, works the date out from the timestamp. A daily
    /// model then does that three or four times a month, not every step.
    ///
    /// The short way trusts the date held. `set_current_step` and
    /// `set_start_and_stepsize` are what keep it right; a caller that writes
    /// `current_step` or `step_size` directly must call one of them before
    /// stepping.
    ///
    /// The short way is inlined and the long way kept out of line: the same
    /// logic in one function measured -1.0% on speed test 1 and this shape
    /// -4.1% (ADR-0004 §4).
    #[inline(always)]
    pub fn increment_current_step(&mut self) {
        const DAY: u64 = 86_400;
        let seconds = self.timestamp_seconds as u64 + self.step_size;
        if seconds < DAY {
            // Later on the same day
            let (year, month, day) = (self.timestamp_year, self.timestamp_month, self.timestamp_day);
            self.current_step += 1;
            self.step_in_series += 1;
            self.current_timestamp += self.step_size;
            self.timestamp_seconds = seconds as u32;
            self.update_calendar_flags(year, month, day);
        } else if seconds < 2 * DAY && self.timestamp_day < 28 {
            // The next day of the same month
            let (year, month, day) = (self.timestamp_year, self.timestamp_month, self.timestamp_day);
            self.current_step += 1;
            self.step_in_series += 1;
            self.current_timestamp += self.step_size;
            self.timestamp_seconds = (seconds - DAY) as u32;
            self.timestamp_day += 1;
            self.update_calendar_flags(year, month, day);
        } else {
            self.increment_current_step_from_timestamp();
        }
    }

    /// The long way to the next step: the date worked out from the timestamp.
    /// Out of line to keep the short way small where it is inlined. Not
    /// marked cold: a model whose step is two days or longer takes this way
    /// every step.
    #[inline(never)]
    fn increment_current_step_from_timestamp(&mut self) {
        self.current_step += 1;
        self.step_in_series += 1;
        self.update_current_timestamp();
    }


    /*
    Looks for an exact match on the series name and returns the index of the matching series.
    Returns None if no match is found.
    */
    pub fn get_series_idx(&mut self, name: &str, flag_as_critical: bool) -> Option<usize> {
        if name.is_empty() {
            return None;
        }
        let idx = *self.name_lookup.get(&name.to_lowercase())?;
        if flag_as_critical { self.is_critical[idx] = true; }
        Some(idx)
    }


    /*
    Looks for an exact match on the series name and returns the index of the matching series.
    Returns None if no match is found.
    */
    pub fn get_existing_series_idx(&self, name: &str) -> Option<usize> {
        if name.is_empty() {
            return None;
        }
        self.name_lookup.get(&name.to_lowercase()).copied()
    }


    /*
    */
    pub fn get_or_add_new_series(&mut self, name: &str, flag_as_critical: bool) -> usize {

        if let Some(idx) = self.get_series_idx(&name, flag_as_critical) {
            idx
        } else {
            // Prep a new timeseries that inherits the data_cache's step_size. During the
            // pre-config phase of model initialisation (before set_start_and_stepsize() is
            // called) self.step_size is 0; that's fine because set_start_and_stepsize()
            // sweeps through and fixes every series's step_size when it eventually runs.
            // For series added after configuration, this ensures they pick up the correct
            // (possibly non-daily) step_size instead of silently defaulting to 86400s.
            let mut answer = Timeseries::new(self.step_size);
            answer.name = name.to_string();
            answer.start_timestamp = self.start_timestamp;
            answer.step_size = self.step_size;

            //Add it and return the idx
            let idx = self.series.len();
            self.series.push(answer);
            self.series_name.push(name.to_string());
            self.is_critical.push(flag_as_critical);
            self.referenced_by_expression.push(false);
            self.has_writer.push(false);
            self.name_lookup.insert(name.to_lowercase(), idx);
            idx
        }
    }


    /// Records that an expression reads series `idx` as a computed value, so
    /// `Model::validate_computed_references` can check something writes it.
    pub fn mark_expression_reference(&mut self, idx: usize) {
        self.referenced_by_expression[idx] = true;
    }


    /// Records that a node recorder or var block writes series `idx`.
    pub fn mark_written(&mut self, idx: usize) {
        self.has_writer[idx] = true;
    }


    /// Update the display name of an existing series (e.g. to match the casing
    /// specified by the modeller in the [outputs] section).
    pub fn update_series_name(&mut self, idx: usize, name: &str) {
        let old_key = self.series_name[idx].to_lowercase();
        self.name_lookup.remove(&old_key);
        self.name_lookup.insert(name.to_lowercase(), idx);
        self.series_name[idx] = name.to_string();
        self.series[idx].name = name.to_string();
    }


    /*
     */
    pub fn add_series(&mut self, name: &str, series: Timeseries) {
        let idx = self.series.len();
        self.series.push(series);
        self.series_name.push(name.to_string());
        self.is_critical.push(false);
        self.referenced_by_expression.push(false);
        self.has_writer.push(false);
        // First-registered name wins on lookup, matching the old linear scan.
        self.name_lookup.entry(name.to_lowercase()).or_insert(idx);
    }


    /// Record how far back and how far forward an expression reads, as
    /// `ExpressionNode::offset_reach` gives it. Called for every expression
    /// that is built against this cache.
    pub fn note_offset_reach(&mut self, (back, forward): (usize, usize)) {
        self.window.max_lookback = self.window.max_lookback.max(back);
        self.window.max_lookahead = self.window.max_lookahead.max(forward);
    }

    /// The furthest back that any expression reads a series, in steps.
    pub fn max_lookback(&self) -> usize {
        self.window.max_lookback
    }

    /// The furthest forward that any expression reads a series, in steps.
    /// Only an input can be read forward.
    pub fn max_lookahead(&self) -> usize {
        self.window.max_lookahead
    }

    /// The number of series in the cache.
    pub fn series_count(&self) -> usize {
        self.series.len()
    }

    /// One whole series, as the cache holds it.
    ///
    /// This is for reading results after a run, and for inspecting what was
    /// loaded. Nothing that runs inside a timestep may use it: a timestep
    /// reads through `get_current_value` and `get_value_with_offset_or_default`.
    pub fn series(&self, series_idx: usize) -> &Timeseries {
        &self.series[series_idx]
    }

    /// Every whole series, in index order. The same rule as `series` applies.
    pub fn all_series(&self) -> &[Timeseries] {
        &self.series
    }

    /// Replace a whole series with another. The series keeps its place and the
    /// name it is looked up by.
    pub fn set_series(&mut self, series_idx: usize, series: Timeseries) {
        self.series[series_idx] = series;
    }

    /// Replace the values of a series, and when they start, keeping its name.
    /// This is how an input is loaded and how an output that is known in full
    /// before the run is filled, and the cache remembers that the series is
    /// one of those. It must not be called while part of the run is held.
    pub fn set_series_values(&mut self, series_idx: usize, start_timestamp: u64, step_size: u64, values: Vec<f64>) {
        let series = &mut self.series[series_idx];
        series.start_timestamp = start_timestamp;
        series.step_size = step_size;
        series.values = values;
        if !self.window.known_in_full.contains(&series_idx) {
            self.window.known_in_full.push(series_idx);
        }
    }

    // ------------------------------------------------------------------
    // Holding part of the run at a time
    // ------------------------------------------------------------------
    //
    // A run normally holds every step of every series until it ends. A run
    // that writes its results as it goes holds `steps` steps plus the furthest
    // lookback, and no more. When the series fill, the caller takes the
    // oldest `steps` steps of the series it wants and calls `release_oldest`,
    // which moves what is left to the front of each series.
    //
    // This is safe because a past value is read only through a written
    // offset (ADR-0027), so nothing older than the furthest lookback is read
    // again. `current_step` keeps counting from the start of the run.
    // `step_in_series` is what moves back when steps are released.

    /// Hold `steps` steps of each series at a time, plus the furthest
    /// lookback. Call this at the start of a run, when the model's
    /// expressions are built and its inputs are loaded. It can be called
    /// again for each run.
    pub fn hold_steps(&mut self, steps: usize) {
        assert!(steps > 0, "a run cannot hold no steps");
        self.hold_the_whole_run();
        self.window.steps_released_at_a_time = steps;
        self.window.full_at = steps.saturating_add(self.window.max_lookback);
        self.window.is_held_whole = vec![false; self.series.len()];
        for &idx in &self.window.known_in_full {
            self.window.is_held_whole[idx] = true;
            self.window.held_whole.push((idx, std::mem::take(&mut self.series[idx].values)));
        }
        self.rewind_held_steps();
    }

    /// Go back to holding every step of every series, which is how a cache
    /// starts. The series that were known in full are put back whole.
    pub fn hold_the_whole_run(&mut self) {
        for (idx, values) in self.window.held_whole.drain(..) {
            self.series[idx].values = values;
            self.series[idx].start_timestamp = self.start_timestamp;
        }
        self.window.is_held_whole.clear();
        self.window.full_at = 0;
        self.window.steps_released_at_a_time = 0;
        self.window.first_step_held = 0;
    }

    /// Put the series back to the start of the run: nothing computed, and
    /// the series that are known in full at their first steps. Does nothing
    /// in a cache that holds the whole run, where a run writes over the last.
    pub fn rewind_held_steps(&mut self) {
        if self.window.full_at == 0 {
            return;
        }
        self.window.first_step_held = 0;
        for (idx, series) in self.series.iter_mut().enumerate() {
            if !self.window.is_held_whole.get(idx).copied().unwrap_or(false) {
                series.values.clear();
            }
            series.start_timestamp = self.start_timestamp;
        }
        self.fill_from_the_whole_series();
    }

    /// Copy into each series that is held whole the steps it needs from the
    /// first step held: as many as a full series, and the furthest lookahead.
    fn fill_from_the_whole_series(&mut self) {
        let reach = self.window.full_at.saturating_add(self.window.max_lookahead);
        for (idx, whole) in &self.window.held_whole {
            let from = self.window.first_step_held.min(whole.len());
            let to = self.window.first_step_held.saturating_add(reach).min(whole.len());
            let values = &mut self.series[*idx].values;
            values.clear();
            values.extend_from_slice(&whole[from..to]);
        }
    }

    /// Whether every series is full, so that the oldest steps must be
    /// released before the next step is run. Always false in a cache that
    /// holds the whole run.
    pub fn is_full(&self) -> bool {
        self.window.full_at > 0 && self.step_in_series >= self.window.full_at
    }

    /// The timestamp of the last step that can be run before the series are
    /// full. A run steps up to this and then releases the oldest steps. In a
    /// cache that holds the whole run it is later than any step.
    pub fn timestamp_of_last_step_before_full(&self) -> u64 {
        if self.window.full_at == 0 {
            return u64::MAX;
        }
        let steps_left = self.window.full_at.saturating_sub(self.step_in_series) as u64;
        match steps_left {
            0 => self.current_timestamp.saturating_sub(self.step_size),
            _ => self.current_timestamp.saturating_add((steps_left - 1).saturating_mul(self.step_size)),
        }
    }

    /// The number of steps to release when the series are full.
    pub fn steps_released_at_a_time(&self) -> usize {
        self.window.steps_released_at_a_time
    }

    /// The step of the run that the first value of each series is for.
    pub fn first_step_held(&self) -> usize {
        self.window.first_step_held
    }

    /// The number of whole steps held, counted from the first step held. The
    /// step being run is not counted until it is finished.
    pub fn whole_steps_held(&self) -> usize {
        self.step_in_series
    }

    /// Bring every series that has values up to `steps` values, by giving it
    /// a NaN for each step it was not written on. These are the steps about
    /// to be released, and `add_value_at_index` would fill them the same way
    /// on the series' next write. Steps after them are left alone, so a read
    /// of one that is not yet written still gives the expression's default.
    /// A series with no values is left with none.
    pub fn fill_skipped_steps(&mut self, steps: usize) {
        for series in &mut self.series {
            if !series.values.is_empty() && series.values.len() < steps {
                series.values.resize(steps, f64::NAN);
            }
        }
    }

    /// The first `steps` values held of a series, or `None` if it holds
    /// fewer. A series that nothing has written to holds none.
    pub fn oldest_values(&self, series_idx: usize, steps: usize) -> Option<&[f64]> {
        self.series[series_idx].values.get(..steps)
    }

    /// Let go of the oldest `steps` steps of every series, and move what is
    /// left to the front. `steps` is no more than the whole steps held.
    pub fn release_oldest(&mut self, steps: usize) {
        assert!(self.window.full_at > 0 && steps <= self.step_in_series);
        self.window.first_step_held += steps;
        self.step_in_series -= steps;
        let moved = self.step_size * steps as u64;
        for (idx, series) in self.series.iter_mut().enumerate() {
            series.start_timestamp += moved;
            if !self.window.is_held_whole.get(idx).copied().unwrap_or(false) {
                let gone = steps.min(series.values.len());
                series.values.drain(..gone);
            }
        }
        self.fill_from_the_whole_series();
    }

    /// Cold path for a read of a step that was released. ADR-0027 says this
    /// cannot happen, so it is a fault in the engine and not in the model.
    #[cold]
    #[inline(never)]
    fn released_value_panic(&self, series_idx: usize, offset: isize) -> ! {
        panic!(
            "'{}' was read {} steps back at {}, which is further back than the run keeps \
             (its furthest lookback is {}). This is a fault in Kalix: please report it.",
            self.series_name[series_idx],
            -offset,
            u64_to_iso_datetime_string(self.current_timestamp),
            self.window.max_lookback
        )
    }

    /// Reserve capacity in every series for a simulation of `n_steps` steps.
    ///
    /// Called once from `Model::configure` when the simulation length becomes
    /// known, so that per-step recording (`add_value_at_index`) never
    /// reallocates. Capacity only — lengths are untouched, because a series'
    /// length is the watermark of how far the simulation has computed it (the
    /// fail-fast contract in `get_current_value` depends on that).
    pub fn reserve_all(&mut self, n_steps: usize) {
        for ts in &mut self.series {
            ts.values.reserve_exact(n_steps.saturating_sub(ts.values.len()));
        }
    }

    /*
    Add a new result value to a given recorder (specified by index)
     */
    pub fn add_value_at_index(&mut self, series_idx: usize, value: f64) {
        let series = &mut self.series[series_idx];
        let len = series.len();
        if len == self.step_in_series {
            // Common case: recording the next step, into preallocated capacity.
            series.push_value(value);
        } else if len > self.step_in_series {
            // Re-recording a step (e.g. a re-run over an existing cache).
            series.values[self.step_in_series] = value;
        } else {
            // A writer skipped some steps: pad the gap with NaN.
            while series.len() < self.step_in_series {
                series.push_value(f64::NAN);
            }
            series.push_value(value);
        }
    }


    /// Get the current value of a data series at the current timestep.
    ///
    /// # Arguments
    ///
    /// * `series_idx` - The index of the series (obtained from `get_or_add_new_series`)
    ///
    /// # Returns
    ///
    /// The value at the current timestep.
    ///
    /// # Fail-fast contract
    ///
    /// A series' length is the watermark of how far the simulation has computed
    /// it. Reading a value that has not been written yet — an expression
    /// referencing something computed later in the timestep — panics with a
    /// message naming the series, so modellers learn immediately that the
    /// reference is illegal. The check is a single always-false-predicted
    /// branch on the hot path; the panic path is compiled cold.
    pub fn get_current_value(&self, series_idx: usize) -> f64 {
        match self.series[series_idx].values.get(self.step_in_series) {
            Some(&value) => value,
            None => self.unwritten_value_panic(series_idx),
        }
    }

    /// Cold panic path for `get_current_value`: only ever reached on a run
    /// that is already failing, so the message can afford to be helpful.
    #[cold]
    #[inline(never)]
    fn unwritten_value_panic(&self, series_idx: usize) -> ! {
        let name = &self.series_name[series_idx];
        panic!(
            "Expression references '{}', which has no value yet at {} — it is \
             computed later in the timestep. To use the previous timestep's \
             value, add an offset, e.g. '{}[-1, 0.0]'.",
            name,
            u64_to_iso_datetime_string(self.current_timestamp),
            name
        )
    }

    /// Get a value from a data series with a temporal offset and user-specified default.
    ///
    /// # Arguments
    ///
    /// * `series_idx` - The index of the series
    /// * `offset` - Temporal offset: -ve = past, 0 = current, +ve = future
    /// * `default_value` - Value to return when target step is outside available data range
    ///
    /// # Performance
    ///
    /// Optimised for the hot path with minimal overhead:
    /// - Single comparison
    /// - Direct array access
    #[inline]
    pub fn get_value_with_offset_or_default(&self, series_idx: usize, offset: isize, default_value: f64) -> f64 {
        let target_step = self.step_in_series as isize + offset;
        if target_step < 0 || target_step as usize >= self.series[series_idx].len() {
            // Outside what the series holds. Before the first step of the run
            // that is the default. After steps have been released it would be
            // a read of one of them, which cannot happen (ADR-0027).
            if target_step < 0 && self.window.first_step_held > 0 {
                self.released_value_panic(series_idx, offset);
            }
            default_value
        } else {
            self.series[series_idx].values[target_step as usize]
        }
    }



    /*
     */
    pub fn get_critical_input_names(&self) -> Vec<&str> {
        let mut critical_inputs: Vec<&str> = vec![];
        for idx in 0..self.series.len() {
            if self.is_critical[idx] {
                let name = self.series[idx].name.as_str();
                critical_inputs.push(name);
            }
        }
        critical_inputs
    }


    /*
     */
    pub fn print(&self) {
        println!("Data cache has {} series elements", self.series.len());
        println!("Current step: {}", self.current_step);
        println!("Start timestamp: {}", self.start_timestamp);
        for i in 0..self.series.len() {
            let start_date = Self::get_start_date(&self.series[i]);
            println!("{}, {}, {}", self.series_name[i], start_date, self.series[i].values.len());
        }
    }


    /*
    Moved this code to own function. This seems a bit weird and dirty.
     */
    fn get_start_date(series: &Timeseries) -> String {
        if series.len() > 0 {
            series.timestamp_at(0).to_string()
        } else {
            String::from("-")
        }
    }
}

// ============================================================================
// OptimisableComponent Implementation - for optimising constants
// ============================================================================

use crate::numerical::opt::optimisable_component::OptimisableComponent;

impl OptimisableComponent for DataCache {
    fn set_param(&mut self, name: &str, value: f64) -> Result<(), String> {
        // Keep hoisted subtrees in step: only those reading this constant,
        // unless something else was already stale.
        let was_current = self.hoisted_is_current();
        let idx = self.constants.set_value(name, value);
        if !was_current {
            self.refresh_hoisted();
            return Ok(());
        }
        let n = self.hoisted.by_const.get(&idx).map_or(0, Vec::len);
        for k in 0..n {
            let entry = self.hoisted.by_const[&idx][k];
            self.refresh_hoisted_entry(entry);
        }
        self.hoisted.from = self.hoisted_sources();
        Ok(())
    }

    fn get_param(&self, name: &str) -> Result<f64, String> {
        // Get constant value by name
        self.constants.get_value_by_name(name)
    }

    fn list_params(&self) -> Vec<String> {
        // List all constant names
        self.constants.list_names()
    }
}