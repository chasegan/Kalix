use super::{Node, recorder};
use crate::model_inputs::DynamicInput;
use crate::numerical::table::Table;
use crate::data_management::data_cache::DataCache;
use crate::hydrology::accounts::account_manager::AccountManager;
use crate::misc::location::Location;
use crate::numerical::fifo_buffer::FifoBuffer;

const LEVL: usize = 0;
const VOLU: usize = 1;
const AREA: usize = 2;
const SPIL: usize = 3;
const EPSILON: f64 = 1e-6;
const MAX_DS_LINKS: usize = 4;

/// Defines outlet configuration: minimum operating level (MOL), capacity, or
/// a full rating table. Levels are in metres (the dimensions-table datum) and
/// are converted to volumes internally; capacities are ML per timestep.
///
/// All three forms are the same thing — a capacity-vs-level rating curve:
/// - `OutletWithMOL(l)`: 0 at/below level l, unlimited strictly above (a step);
/// - `OutletWithMOLAndCapacity(l, c)`: 0 at/below l, `c` strictly above;
/// - `OutletWithRatingTable(pairs)`: (level, capacity) points, capacity
///   interpolated linearly in level between points, held flat beyond the
///   ends. A repeated level is an explicit step.
#[derive(Default, Clone, Debug, PartialEq)]
pub enum OutletDefinition {
    #[default]
    None,
    OutletWithMOL(f64),                   // MOL level in metres
    OutletWithMOLAndCapacity(f64, f64),   // MOL level, capacity
    OutletWithRatingTable(Vec<(f64, f64)>), // (level, capacity) points
}

/// Where the equilibrium volume falls in the dimensions table, as located by
/// [`bracket_segment`].
///
/// `Floor` covers both ways the search can bottom out — the bracket collapsing
/// onto row 0, and a non-negative error at the lower bracket row (a demanded
/// outflow exceeding everything the storage holds). Both solvers treat the two
/// identically, so they are one variant.
enum Bracket {
    Floor,
    /// The equilibrium lies in `[row, row + 1]`, or above the table top when
    /// `error_hi` is still negative — the ceiling case, which the callers
    /// extrapolate into. `error_prev` is the error at `row`, `error_hi` at
    /// `row + 1`.
    Segment { row: usize, error_prev: f64, error_hi: f64 },
}

/// Locates the table segment holding the root of a monotone error function
/// over table rows: exponential expansion from the `start_row` warm start,
/// then bisection down to a single-row bracket.
///
/// `compute_error` is supplied by the caller so that each solver keeps its own
/// outflow arithmetic. That is deliberate, not incidental: the two error
/// expressions differ in floating-point association and must stay that way
/// (`solve_equilibrium`'s path is bit-identical with the pre-outlet solver by
/// design). Only the search is shared — no float expression crosses this
/// boundary.
///
/// `compute_error` must be monotone non-decreasing in the row index: negative
/// means the root lies above that row, non-negative at or below it.
#[inline]
fn bracket_segment(nrows: usize, start_row: usize, compute_error: impl Fn(usize) -> f64) -> Bracket {
    let start = start_row.min(nrows - 1);
    let error_start = compute_error(start);
    let (mut lo, mut hi, mut error_lo, mut error_hi) = if error_start < 0.0 {
        // Solution is above the start row - expand upward.
        let mut lo = start;
        let mut error_lo = error_start;
        let mut step = 1;
        let mut hi = (start + step).min(nrows - 1);
        let mut error_hi = compute_error(hi);
        while error_hi < 0.0 && hi < nrows - 1 {
            lo = hi;
            error_lo = error_hi;
            step *= 2;
            hi = (hi + step).min(nrows - 1);
            error_hi = compute_error(hi);
        }
        (lo, hi, error_lo, error_hi)
    } else {
        // Solution is at or below the start row - expand downward.
        let mut hi = start;
        let mut error_hi = error_start;
        let mut step = 1;
        let mut lo = start.saturating_sub(step);
        let mut error_lo = compute_error(lo);
        while error_lo >= 0.0 && lo > 0 {
            hi = lo;
            error_hi = error_lo;
            step *= 2;
            lo = lo.saturating_sub(step);
            error_lo = compute_error(lo);
        }
        (lo, hi, error_lo, error_hi)
    };
    // Bisect to the exact bracket, caching error values.
    while hi - lo > 1 {
        let mid = lo + (hi - lo) / 2;
        let error_mid = compute_error(mid);
        if error_mid < 0.0 {
            lo = mid;
            error_lo = error_mid;
        } else {
            hi = mid;
            error_hi = error_mid;
        }
    }

    let istop = hi;
    if istop == 0 {
        return Bracket::Floor;
    }
    // When lo == hi (ceiling case) the cached error_lo sits at the wrong row.
    let row = istop - 1;
    let error_prev = if row == lo { error_lo } else { compute_error(row) };
    // A demanded outflow exceeding everything the storage holds leaves the
    // error non-negative at the lower bracket row. This also guards degenerate
    // tables where a row pair satisfies dVol ~= net_rain*dArea (Talgai Weir
    // rows 0-1 with net rain 0.1 mm), which would otherwise divide by a
    // difference of two near-equal errors (see test_storage_floor_blowup).
    if error_prev >= 0.0 {
        return Bracket::Floor;
    }
    Bracket::Segment { row, error_prev, error_hi }
}

/// The geometry of one dimensions-table segment: volume, area and spill at
/// rows `row` and `row + 1`. Area and spill are linear across it, which is
/// what lets both solvers close the equilibrium in closed form.
struct Segment {
    v_lo: f64,
    v_hi: f64,
    area_lo: f64,
    area_hi: f64,
    spill_lo: f64,
    spill_hi: f64,
}

impl Segment {
    /// Reads the segment spanning `row..=row + 1`.
    #[inline]
    fn from_row(dimensions: &Table, row: usize) -> Self {
        Self {
            v_lo: dimensions.get_value(row, VOLU),
            v_hi: dimensions.get_value(row + 1, VOLU),
            area_lo: dimensions.get_value(row, AREA),
            area_hi: dimensions.get_value(row + 1, AREA),
            spill_lo: dimensions.get_value(row, SPIL).max(0.0),
            spill_hi: dimensions.get_value(row + 1, SPIL).max(0.0),
        }
    }

    /// Area and spill at volume `v`, interpolated across the segment (or
    /// extrapolated beyond it, in the ceiling case).
    #[inline]
    fn lerp(&self, v: f64) -> (f64, f64) {
        let x = (v - self.v_lo) / (self.v_hi - self.v_lo);
        (
            self.area_lo + (self.area_hi - self.area_lo) * x,
            (self.spill_lo + (self.spill_hi - self.spill_lo) * x).max(0.0),
        )
    }
}

/// Where a linear error crosses zero between `a` and `b`.
///
/// `None` when there is no downhill crossing to find: a non-negative error at
/// `a` (the root is not above it), or errors that do not converge
/// (`e_a <= e_b`) — the guard both solvers use to reject a degenerate segment
/// rather than invent a solution.
///
/// Only the crossing is shared, not the construction of `e_a` and `e_b`. The
/// callers build those themselves because their error expressions differ in
/// floating-point association on purpose — `x - a - b` is not `x - (a + b)`,
/// and `solve_segment_unconstrained` must keep the historical form.
#[inline]
fn crossing(a: f64, b: f64, e_a: f64, e_b: f64) -> Option<f64> {
    let d = e_a - e_b;
    if e_a >= 0.0 || d >= 0.0 {
        return None;
    }
    Some(a + (b - a) * (e_a / d))
}

/// How a storage orders upstream, resolved from its configuration at
/// initialise. `order_through` overrides a target.
#[derive(Default, Clone, Copy)]
enum StorageOrdering {
    /// Orders nothing upstream.
    #[default]
    None,
    /// Passes downstream orders upstream verbatim (`order_through`).
    Through,
    /// Orders to reach `target_level`, converted to a volume each step.
    TargetLevel,
    /// Orders to reach a constant `target_level`, converted once at initialise.
    TargetLevelFixed { level: f64, volume: f64 },
    /// Orders to reach `target_volume`.
    TargetVolume,
}

#[derive(Default, Clone)]
pub struct StorageNode {
    pub name: String,
    pub location: Location,
    pub internal_mbal: f64,
    pub dimensions: Table,       // Level m, Volume ML, Area km2, Spill ML
    pub volume: f64,
    pub vol_initial: f64,
    pub order_through: bool,
    pub rain_mm_input: DynamicInput,
    pub evap_mm_input: DynamicInput,
    pub seep_mm_input: DynamicInput,
    pub pond_demand_input: DynamicInput,
    pub target_level: DynamicInput,
    pub target_volume: DynamicInput,
    pub forecast_volume_adjustment: DynamicInput,
    pub exists: DynamicInput,
    pub forced_level_input: DynamicInput,
    pub ds_force_release_input: [DynamicInput; MAX_DS_LINKS],

    // Internal state only
    usflow: f64,
    dsflow: f64,
    ds_flows: [f64; MAX_DS_LINKS],
    ds_release_due: [f64; MAX_DS_LINKS],
    level: f64,
    rain_vol: f64,
    evap_vol: f64,
    seep_vol: f64,
    pond_diversion: f64, //pond diversion
    spill: f64,
    exists_configured: bool,
    forced_level_configured: bool,
    exists_bool: bool,
    /// Which outlets have a link, indexed by outlet. Set by the model before initialise().
    /// ds_2 to ds_4 exist only where they have one (ADR-0026 §2).
    pub outlet_linked: [bool; MAX_DS_LINKS],
    /// A forced release is set on an outlet that has no link, so there is water each step
    /// that leaves the model here and not down an outlet. Set in initialise().
    releases_to_no_outlet: bool,
    sid_adjustment_volume: f64,
    is_forcing_level: bool,
    was_forcing_level: bool,

    // Cached state for search optimization
    previous_istop: usize,  // Remember previous solution row for warm start

    // Orders
    pub ds_orders: [f64; MAX_DS_LINKS],
    pub ds_orders_due: [f64; MAX_DS_LINKS],
    pub us_orders: f64,
    ordering: StorageOrdering,
    pub target_order_buffer: FifoBuffer,
    pub ds_order_buffers: [FifoBuffer; MAX_DS_LINKS],

    // Outlet definitions (MOL, capacity) - parsed from INI
    pub outlet_definition: [OutletDefinition; MAX_DS_LINKS],

    // True when any outlet has a capacity curve (set during init). When
    // false the solver takes solve_no_rating, bit-identical with the
    // historical solver.
    has_mol: bool,

    // Canonical capacity-vs-VOLUME curve per outlet, built at init from the
    // outlet definition (empty = unlimited). Points are sorted by volume;
    // a repeated volume is a step (left value at/below, right value above).
    // Rating-table curves also carry breakpoints at every dimension-table
    // row their level span crosses, so capacity is exactly linear in volume
    // between consecutive points.
    cap_curves: [Vec<(f64, f64)>; MAX_DS_LINKS],

    // All curves' breakpoint volumes, merged, sorted, and deduped at init —
    // the solver slices this per segment instead of rebuilding it per step.
    cap_breakpoints: Vec<f64>,

    // Recorders
    recorder_idx_usflow: Option<usize>,
    recorder_idx_volume: Option<usize>,
    recorder_idx_level: Option<usize>,
    recorder_idx_target_level: Option<usize>,
    recorder_idx_target_volume: Option<usize>,
    recorder_idx_forecast_volume: Option<usize>,
    // A u32, on measurement (ADR-0004 §3.4). As a 16-byte Option<usize> beside the other
    // recorder indices, this one slot cost +6% to +8% on speed test 4, whose storages
    // never use it; as a u32 it costs nothing. See the commit that made it one.
    recorder_idx_forecast_volume_adjustment: Option<u32>,
    // Declared here, and recorded through an out-of-line helper, on measurement
    // (ADR-0004 §3.4): see the commit that added them.
    recorder_idx_order: Option<usize>,
    recorder_idx_orders_en_route: Option<usize>,
    recorder_idx_area: Option<usize>,
    recorder_idx_seep_megs: Option<usize>,
    recorder_idx_evap_megs: Option<usize>,
    recorder_idx_rain_megs: Option<usize>,
    recorder_idx_seep_mm: Option<usize>,
    recorder_idx_evap_mm: Option<usize>,
    recorder_idx_rain_mm: Option<usize>,
    recorder_idx_pond_demand: Option<usize>,
    recorder_idx_pond_diversion: Option<usize>,
    recorder_idx_dsflow: Option<usize>,
    recorder_idx_forced_level: Option<usize>,
    recorder_idx_adjustment_volume: Option<usize>,
    recorder_idx_sid_flux: Option<usize>,
    // Per-outlet recorder indices, one slot per ds link (ds_1 = index 0).
    recorder_idx_ds: [Option<usize>; MAX_DS_LINKS],
    recorder_idx_ds_order: [Option<usize>; MAX_DS_LINKS],
    recorder_idx_ds_order_due: [Option<usize>; MAX_DS_LINKS],
    recorder_idx_ds_outlet: [Option<usize>; MAX_DS_LINKS],
    recorder_idx_ds_spill: [Option<usize>; MAX_DS_LINKS],
    recorder_idx_ds_force_release: [Option<usize>; MAX_DS_LINKS],
    recorder_idx_exists: Option<usize>,
}

impl StorageNode {

    /// Base constructor
    pub fn new() -> Self {
        Self {
            name: "".to_string(),
            dimensions: Table::new(4),
            order_through: false,
            usflow: 0.0,
            ..Default::default()
        }
    }

    // -------------------------------------------------------------------------
    // Backward Euler Solver
    // -------------------------------------------------------------------------
    //
    // Terminology for ds_1 flows:
    // - "ds_1_spill": uncontrolled overflow via the spillway, counts towards ds_1 orders
    // - "ds_1_outlet": controlled outlet flow, supplements spill to meet ds_1
    //                  orders, or optionally forced by user input
    // - "ds_1" (total): ds_1_spill + ds_1_outlet
    // Note that the "order" is overridden by the "force_release" if defined.
    //
    // For ds_2, ds_3, ds_4: flow = outlet flow only (no spill component)
    //
    // Outlets are capacity-vs-level curves evaluated at the end-of-timestep
    // level, exactly as spill is (docs/storage_outlet_semantics.md). Storages
    // with any outlet curve solve via solve_rating below; storages without
    // take solve_no_rating, bit-identical with the historical solver.

    /// Whether a forced release is set on this outlet (0 is ds_1). A forced
    /// release needs no order, so it can put water at an outlet with no link.
    pub fn has_forced_release(&self, outlet: u8) -> bool {
        match self.ds_force_release_input.get(outlet as usize) {
            Some(DynamicInput::None { .. }) | None => false,
            Some(_) => true,
        }
    }

    /// Determine whether the release at the outlet should be the forced release optionally
    /// supplied by the user or the order determined by the model.
    fn check_forced_release(
        data_cache: &mut DataCache,
        forced_release_input: &DynamicInput,
        order_due: f64
    ) -> f64 {
        match forced_release_input {
            DynamicInput::None { .. } => order_due,
            _ => forced_release_input.get_value(data_cache),
        }
    }

    /// Value recorded for the `ds_N_force_release` series of outlet `i`: the applied forced
    /// release when an input is configured, or NaN when the release is order-driven (so the
    /// series never masquerades as the plain order, which `ds_N_order_due` already records).
    fn force_release_output(&self, i: usize) -> f64 {
        match &self.ds_force_release_input[i] {
            DynamicInput::None { .. } => f64::NAN,
            _ => self.ds_release_due[i],
        }
    }

    /// Release dues sanitized for the solver: NaN and non-positive dues are
    /// zero. `ds_release_due` itself stays raw so the recorded series show
    /// what the inputs actually supplied.
    fn sanitized_dues(&self) -> [f64; MAX_DS_LINKS] {
        let mut dues = [0.0; MAX_DS_LINKS];
        for (d, due) in dues.iter_mut().zip(self.ds_release_due.iter()) {
            *d = if due.is_nan() || *due <= 0.0 { 0.0 } else { *due };
        }
        dues
    }

    /// Equilibrium error for a storage with no outlet curves, at a candidate
    /// point (volume, area, spill): positive means the equilibrium lies at
    /// or below this volume. Outflow is max(spill, ds_1 due) + ds_2..4 dues.
    fn equilibrium_error(dues: &[f64; MAX_DS_LINKS], v: f64, area: f64, spill: f64,
                         v_working: f64, net_rain_mm: f64) -> f64 {
        let ds1_flow = spill.max(dues[0]);
        let ds234_orders: f64 = dues[1..].iter().sum();
        let total_outflow = ds1_flow + ds234_orders;
        let predicted = v_working + net_rain_mm * area - total_outflow;
        v - predicted
    }

    // -------------------------------------------------------------------------
    // Rating-based outlet semantics
    // -------------------------------------------------------------------------
    // Each outlet has a level-dependent release capacity, evaluated at the
    // end-of-step volume like spill: no MOL => infinite; MOL only => infinite
    // strictly above the MOL volume, zero at or below it (a step); MOL +
    // capacity => `capacity` strictly above, zero at or below. Outlets couple
    // only implicitly through the solved level. The equilibrium error is
    // monotone with an upward JUMP at each MOL threshold; when the root falls
    // inside a jump (outlet on would overshoot below its MOL, off would stay
    // above), the volume parks exactly on the threshold and the jumping
    // outlet(s) release the residual, in priority order — the generalized
    // (Filippov) solution of the step. Continuous in all inputs and mass-
    // conserving by construction.

    /// Capacity from a canonical curve at volume v, approached from BELOW:
    /// the value exactly on a step volume is the lower one ("0 at the MOL").
    /// An empty curve is an unlimited outlet. Infinity is safe here: it only
    /// ever enters arithmetic as min(demand, capacity).
    fn cap_left(curve: &[(f64, f64)], v: f64) -> f64 {
        if curve.is_empty() {
            return f64::INFINITY;
        }
        let idx = curve.partition_point(|p| p.0 < v);
        if idx == curve.len() {
            return curve[idx - 1].1; // beyond the last point: flat
        }
        let (v1, c1) = curve[idx];
        if idx == 0 || v1 == v {
            // Before the first point (flat), or exactly on a point: the
            // first point at v carries the from-below value.
            return c1;
        }
        let (v0, c0) = curve[idx - 1];
        c0 + (c1 - c0) * (v - v0) / (v1 - v0)
    }

    /// Capacity from a canonical curve at volume v, approached from ABOVE —
    /// the "flowing" side of a step, used for jump sizes, parking residuals,
    /// and drain-to-floor releases.
    fn cap_right(curve: &[(f64, f64)], v: f64) -> f64 {
        if curve.is_empty() {
            return f64::INFINITY;
        }
        let idx = curve.partition_point(|p| p.0 <= v);
        if idx == 0 {
            return curve[0].1; // below the first point: flat
        }
        let (v0, c0) = curve[idx - 1];
        if idx == curve.len() || v0 == v {
            // Beyond the last point (flat), or exactly on a point: the last
            // point at v carries the from-above value.
            return c0;
        }
        let (v1, c1) = curve[idx];
        c0 + (c1 - c0) * (v - v0) / (v1 - v0)
    }

    /// Controlled release demand for outlet i given the spill (ds_1's outlet
    /// only tops the spill up to its release due). NaN/non-positive => 0.
    fn rating_demand(&self, i: usize, spill: f64) -> f64 {
        let d = if i == 0 {
            (self.ds_release_due[0] - spill).max(0.0)
        } else {
            self.ds_release_due[i]
        };
        if d.is_nan() || d <= 0.0 { 0.0 } else { d }
    }

    /// Controlled releases at a point: min(demand, capacity(v)) per outlet,
    /// with capacities taken as the limit from below (a step's lower value
    /// exactly on its threshold, i.e. that outlet shut).
    fn rating_releases_at(&self, v: f64, spill: f64) -> [f64; MAX_DS_LINKS] {
        let mut releases = [0.0; MAX_DS_LINKS];
        for (i, r) in releases.iter_mut().enumerate() {
            let d = self.rating_demand(i, spill);
            if d > 0.0 {
                *r = d.min(Self::cap_left(&self.cap_curves[i], v));
            }
        }
        releases
    }

    /// The size of the error jump at breakpoint volume t: how much more the
    /// outlets step up to just above t than they release at/below it.
    /// Zero at a breakpoint where every curve is continuous.
    fn rating_jump_at(&self, t: f64, spill: f64) -> f64 {
        let mut jump = 0.0;
        for i in 0..MAX_DS_LINKS {
            let curve = &self.cap_curves[i];
            if curve.is_empty() {
                continue;
            }
            let d = self.rating_demand(i, spill);
            if d > 0.0 {
                jump += (d.min(Self::cap_right(curve, t)) - d.min(Self::cap_left(curve, t))).max(0.0);
            }
        }
        jump
    }

    /// Attribution at a solved volume v inside (or beyond) segment `row`:
    /// releases from the rating at v, v_final closing the balance exactly.
    fn rating_attribution(&self, v: f64, row: usize, v_working: f64, net_rain_mm: f64)
        -> (f64, [f64; MAX_DS_LINKS], f64, usize, f64)
    {
        let area = self.dimensions.interpolate_row(row, VOLU, AREA, v);
        let spill = self.dimensions.interpolate_row(row, VOLU, SPIL, v).max(0.0);
        let w = v_working + net_rain_mm * area;
        let mut flows = self.rating_releases_at(v, spill);
        let v_final = (w - spill - flows.iter().sum::<f64>()).max(0.0);
        flows[0] += spill;
        (v_final, flows, spill, row, area)
    }

    /// The volume parks exactly on breakpoint t: outlets take their at-t
    /// (from-below) releases, and whoever steps up at t shares the residual
    /// in priority order, each capped by its from-above capacity — the
    /// generalized solution of the jump.
    fn rating_park_at(&self, t: f64, row: usize, v_working: f64, net_rain_mm: f64)
        -> (f64, [f64; MAX_DS_LINKS], f64, usize, f64)
    {
        let area = self.dimensions.interpolate_row(row, VOLU, AREA, t);
        let spill = self.dimensions.interpolate_row(row, VOLU, SPIL, t).max(0.0);
        let w = v_working + net_rain_mm * area;
        let mut flows = self.rating_releases_at(t, spill);
        let mut residual = (w - spill - t) - flows.iter().sum::<f64>();
        for (i, flow) in flows.iter_mut().enumerate() {
            if residual <= 0.0 {
                break;
            }
            let curve = &self.cap_curves[i];
            if curve.is_empty() {
                continue;
            }
            let d = self.rating_demand(i, spill);
            if d > 0.0 {
                let headroom = (d.min(Self::cap_right(curve, t)) - *flow).max(0.0);
                let give = headroom.min(residual);
                *flow += give;
                residual -= give;
            }
        }
        let v_final = (w - spill - flows.iter().sum::<f64>()).max(0.0);
        flows[0] += spill;
        (v_final, flows, spill, row, area)
    }

    /// Demand exceeds everything available: drain to the table floor, and cap
    /// releases by the water actually there, in priority order. Each outlet's
    /// capacity is taken just above the floor (it flowed while draining down).
    fn rating_floor(&self, v_working: f64, net_rain_mm: f64)
        -> (f64, [f64; MAX_DS_LINKS], f64, usize, f64)
    {
        let floor_vol = self.dimensions.get_value(0, VOLU);
        let area = self.dimensions.get_value(0, AREA);
        let spill = self.dimensions.get_value(0, SPIL).max(0.0);
        let w = v_working + net_rain_mm * area;
        let mut remaining = (w - spill).max(0.0);
        let mut flows = [0.0; MAX_DS_LINKS];
        for (i, f) in flows.iter_mut().enumerate() {
            let cap = Self::cap_right(&self.cap_curves[i], floor_vol);
            let give = self.rating_demand(i, spill).min(cap).min(remaining);
            *f = give;
            remaining -= give;
        }
        let v_final = remaining.max(0.0);
        flows[0] += spill;
        (v_final, flows, spill, 0, area)
    }

    /// The rating-semantics equilibrium solve: bracket the table segment with
    /// the (monotone, jumpy) rating error, then walk the segment's threshold
    /// pieces in order — bisecting a continuous piece that crosses zero, or
    /// parking on a threshold whose jump swallows the root.
    fn solve_rating(&self, v_working: f64, net_rain_mm: f64, nrows: usize, start_row: usize)
        -> (f64, [f64; MAX_DS_LINKS], f64, usize, f64)
    {
        // Hot-path precompute: sanitized demands, step capacities, and
        // effective thresholds (-inf for outlets with no MOL, so `v > m`
        // is unconditionally true for them). The fused outflow closure is
        // then a handful of compares and mins — no enum matching, no array
        // building, per error evaluation.
        let d = self.sanitized_dues();
        let curves = &self.cap_curves;
        let outflow_at = |v: f64, spill: f64| -> f64 {
            let d1 = (d[0] - spill).max(0.0);
            let mut o = spill;
            if d1 > 0.0 { o += d1.min(Self::cap_left(&curves[0], v)); }
            if d[1] > 0.0 { o += d[1].min(Self::cap_left(&curves[1], v)); }
            if d[2] > 0.0 { o += d[2].min(Self::cap_left(&curves[2], v)); }
            if d[3] > 0.0 { o += d[3].min(Self::cap_left(&curves[3], v)); }
            o
        };
        let compute_error = |row: usize| -> f64 {
            let v = self.dimensions.get_value(row, VOLU);
            let area = self.dimensions.get_value(row, AREA);
            let spill = self.dimensions.get_value(row, SPIL).max(0.0);
            v - (v_working + net_rain_mm * area - outflow_at(v, spill))
        };

        // Bracket the table segment (shared with the legacy solver; see
        // `bracket_segment`), then walk that segment's threshold pieces below.
        let (row, error_prev, error_hi) = match bracket_segment(nrows, start_row, compute_error) {
            Bracket::Floor => return self.rating_floor(v_working, net_rain_mm),
            Bracket::Segment { row, error_prev, error_hi } => (row, error_prev, error_hi),
        };

        let seg = Segment::from_row(&self.dimensions, row);
        let Segment { v_lo, v_hi, .. } = seg;
        let lerp = |v: f64| seg.lerp(v);
        let err_at = |v: f64| -> f64 {
            let (area, spill) = lerp(v);
            v - (v_working + net_rain_mm * area - outflow_at(v, spill))
        };
        let refine = |mut a: f64, mut b: f64, mut e_a: f64, mut e_b: f64| -> f64 {
            // Illinois false position. Preconditions: e_a < 0 <= e_b, error
            // continuous on (a, b). Within a piece the error is linear except
            // for ds_1's spill-topping kinks, so this lands exactly in one
            // step on the common path and converges superlinearly otherwise.
            let mut side = 0i8;
            for _ in 0..32 {
                let denom = e_b - e_a;
                let mut m = if denom > 0.0 { a + (b - a) * (-e_a / denom) } else { 0.5 * (a + b) };
                if !(m > a && m < b) {
                    m = 0.5 * (a + b);
                }
                let e_m = err_at(m);
                // The first secant is exact (to FP) on a linear piece; accept
                // any residual at rounding scale rather than creeping on it.
                if e_m.abs() <= 1e-12 * (1.0 + b.abs()) || b - a <= 1e-12 * (1.0 + b.abs()) {
                    return m;
                }
                if e_m < 0.0 {
                    a = m;
                    e_a = e_m;
                    if side == -1 { e_b *= 0.5; }
                    side = -1;
                } else {
                    b = m;
                    e_b = e_m;
                    if side == 1 { e_a *= 0.5; }
                    side = 1;
                }
            }
            0.5 * (a + b)
        };

        // Exact solve on one piece (no curve breakpoints inside, so every
        // capacity is linear across it). With all capacities CONSTANT on the
        // piece — the MOL and MOL+capacity forms — the outflow has at most
        // three linear branches in v (spill covers ds_1's due / the outlet
        // tops up to the due / the outlet is capacity-bound): solve each
        // exactly and keep the self-consistent one. This is what keeps steep
        // spill segments (1e9 ML/ML kinks) closed-form instead of iterated.
        // With a capacity RAMP on the piece (rating tables), the outflow is
        // still linear unless a min() switches branch inside: solve from the
        // endpoint outflows and verify, falling back to Illinois otherwise.
        let solve_piece = |a: f64, b: f64, e_a: f64, e_b: f64| -> f64 {
            let (area_a, spill_a) = lerp(a);
            let (area_b, spill_b) = lerp(b);
            let solve_lin = |o_a: f64, o_b: f64| -> Option<f64> {
                crossing(
                    a,
                    b,
                    a - (v_working + net_rain_mm * area_a - o_a),
                    b - (v_working + net_rain_mm * area_b - o_b),
                )
            };
            // Per-outlet capacity endpoints from the interior side of the
            // piece (from above at a, from below at b).
            let mut cap_a = [0.0f64; MAX_DS_LINKS];
            let mut cap_b = [0.0f64; MAX_DS_LINKS];
            let mut caps_constant = true;
            for i in 0..MAX_DS_LINKS {
                cap_a[i] = Self::cap_right(&curves[i], a);
                cap_b[i] = Self::cap_left(&curves[i], b);
                if cap_a[i] != cap_b[i] {
                    caps_constant = false;
                }
            }
            if !caps_constant {
                // A capacity ramps across the piece. Outflow from endpoint
                // evaluations is exact unless a min() crosses inside; verify.
                let o_a = spill_a
                    + (d[0] - spill_a).max(0.0).min(cap_a[0])
                    + d[1].min(cap_a[1]) + d[2].min(cap_a[2]) + d[3].min(cap_a[3]);
                let o_b = spill_b
                    + (d[0] - spill_b).max(0.0).min(cap_b[0])
                    + d[1].min(cap_b[1]) + d[2].min(cap_b[2]) + d[3].min(cap_b[3]);
                if let Some(v) = solve_lin(o_a, o_b) {
                    if err_at(v).abs() <= 1e-9 * (1.0 + v.abs()) {
                        return v;
                    }
                }
                return refine(a, b, e_a, e_b);
            }
            let mut k = 0.0;
            for i in 1..MAX_DS_LINKS {
                k += d[i].min(cap_a[i]);
            }
            let c0 = cap_a[0];
            let d1 = d[0];
            let spill_at_v = |v: f64| spill_a + (spill_b - spill_a) * (v - a) / (b - a);
            // Branch 1: spill covers ds_1's due (outlet closed): o = s + k.
            // With c0 == 0 the outlet contributes nothing regardless, so the
            // branch condition is unconditional.
            if let Some(v) = solve_lin(spill_a + k, spill_b + k) {
                if c0 == 0.0 || spill_at_v(v) >= d1 {
                    return v;
                }
            }
            // Branch 2: the outlet tops spill up to the due: o = d1 + k.
            if let Some(v) = solve_lin(d1 + k, d1 + k) {
                let s = spill_at_v(v);
                if s <= d1 && d1 - s <= c0 {
                    return v;
                }
            }
            // Branch 3: the outlet is capacity-bound: o = s + c0 + k.
            if c0.is_finite() && c0 > 0.0 {
                if let Some(v) = solve_lin(spill_a + c0 + k, spill_b + c0 + k) {
                    if d1 - spill_at_v(v) >= c0 {
                        return v;
                    }
                }
            }
            refine(a, b, e_a, e_b)
        };

        // Curve breakpoints inside [v_lo, v_hi], ascending: piece boundaries
        // for the walk (steps carry jumps; ramps just kink). The merged
        // sorted list is built once at init; here it is only sliced.
        let bp_start = self.cap_breakpoints.partition_point(|&b| b < v_lo);
        let bp_end = self.cap_breakpoints.partition_point(|&b| b <= v_hi);
        let thresholds = &self.cap_breakpoints[bp_start..bp_end];

        // Walk the pieces: from each position with a (right-limit) error still
        // negative, either the next continuous piece crosses zero (bisect it),
        // or the next threshold's jump swallows the root (park on it).
        let mut pos = v_lo;
        let mut e_pos = error_prev;
        for &t in thresholds.iter() {
            if t > pos {
                let e_left = err_at(t);
                if e_pos < 0.0 && e_left >= 0.0 {
                    return self.rating_attribution(solve_piece(pos, t, e_pos, e_left), row, v_working, net_rain_mm);
                }
                pos = t;
                e_pos = e_left;
            }
            if e_pos < 0.0 {
                let (_, spill_t) = lerp(t);
                let jump = self.rating_jump_at(t, spill_t);
                if e_pos + jump >= 0.0 {
                    return self.rating_park_at(t, row, v_working, net_rain_mm);
                }
                e_pos += jump;
            }
        }
        if pos < v_hi && e_pos < 0.0 && error_hi >= 0.0 {
            return self.rating_attribution(solve_piece(pos, v_hi, e_pos, error_hi), row, v_working, net_rain_mm);
        }

        // Ceiling case (error still negative at the table top): the region
        // above is linear with all thresholds' outlets flowing — extrapolate,
        // guarding against divergence like the main solver.
        let v_probe = v_hi + (v_hi - v_lo).max(1.0);
        let e_probe = err_at(v_probe);
        let start_v = pos.max(v_hi);
        let e_start = if pos >= v_hi { e_pos } else { error_hi };
        if e_start < 0.0 && e_probe > e_start {
            let x = -e_start / (e_probe - e_start);
            let v = start_v + (v_probe - start_v) * x;
            return self.rating_attribution(v, row, v_working, net_rain_mm);
        }
        self.rating_attribution(v_hi, row, v_working, net_rain_mm)
    }

    /// The solve for a storage with no outlet curves: find the equilibrium
    /// volume, then attribute the flows that produced it.
    ///
    /// Bit-identical with the pre-outlet-redesign solver, expression for
    /// expression — external users diff outputs against a pinned baseline, so
    /// the arithmetic here is fixed, not merely conventional. The rating
    /// solver's outflow function is algebraically the same thing when no curve
    /// is configured, but not the same in floating point; that is why this
    /// path exists rather than deferring to it.
    ///
    /// Returns (final_volume, ds_flows[4], spill, table_row, area)
    fn solve_no_rating(
        &self,
        v_initial: f64,
        net_rain_mm: f64,
        nrows: usize,
        start_row: usize,
    ) -> (f64, [f64; MAX_DS_LINKS], f64, usize, f64) {
        // Sanitized dues (NaN / non-positive => 0) — the raw values would
        // poison the equilibrium error or manufacture water.
        let dues = self.sanitized_dues();
        let (v_solved, row, legacy) =
            self.solve_equilibrium(&dues, v_initial, net_rain_mm, nrows, start_row);

        // Evaluate the solution point and allocate.
        let area = self.dimensions.interpolate_row(row, VOLU, AREA, v_solved);
        let spill = self.dimensions.interpolate_row(row, VOLU, SPIL, v_solved).max(0.0);

        let mut ds_flows = [0.0; MAX_DS_LINKS];
        let v_final;
        if legacy {
            // Interior equilibrium: attribute flows with the historical
            // expressions so results stay bit-identical with the pre-outlet
            // solver. v_final is the solved equilibrium volume.
            v_final = v_solved;
            if spill >= dues[0] {
                // Spill satisfies ds_1's release due: attribute from mass
                // balance — the interpolated spill can carry large FP error
                // when the volume sits on a steep spill curve, whereas
                // v_initial - v_final stays accurate.
                let mut remaining = (v_initial + net_rain_mm * area - v_final).max(0.0);
                let ds1_flow = spill.min(remaining);
                ds_flows[0] = ds1_flow;
                remaining -= ds1_flow;
                for (flow, due) in ds_flows.iter_mut().zip(dues.iter()).skip(1) {
                    if *due > 0.0 && remaining > EPSILON {
                        *flow = due.min(remaining);
                        remaining -= *flow;
                    }
                }
            } else {
                // Order-limited: release the dues exactly (no FP noise from
                // mass balance).
                ds_flows[0] = dues[0].max(spill);
                ds_flows[1..].copy_from_slice(&dues[1..]);
            }
        } else {
            // The solution was clamped to the table floor or ceiling: the
            // demanded outflow was unmeetable, so grant the dues greedily in
            // priority order from the water actually available, and define
            // v_final = W - spill - sum(granted) so volume and flows
            // reconcile exactly — mass balance closes by construction.
            let w = v_initial + net_rain_mm * area;
            let mut remaining = (w - spill).max(0.0);
            let d1 = (dues[0] - spill).max(0.0);
            for (flow, due) in ds_flows.iter_mut().zip([d1, dues[1], dues[2], dues[3]].iter()) {
                let give = due.min(remaining);
                *flow = give;
                remaining -= give;
            }
            let granted: f64 = ds_flows.iter().sum();
            ds_flows[0] += spill;
            v_final = (w - spill - granted).max(0.0);
        }

        (v_final, ds_flows, spill, row, area)
    }

    /// Solves the backward Euler equation for equilibrium volume in flow phase.
    ///
    /// Resolves this timestep's release demands, then dispatches on the outlet
    /// configuration — decided once at `initialise`, not per evaluation:
    ///
    /// - any outlet curve => [`solve_rating`](Self::solve_rating), where the
    ///   outflow steps at each MOL threshold;
    /// - no outlet curves => [`solve_no_rating`](Self::solve_no_rating),
    ///   the plain solve, bit-identical with the pre-outlet solver.
    ///
    /// The two keep separate outflow arithmetic on purpose; see
    /// [`bracket_segment`] for what is shared between them and why nothing
    /// more can be.
    ///
    /// Returns (final_volume, ds_flows[4], spill, table_row, area)
    fn solve_backward_euler(
        &mut self,
        v_initial: f64,
        net_rain_mm: f64,
        data_cache: &mut DataCache,
    ) -> (f64, [f64; MAX_DS_LINKS], f64, usize, f64) {
        let nrows = self.dimensions.nrows();

        // Compute all release demands once (orders or forced releases)
        for i in 0..MAX_DS_LINKS {
            self.ds_release_due[i] = Self::check_forced_release(
                data_cache,
                &self.ds_force_release_input[i],
                self.ds_orders_due[i]
            );
        }

        if self.has_mol {
            self.solve_rating(v_initial, net_rain_mm, nrows, self.previous_istop)
        } else {
            self.solve_no_rating(v_initial, net_rain_mm, nrows, self.previous_istop)
        }
    }

    /// Solves the flow phase for a timestep whose level is forced to a supplied
    /// value.
    ///
    /// There is no equilibrium to search for: the backward Euler solve exists
    /// to find the end-of-step volume, and forcing the level supplies it, so
    /// this evaluates rather than solves. Spill and area are read AT the forced
    /// volume — the same end-of-step semantics
    /// [`solve_rating`](Self::solve_rating) uses so that every flux reported
    /// belongs to the level actually reported.
    ///
    /// Releases are capped by outlet capacity but not by the water available.
    /// Once the end-of-day volume is given, it is an artefact of the forcing
    /// rather than a physical fact, and capping against it would fold a data
    /// problem quietly into the adjustment instead of showing it.
    ///
    /// Returns (adjustment_volume, ds_flows[4], spill, area), where
    /// adjustment_volume is the volume the storage is adjusted BY — positive
    /// when forcing had to create water.
    fn solve_forced_level(
        &mut self,
        forced_vol: f64,
        row: usize,
        net_rain_mm: f64,
        data_cache: &mut DataCache,
    ) -> (f64, [f64; MAX_DS_LINKS], f64, f64) {
        // Compute all release demands once (orders or forced releases)
        for i in 0..MAX_DS_LINKS {
            self.ds_release_due[i] = Self::check_forced_release(
                data_cache,
                &self.ds_force_release_input[i],
                self.ds_orders_due[i]
            );
        }

        // Sanitized dues (NaN / non-positive => 0) — the raw values would
        // poison the balance or manufacture water.
        let dues = self.sanitized_dues();

        let spill = self.dimensions.interpolate_row(row, VOLU, SPIL, forced_vol).max(0.0);
        let area = self.dimensions.interpolate_row(row, VOLU, AREA, forced_vol);

        // ----------------
        // Respect the MOLs
        // ----------------

        // Cap to outlet maximum at this level
        let cap = |i: usize| -> f64 { Self::cap_right(&self.cap_curves[i], forced_vol) };

        // ds_1 carries the spill and its outlet tops that up towards the due;
        // ds_2..4 release their dues alone.
        let mut ds_flows = [0.0; MAX_DS_LINKS];
        ds_flows[0] = spill + (dues[0] - spill).max(0.0).min(cap(0));
        for i in 1..MAX_DS_LINKS {
            ds_flows[i] = dues[i].min(cap(i));
        }

        // Where the volume would have landed had the level not been forced.
        let total_outflow: f64 = ds_flows.iter().sum();
        let unforced_vol = self.volume + net_rain_mm * area - total_outflow;

        // Positive = water created, negative = water destroyed
        let adjustment_vol = forced_vol - unforced_vol;

        (adjustment_vol, ds_flows, spill, area)
    }

    /// Finds the equilibrium volume for a storage with no outlet curves:
    /// v = W(v) - O(v), with W the available water (v_working +
    /// net_rain*area(v)) and O the unconstrained outflow.
    /// Uses exponential expansion + bisection to find the table row, then an
    /// exact linear solve within the segment (including the max(spill, order)
    /// kink on ds_1).
    /// Returns (volume, row, interior): `row` is the lower row of the
    /// solution segment; `interior` is true for a genuine equilibrium (the
    /// caller attributes flows from the dues), false when the solution was
    /// clamped to the table floor or ceiling (the caller must cap flows by
    /// the water actually available).
    fn solve_equilibrium(
        &self,
        dues: &[f64; MAX_DS_LINKS],
        v_working: f64,
        net_rain_mm: f64,
        nrows: usize,
        start_row: usize,
    ) -> (f64, usize, bool) {
        // Error function: positive means solution is at or below this row
        let compute_error = |row: usize| -> f64 {
            Self::equilibrium_error(
                dues,
                self.dimensions.get_value(row, VOLU),
                self.dimensions.get_value(row, AREA),
                self.dimensions.get_value(row, SPIL).max(0.0),
                v_working,
                net_rain_mm,
            )
        };

        // Bracket the table segment. Both floor cases (bracket on row 0, or a
        // non-negative error at the lower bracket row) land in Bracket::Floor;
        // the ceiling case (error still negative at the table top) falls
        // through to the segment solve, which extrapolates beyond the table.
        let row = match bracket_segment(nrows, start_row, compute_error) {
            Bracket::Floor => return (self.dimensions.get_value(0, VOLU), 0, false),
            Bracket::Segment { row, .. } => row,
        };
        let seg = Segment::from_row(&self.dimensions, row);

        // Exact within-segment solve (including the ds_1 spill kink and, in
        // the ceiling case, extrapolation beyond the table top). The
        // candidate satisfies the mass balance with the full dues released,
        // so the caller attributes flows from the dues directly.
        if let Some(v) = Self::solve_segment_unconstrained(dues, v_working, net_rain_mm, &seg) {
            return (v, row, true);
        }
        // Degenerate segment (errors do not converge downhill): clamp to the
        // top row and let the caller cap flows by the available water.
        (seg.v_hi, row, false)
    }

    /// The historical unconstrained within-segment solve, kept expression-for-
    /// expression compatible with the pre-MOL-redesign solver: straight linear
    /// interpolation of the error, with exact handling of the max(spill, ds_1
    /// release due) kink. Returns None when the segment is degenerate (errors
    /// do not converge downhill), mirroring the old floor/ceiling guards.
    fn solve_segment_unconstrained(
        dues: &[f64; MAX_DS_LINKS],
        v_working: f64,
        net_rain_mm: f64,
        seg: &Segment,
    ) -> Option<f64> {
        let &Segment { v_lo, v_hi, area_lo, area_hi, spill_lo, spill_hi } = seg;
        let ds1_required_flow = dues[0];
        let ds234_orders: f64 = dues[1..].iter().sum();

        // The outflow term max(spill(v), ds1_required_flow) kinks at the volume
        // where the interpolated spill crosses the required flow. If that
        // crossing lies on this segment, the error is piecewise linear and
        // interpolating straight across finds a volume inconsistent with the
        // outflow actually released — the gap leaks out of the mass balance
        // (order-limited days just above FSL at Proserpine's Peter Faust Dam,
        // ~45 ML/d). Solve each linear branch exactly and keep the
        // self-consistent one; both are exact because area and spill are linear
        // on the segment (and on its extrapolation beyond the top row).
        if ds1_required_flow > spill_lo && spill_hi > spill_lo {
            let spill_at = |v: f64| spill_lo + (spill_hi - spill_lo) * (v - v_lo) / (v_hi - v_lo);
            // Solve v = v_working + net_rain*area(v) - outflow(v) - ds234 with
            // outflow linear between the given endpoint values. None when the
            // branch has no downhill crossing (mirrors the guards above).
            let solve_branch = |outflow_lo: f64, outflow_hi: f64| -> Option<f64> {
                crossing(
                    v_lo,
                    v_hi,
                    v_lo - (v_working + net_rain_mm * area_lo - outflow_lo - ds234_orders),
                    v_hi - (v_working + net_rain_mm * area_hi - outflow_hi - ds234_orders),
                )
            };
            // Below the crossing the required flow governs: outflow is constant.
            if let Some(v) = solve_branch(ds1_required_flow, ds1_required_flow) {
                if spill_at(v) <= ds1_required_flow {
                    return Some(v);
                }
            }
            // Above the crossing the spill governs: outflow follows the spill
            // line. Computed with the historical spill-limited-pass
            // expressions (spill + orders, straight interpolation);
            // algebraically this equals solve_branch(spill_lo, spill_hi),
            // differing only in FP association.
            {
                let total_lo = spill_lo + ds234_orders;
                let total_hi = spill_hi + ds234_orders;
                let e_lo = v_lo - (v_working + net_rain_mm * area_lo - total_lo);
                let e_hi = v_hi - (v_working + net_rain_mm * area_hi - total_hi);
                let d = e_lo - e_hi;
                if e_lo < 0.0 && d < 0.0 {
                    let v = v_lo + (v_hi - v_lo) * (e_lo / d);
                    if spill_at(v) >= ds1_required_flow {
                        return Some(v);
                    }
                }
            }
            // Neither branch self-consistent (degenerate segment): fall through
            // to the straight interpolation rather than inventing a solution.
        }

        // Straight interpolation with the historical error expression: the
        // outflow is the same on both endpoints' side of any kink, so the
        // error is linear across the segment.
        let compute_error_old = |v: f64, area: f64, spill: f64| -> f64 {
            let ds1_flow = spill.max(ds1_required_flow);
            let total_outflow = ds1_flow + ds234_orders;
            let predicted = v_working + net_rain_mm * area - total_outflow;
            v - predicted
        };
        let error_prev = compute_error_old(v_lo, area_lo, spill_lo);
        let error_hi = compute_error_old(v_hi, area_hi, spill_hi);
        // A genuine bracket (error_hi >= 0) gives x in (0, 1]. In the ceiling
        // case (error_hi < 0) x > 1 extrapolates beyond the table, which is
        // legitimate only while the errors still converge (error_hi >
        // error_prev). Anything else is degenerate here: the caller falls
        // back to the capped bisection or the top row.
        crossing(v_lo, v_hi, error_prev, error_hi)
    }

    /// Sets `self.exists_bool` for this timestep, and records the driving value.
    ///
    /// Called once per timestep, from the flow phase. `exists` deliberately does not
    /// reach the order phase: `order_through` is baked into the ordering solution at
    /// setup (it sizes the order buffers), so a storage cannot switch between
    /// supplying and ordering-through part-way through a run. A storage that does not
    /// exist still orders exactly as it would otherwise; it simply cannot operate in
    /// any controlled way, because the flow phase passes everything straight through.
    fn check_if_exists(&mut self, data_cache: &mut DataCache) {
        // Not configured => the storage always exists.
        let exists_val = if self.exists_configured { self.exists.get_value(data_cache) } else { 1.0 };
        self.exists_bool = !(exists_val.is_nan() || exists_val == 0.0);
        if let Some(idx) = self.recorder_idx_exists {
            data_cache.add_value_at_index(idx, exists_val);
        }
    }
}

impl StorageNode {
    /// Whether this storage orders upstream to reach a target. Valid after initialise.
    pub fn has_target(&self) -> bool {
        // An explicit match ensures compiler checked exhaustiveness.
        match self.ordering {
            StorageOrdering::TargetLevel | StorageOrdering::TargetLevelFixed { .. } => true,
            StorageOrdering::TargetVolume => true,
            StorageOrdering::Through => false,
            StorageOrdering::None => false,
        }
    }

    /// Order what is needed to reach `target_volume`. The forecast assumes:
    /// - all previous orders will arrive. (Previous orders are stored in the
    ///   target_order_buffer so we can work out what is en route. A buffer of zero
    ///   length means there is no travel time. The order we place today will arrive
    ///   today and nothing is ever en route.)
    /// - no rainfall, evap, or seepage
    /// - no additional inflows will arrive
    /// - today's downstream orders will be released
    /// - no subsequent releases will be made
    #[inline]
    fn order_to_target(&mut self, data_cache: &mut DataCache, target_volume: f64) {
        //TODO: it could be possible to keep a running forecast inflow here, add new orders
        // to it and subtract orders as they pop out of the buffer (rather than summing the
        // order buffer every time). It may be noticeable for long travel times.
        let inflows = self.target_order_buffer.sum();
        let known_usage: f64 = self.ds_orders_due.iter().sum();
        let adjustment = self.forecast_volume_adjustment.get_value(data_cache);
        let forecast_volume = self.volume + inflows - known_usage + adjustment;
        self.record_forecast(data_cache, forecast_volume, adjustment);
        self.us_orders = (target_volume - forecast_volume).max(0.0);
        // push hands back the order leaving the buffer - the one arriving today - so
        // what is on its way at the end of the step, today's order included, is the
        // sum already taken, plus today's, less that, with no second pass.
        let arriving = self.target_order_buffer.push(self.us_orders);
        self.record_orders(data_cache, inflows + self.us_orders - arriving);
    }

    /// Record a level target and the volume it converts to.
    #[inline]
    fn record_target(&self, data_cache: &mut DataCache, target_level: f64, target_volume: f64) {
        if let Some(idx) = self.recorder_idx_target_level {
            data_cache.add_value_at_index(idx, target_level);
        }
        if let Some(idx) = self.recorder_idx_target_volume {
            data_cache.add_value_at_index(idx, target_volume);
        }
    }

    /// Record the forecast volume a target order is based on, and its adjustment.
    #[inline]
    fn record_forecast(&self, data_cache: &mut DataCache, forecast_volume: f64, adjustment: f64) {
        if let Some(idx) = self.recorder_idx_forecast_volume {
            data_cache.add_value_at_index(idx, forecast_volume);
        }
        if let Some(idx) = self.recorder_idx_forecast_volume_adjustment {
            data_cache.add_value_at_index(idx as usize, adjustment);
        }
    }

    /// Record the order this storage places upstream and what is on its way to it. Out of
    /// line and cold, to keep the recording out of run_order_phase's body (ADR-0004 §3.4).
    #[cold]
    #[inline(never)]
    fn record_orders(&self, data_cache: &mut DataCache, orders_en_route: f64) {
        if let Some(idx) = self.recorder_idx_order {
            data_cache.add_value_at_index(idx, self.us_orders);
        }
        if let Some(idx) = self.recorder_idx_orders_en_route {
            data_cache.add_value_at_index(idx, orders_en_route);
        }
    }
}

impl StorageNode {
    /// Takes the water released through outlets with no link out of the outlet flows and
    /// their total: it has left the model here. Out of line, so that the flow phase of a
    /// storage with no such release holds one test and a call (ADR-0004 §3.1).
    #[cold]
    #[inline(never)]
    fn drop_releases_to_no_outlet(&mut self) {
        for i in 1..MAX_DS_LINKS {
            if !self.outlet_linked[i] {
                self.ds_flows[i] = 0.0;
            }
        }
        self.dsflow = self.ds_flows.iter().sum();
    }

    /// Lets pond demand that the stored water could not meet take this timestep's net
    /// rain on the empty storage: rain less evaporation and seepage, on the empty storage area.
    /// The empty storage area is the area in the first row of the dimensions table.
    /// What it takes leaves the working volume before the solve, which then stands
    /// below zero by that much and is made up by the rain. An empty storage area of 0 has no
    /// rain to give. Inlined, and not marked cold: a storage that is empty often has
    /// unmet pond demand on many of its timesteps (ADR-0004 §3.4).
    #[inline]
    fn divert_net_rain_on_empty_storage(&mut self, pond_demand: f64, net_rain_mm: f64) {
        let net_rain_vol = net_rain_mm * self.dimensions.get_value(0, AREA);
        if net_rain_vol > 0.0 {
            let diversion = (pond_demand - self.pond_diversion).min(net_rain_vol);
            self.pond_diversion += diversion;
            self.volume -= diversion;
        }
    }

    /// Limits the losses of a storage that ended the timestep empty to the water
    /// available: `held`, the volume before the solve, plus the gains. Rain is a gain,
    /// and evaporation and seepage are losses. A negative rate runs the other way, so
    /// each flux counts by its direction (ADR-0038 §8). Gains stay in full. Each loss
    /// was set to its rate x area, so scaling them alike shares the water in proportion
    /// to their rates. The solvers have already cut the releases to what the losses
    /// leave, so the node balance closes. Inlined, and not marked cold: a farm storage
    /// is empty often, so this runs on many of its timesteps (ADR-0004 §3.4).
    ///
    /// The rule is ADR-0038 §3. Its placement here, after either solver, was measured
    /// against two others that passed the same tests (2026-12-31, speed suite, medians
    /// of 100 to 150 interleaved runs against main):
    ///   * Noting the shortfall inside each solver's floor branch, with the solvers
    ///     taking `&mut self` and one more field on the node, ran 3% to 7% slower on
    ///     tests 4, 10 and 11. It executed no more instructions, so count is no guide.
    ///   * Deciding the dry-out before the solve, behind a flag set at initialise,
    ///     matched this placement where the empty storage area is zero. On copies of
    ///     tests 4 and 7 with one above zero it ran 2.0% and 0.8% slower.
    ///   * This limiter out of line and `#[cold]`, called whenever a timestep ended
    ///     empty, cost about 1% on 7_fields. Inlined, and skipped where the area is
    ///     zero, 7_fields runs at the speed of main.
    #[inline]
    fn limit_losses_to(&mut self, held: f64) {
        let gains = self.rain_vol.max(0.0) - self.evap_vol.min(0.0) - self.seep_vol.min(0.0);
        let losses = self.evap_vol.max(0.0) + self.seep_vol.max(0.0) - self.rain_vol.min(0.0);
        let available = (held + gains).max(0.0);
        if losses > available {
            let share = available / losses;
            if self.rain_vol < 0.0 { self.rain_vol *= share; }
            if self.evap_vol > 0.0 { self.evap_vol *= share; }
            if self.seep_vol > 0.0 { self.seep_vol *= share; }
        }
    }
}

impl Node for StorageNode {

    fn initialise(&mut self, data_cache: &mut DataCache, _account_manager: &mut AccountManager) -> Result<(),String> {
        // Initialize only internal state
        self.internal_mbal = 0.0;
        self.usflow = 0.0;
        self.dsflow = 0.0;
        self.ds_flows = [0.0; MAX_DS_LINKS];
        self.volume = self.vol_initial;
        self.level = 0.0;
        self.rain_vol = 0.0;
        self.evap_vol = 0.0;
        self.seep_vol = 0.0;
        self.pond_diversion = 0.0;
        self.spill = 0.0;
        self.previous_istop = 0;
        self.exists_bool = true;
        self.is_forcing_level  = false; 
        self.was_forcing_level = false; 
        self.sid_adjustment_volume = 0.0;
        // Orders are run state, so no run starts with another's. us_orders is the one
        // that matters: StorageOrdering::None never writes it, so a previous run's
        // order would persist. The downstream orders are cleared with it.
        self.us_orders = 0.0;
        self.ds_orders = [0.0; MAX_DS_LINKS];
        self.ds_orders_due = [0.0; MAX_DS_LINKS];

        // Checks
        if self.dimensions.nrows() < 2 {
            let message = format!("Error in node '{}'. Storage dimension table must have at least 2 rows.", self.name);
            return Err(message);
        }
        if self.dimensions.get_value(0, VOLU) != 0_f64 {
            let message = format!("Error in node '{}'. Storage dimension table must begin with volume=0.", self.name);
            return Err(message);
        }
        // The empty storage area is the surface an empty storage presents to rain, evaporation
        // and seepage. It may be 0. Each of them is multiplied by it, so it must be finite,
        // and a negative area would turn rain into a loss (ADR-0034 §2).
        let empty_storage_area = self.dimensions.get_value(0, AREA);
        if !empty_storage_area.is_finite() || empty_storage_area < 0_f64 {
            let message = format!(
                "Error in node '{}'. Storage dimension table must begin with an area that is finite and not negative, but was {}.",
                self.name, empty_storage_area
            );
            return Err(message);
        }
        // Spill at the empty row would release water the storage doesn't
        // hold (the solver adds spill to ds_1 uncapped by contents).
        if self.dimensions.get_value(0, SPIL) > 0_f64 {
            let message = format!("Error in node '{}'. Storage dimension table must begin with spill=0.", self.name);
            return Err(message);
        }

        // Validate that volumes are strictly increasing (required for solver interpolation)
        for i in 1..self.dimensions.nrows() {
            if self.dimensions.get_value(i, VOLU) <= self.dimensions.get_value(i - 1, VOLU) {
                let message = format!(
                    "Error in node '{}'. Storage dimension table volumes must be strictly increasing (violation at row {}).",
                    self.name, i + 1
                );
                return Err(message);
            }
        }

        // Build each outlet's canonical capacity-vs-volume curve from its
        // definition (levels converted through the dimensions table). The
        // MOL forms become two-point steps; a MOL at the table floor with
        // unlimited capacity is no constraint at all and stays empty, so
        // such storages keep the legacy solver path.
        //
        // Every outlet level must lie inside the dimensions table's level
        // range: an out-of-range MOL previously interpolated to NaN and the
        // constraint silently vanished — a loud config error is the honest
        // behaviour.
        let lev_range = (
            self.dimensions.get_value(0, LEVL),
            self.dimensions.get_value(self.dimensions.nrows() - 1, LEVL),
        );
        let node_name = self.name.clone();
        let check_level = move |lev: f64, i: usize| -> Result<(), String> {
            if lev.is_nan() || lev < lev_range.0 || lev > lev_range.1 {
                return Err(format!(
                    "Error in node '{}'. ds_{}_outlet level {} lies outside the \
                     dimensions table's level range [{}, {}].",
                    node_name, i + 1, lev, lev_range.0, lev_range.1
                ));
            }
            Ok(())
        };
        // Capacities must be finite, non-negative, and (within a rating
        // table) non-decreasing — a negative capacity would release negative
        // flow and create water; a decreasing one can create multiple
        // equilibria. Validated here as well as at parse, because the Rust
        // API constructs OutletDefinition values directly.
        let cap_node_name = self.name.clone();
        let check_capacity = move |cap: f64, i: usize| -> Result<(), String> {
            if cap.is_nan() || !cap.is_finite() || cap < 0.0 {
                return Err(format!(
                    "Error in node '{}'. ds_{}_outlet capacity {} must be finite and non-negative.",
                    cap_node_name, i + 1, cap
                ));
            }
            Ok(())
        };
        for i in 0..MAX_DS_LINKS {
            let curve: Vec<(f64, f64)> = match &self.outlet_definition[i] {
                OutletDefinition::None => Vec::new(),
                OutletDefinition::OutletWithMOL(level) => {
                    check_level(*level, i)?;
                    let m = self.dimensions.interpolate(LEVL, VOLU, *level);
                    if m > 0.0 { vec![(m, 0.0), (m, f64::INFINITY)] } else { Vec::new() }
                }
                OutletDefinition::OutletWithMOLAndCapacity(level, capacity) => {
                    check_level(*level, i)?;
                    check_capacity(*capacity, i)?;
                    let m = self.dimensions.interpolate(LEVL, VOLU, *level);
                    vec![(m.max(0.0), 0.0), (m.max(0.0), *capacity)]
                }
                OutletDefinition::OutletWithRatingTable(points) => {
                    if points.len() < 2 {
                        return Err(format!(
                            "Error in node '{}'. ds_{}_outlet rating table needs at least 2 \
                             (level, capacity) points.",
                            self.name, i + 1
                        ));
                    }
                    let nrows = self.dimensions.nrows();
                    let mut curve = Vec::with_capacity(points.len());
                    for (idx, &(lev, cap)) in points.iter().enumerate() {
                        check_level(lev, i)?;
                        check_capacity(cap, i)?;
                        if idx > 0 {
                            let (lev0, cap0) = points[idx - 1];
                            if lev < lev0 || cap < cap0 {
                                return Err(format!(
                                    "Error in node '{}'. ds_{}_outlet rating levels and \
                                     capacities must be non-decreasing.",
                                    self.name, i + 1
                                ));
                            }
                            // Capacity is linear in LEVEL between rating
                            // points; insert a breakpoint at every dimension
                            // row the segment crosses so it is exactly linear
                            // in VOLUME between consecutive curve points.
                            if lev > lev0 {
                                for r in 0..nrows {
                                    let lr = self.dimensions.get_value(r, LEVL);
                                    if lr > lev0 && lr < lev {
                                        let c = cap0 + (cap - cap0) * (lr - lev0) / (lev - lev0);
                                        curve.push((self.dimensions.get_value(r, VOLU), c));
                                    }
                                }
                            }
                        }
                        curve.push((self.dimensions.interpolate(LEVL, VOLU, lev), cap));
                    }
                    curve
                }
            };
            self.cap_curves[i] = curve;
        }
        self.has_mol = self.cap_curves.iter().any(|c| !c.is_empty());

        // Merge every curve's breakpoint volumes into one sorted, deduped
        // list, built once here so the solver never rebuilds or re-sorts it
        // per timestep — and never has to cap how many it can carry.
        self.cap_breakpoints.clear();
        for curve in self.cap_curves.iter() {
            self.cap_breakpoints.extend(curve.iter().map(|p| p.0));
        }
        self.cap_breakpoints.sort_by(|a, b| a.partial_cmp(b).unwrap());
        self.cap_breakpoints.dedup();

        // Resolve how the storage orders upstream: order_through overrides a target
        let has_target_volume = !matches!(&self.target_volume, DynamicInput::None { .. });
        let has_target_level = !matches!(&self.target_level, DynamicInput::None { .. });
        if has_target_volume && has_target_level {
            let message = format!("Error in node '{}'. Storage cannot have both target_level and target_volume.", self.name);
            return Err(message);
        }
        if !has_target_volume && !has_target_level
            && !matches!(&self.forecast_volume_adjustment, DynamicInput::None { .. }) {
            let message = format!("Error in node '{}'. forecast_volume_adjustment needs a target_level or target_volume.", self.name);
            return Err(message);
        }
        self.ordering = if self.order_through {
            StorageOrdering::Through
        } else {
            match &self.target_level {
                DynamicInput::None { .. } if has_target_volume => StorageOrdering::TargetVolume,
                DynamicInput::None { .. } => StorageOrdering::None,
                // Constant for the whole run (nodes re-initialise each run), so convert once
                DynamicInput::Constant { .. } | DynamicInput::DirectConstantReference { .. } => {
                    let level = self.target_level.get_value(data_cache);
                    let volume = self.dimensions.interpolate_or_extrapolate(LEVL, VOLU, level);
                    StorageOrdering::TargetLevelFixed { level, volume }
                }
                _ => StorageOrdering::TargetLevel,
            }
        };

        // Check once whether an "exists" input was configured (default: storage always exists)
        self.exists_configured = !matches!(&self.exists, DynamicInput::None { .. });
        self.forced_level_configured =
            !matches!(&self.forced_level_input, DynamicInput::None { .. });

        // Initialize result recorders
        self.recorder_idx_usflow = recorder(data_cache, &self.name, "usflow");
        self.recorder_idx_volume = recorder(data_cache, &self.name, "volume");
        self.recorder_idx_level = recorder(data_cache, &self.name, "level");
        self.recorder_idx_target_level = recorder(data_cache, &self.name, "target_level");
        self.recorder_idx_target_volume = recorder(data_cache, &self.name, "target_volume");
        self.recorder_idx_forecast_volume = recorder(data_cache, &self.name, "forecast_volume");
        self.recorder_idx_forecast_volume_adjustment = recorder(data_cache, &self.name, "forecast_volume_adjustment")
            .map(|idx| u32::try_from(idx).expect("recorder index fits in u32"));
        self.recorder_idx_area = recorder(data_cache, &self.name, "area");
        self.recorder_idx_seep_megs = recorder(data_cache, &self.name, "seep_vol");
        self.recorder_idx_rain_megs = recorder(data_cache, &self.name, "rain_vol");
        self.recorder_idx_evap_megs = recorder(data_cache, &self.name, "evap_vol");
        self.recorder_idx_rain_mm = recorder(data_cache, &self.name, "rain");
        self.recorder_idx_evap_mm = recorder(data_cache, &self.name, "evap");
        self.recorder_idx_seep_mm = recorder(data_cache, &self.name, "seep");
        self.recorder_idx_pond_diversion = recorder(data_cache, &self.name, "pond_diversion");
        self.recorder_idx_pond_demand = recorder(data_cache, &self.name, "pond_demand");
        self.recorder_idx_dsflow = recorder(data_cache, &self.name, "dsflow");
        self.recorder_idx_forced_level = recorder(data_cache, &self.name, "forced_level");
        self.recorder_idx_order = recorder(data_cache, &self.name, "order");
        self.recorder_idx_orders_en_route = recorder(data_cache, &self.name, "orders_en_route");
        self.recorder_idx_sid_flux = recorder(data_cache, &self.name, "sid_flux");
        self.recorder_idx_adjustment_volume = recorder(data_cache, &self.name, "adjustment_volume");
        self.releases_to_no_outlet = false;
        for i in 0..MAX_DS_LINKS {
            let n = i + 1;
            // ds_1 is always there. ds_2 to ds_4 are there, with their results, only where
            // they have a link (ADR-0026 §1, §2).
            let exists = i == 0 || self.outlet_linked[i];
            if exists {
                self.recorder_idx_ds[i] = recorder(data_cache, &self.name, &format!("ds_{n}"));
                self.recorder_idx_ds_order[i] = recorder(data_cache, &self.name, &format!("ds_{n}_order"));
                self.recorder_idx_ds_order_due[i] = recorder(data_cache, &self.name, &format!("ds_{n}_order_due"));
                self.recorder_idx_ds_outlet[i] = recorder(data_cache, &self.name, &format!("ds_{n}_outlet"));
                self.recorder_idx_ds_spill[i] = recorder(data_cache, &self.name, &format!("ds_{n}_spill"));
            } else {
                self.recorder_idx_ds[i] = None;
                self.recorder_idx_ds_order[i] = None;
                self.recorder_idx_ds_order_due[i] = None;
                self.recorder_idx_ds_outlet[i] = None;
                self.recorder_idx_ds_spill[i] = None;
            }
            // The forced release is a property the modeller wrote, and is recorded as
            // given whether or not its outlet has a link
            self.recorder_idx_ds_force_release[i] = recorder(data_cache, &self.name, &format!("ds_{n}_force_release"));
            if !exists && self.has_forced_release(i as u8) {
                self.releases_to_no_outlet = true;
            }
        }

        self.recorder_idx_exists = recorder(data_cache, &self.name, "exists");
        Ok(())
    }

    fn get_name(&self) -> &str { &self.name }

    fn run_order_phase(&mut self, data_cache: &mut DataCache, _account_manager: &mut AccountManager) {

        // Record downstream orders, roll each outlet's order buffer, record
        // what is due today.
        for i in 0..MAX_DS_LINKS {
            if let Some(idx) = self.recorder_idx_ds_order[i] {
                data_cache.add_value_at_index(idx, self.ds_orders[i]);
            }
            self.ds_orders_due[i] = self.ds_order_buffers[i].push(self.ds_orders[i]);
            if let Some(idx) = self.recorder_idx_ds_order_due[i] {
                data_cache.add_value_at_index(idx, self.ds_orders_due[i]);
            }
        }

        // Calculate orders. Note `exists` plays no part here: see `check_if_exists`.
        match self.ordering {
            StorageOrdering::Through => {
                // 'Order through' means (1) the ordering system does not consider this storage
                // to be a supply, (2) total orders are propagated upstream without adjustment.
                self.us_orders = self.ds_orders.iter().sum();
                // Nothing is en route to a storage that orders through: it is not the supply
                self.record_orders(data_cache, 0.0);
            }
            StorageOrdering::TargetLevel => {
                let target_level = self.target_level.get_value(data_cache);
                let target_volume = self.dimensions.interpolate_or_extrapolate(LEVL, VOLU, target_level);
                self.record_target(data_cache, target_level, target_volume);
                self.order_to_target(data_cache, target_volume);
            }
            StorageOrdering::TargetLevelFixed { level, volume } => {
                self.record_target(data_cache, level, volume);
                self.order_to_target(data_cache, volume);
            }
            StorageOrdering::TargetVolume => {
                let target_volume = self.target_volume.get_value(data_cache);
                if let Some(idx) = self.recorder_idx_target_volume {
                    data_cache.add_value_at_index(idx, target_volume);
                }
                // The level is derived only when it is recorded
                if let Some(idx) = self.recorder_idx_target_level {
                    let target_level = self.dimensions.interpolate_or_extrapolate(VOLU, LEVL, target_volume);
                    data_cache.add_value_at_index(idx, target_level);
                }
                self.order_to_target(data_cache, target_volume);
            }
            StorageOrdering::None => {
                // Storage does not order upstream, and writes neither order result: recording
                // zeros here, on the branch every supply storage takes every step, measured
                // +1.6% and +4.7% on speed tests 4 and 5 (see the commit that added them)
            }
        }
    }

    fn run_flow_phase(&mut self, data_cache: &mut DataCache, _account_manager: &mut AccountManager) {

        // Record results
        if let Some(idx) = self.recorder_idx_usflow {
            data_cache.add_value_at_index(idx, self.usflow);
        }

        // Get the driving data
        let rain_mm = self.rain_mm_input.get_value(data_cache);
        let evap_mm = self.evap_mm_input.get_value(data_cache);
        let seep_mm = self.seep_mm_input.get_value(data_cache);
        let pond_demand = self.pond_demand_input.get_value(data_cache);

        // forced_level_configured is fixed at initialise, so the input is only
        // evaluated on storages that actually have one — an unconfigured
        // storage pays nothing here per timestep (ADR-0004 §3.1, §3.5).
        // Unconfigured reads as NaN rather than DynamicInput::None's 0.0,
        // which would report the storage as forced to 0 m.
        self.was_forcing_level = self.is_forcing_level;
        let forced_level = if self.forced_level_configured {
            self.forced_level_input.get_value(data_cache)
        } else {
            f64::NAN
        };
        if let Some(idx) = self.recorder_idx_forced_level {
            data_cache.add_value_at_index(idx, forced_level);
        }
        self.is_forcing_level = forced_level.is_finite();

        let mut area_km2 = 0.0; // will be computed by solver if storage exists

        self.check_if_exists(data_cache);
        if !self.exists_bool {
            // Storage does not exist this timestep - skip calculations and empty storage,
            // draining everything through ds_1. Reset all other derived state so it doesn't
            // carry over stale values from the last timestep the storage existed.
            self.ds_flows = [0.0; MAX_DS_LINKS];
            self.ds_flows[0] = self.volume + self.usflow;
            self.volume = 0.0;
            self.level = self.dimensions.get_value(0, LEVL);
            // The storage is empty, so the solver's next warm start belongs at the
            // bottom of the table; a stale hint only costs it search iterations.
            self.previous_istop = 0;
            self.spill = 0.0;
            self.pond_diversion = 0.0;
            self.rain_vol = 0.0;
            self.evap_vol = 0.0;
            self.seep_vol = 0.0;
            // Only solve_backward_euler writes ds_release_due, and it does not run this
            // step; without this the ds_N_force_release recorders would keep reporting
            // the last step on which the storage existed.
            self.ds_release_due = [0.0; MAX_DS_LINKS];
            self.sid_adjustment_volume = 0.0;
            self.is_forcing_level = false;
            self.dsflow = self.ds_flows.iter().sum();
        } else {
            // Add upstream inflows
            self.volume += self.usflow;

            // Handle pond diversion first (highest priority): it takes the stored water
            self.pond_diversion = pond_demand.min(self.volume);
            self.volume -= self.pond_diversion;
            
            // Net rainfall rate
            let net_rain_mm = rain_mm - evap_mm - seep_mm;

            if self.is_forcing_level {
                // Clamp to minimum volume - unphysical.
                let floor_vol = self.dimensions.get_value(0, VOLU);
                let requested_vol =
                    self.dimensions.interpolate_or_extrapolate(LEVL, VOLU, forced_level);
                let (applied_vol, applied_level) = if requested_vol < floor_vol {
                    (floor_vol, self.dimensions.get_value(0, LEVL))
                } else {
                    (requested_vol, forced_level)
                };
                // Bracket on volume instead of level: every flux below is read from
                // this row against the volume columns
                let row = self
                    .dimensions
                    .find_row_for_interpolation_or_extrapolation(VOLU, applied_vol);

                let (solver_adjustment_volume, ds_flows, spill, solver_area_km2) =
                    self.solve_forced_level(applied_vol, row, net_rain_mm, data_cache); 
                area_km2 = solver_area_km2;

                // Update warm-start cache for next timestep (expects upper bracket)
                self.previous_istop = row + 1;
                
                // Update state from solution (area already computed by solver)
                self.volume = applied_vol;
                self.level = applied_level;
                self.spill = spill;
                self.ds_flows = ds_flows;
                self.dsflow = self.ds_flows.iter().sum();
                self.sid_adjustment_volume = solver_adjustment_volume;

                // Climate volumes at the forced volume. They are not limited to the water
                // available: the adjustment volume answers for it (see solve_forced_level).
                self.rain_vol = rain_mm * area_km2;
                self.evap_vol = evap_mm * area_km2;
                self.seep_vol = seep_mm * area_km2;
            } else {
                // Pond demand the stored water did not meet may also take this timestep's
                // net rain on the empty storage. Only a solved timestep reaches this: a forced
                // one is in the arm above (ADR-0038 §6).
                if self.pond_diversion < pond_demand {
                    self.divert_net_rain_on_empty_storage(pond_demand, net_rain_mm);
                }

                // Solve backward Euler
                let (v_final, ds_flows, spill, row, solver_area_km2) = 
                    self.solve_backward_euler(self.volume, net_rain_mm, data_cache);
                area_km2 = solver_area_km2;

                // Climate volumes on the solved area, which is the empty storage area when the
                // storage ends empty
                self.rain_vol = rain_mm * area_km2;
                self.evap_vol = evap_mm * area_km2;
                self.seep_vol = seep_mm * area_km2;

                // A storage that ends empty may not have had the water its losses ask for.
                // The losses then take only the water available, shared by rate. Here
                // self.volume is still the volume the solve began with. Where the
                // empty storage area is zero there are no losses to limit, and the step skips this.
                if v_final == 0.0 && area_km2 > 0.0 {
                    self.limit_losses_to(self.volume);
                }
                
                // Update warm-start cache for next timestep (expects upper bracket)
                self.previous_istop = row + 1;
                
                // Update state from solution (area already computed by solver)
                self.volume = v_final;
                self.level = self.dimensions.interpolate_row(row, VOLU, LEVL, v_final);
                self.spill = spill;
                self.ds_flows = ds_flows;
                self.dsflow = self.ds_flows.iter().sum();
                self.sid_adjustment_volume = 0.0;
            }
        }

        // A forced release through an outlet with no link has left the storage, and there is
        // no outlet for it to be at: it leaves the model here (ADR-0026 §3). Few storages
        // have one, so the test is decided at setup.
        if self.releases_to_no_outlet {
            self.drop_releases_to_no_outlet();
        }

        // Update mass balance
        self.internal_mbal += self.dsflow - self.usflow;

        // Record results
        if let Some(idx) = self.recorder_idx_volume {
            data_cache.add_value_at_index(idx, self.volume);
        }
        if let Some(idx) = self.recorder_idx_level {
            data_cache.add_value_at_index(idx, self.level);
        }
        if let Some(idx) = self.recorder_idx_area {
            data_cache.add_value_at_index(idx, area_km2);
        }
        if let Some(idx) = self.recorder_idx_seep_megs {
            data_cache.add_value_at_index(idx, self.seep_vol);
        }
        if let Some(idx) = self.recorder_idx_rain_megs {
            data_cache.add_value_at_index(idx, self.rain_vol);
        }
        if let Some(idx) = self.recorder_idx_evap_megs {
            data_cache.add_value_at_index(idx, self.evap_vol);
        }
        if let Some(idx) = self.recorder_idx_seep_mm {
            data_cache.add_value_at_index(idx, seep_mm);
        }
        if let Some(idx) = self.recorder_idx_rain_mm {
            data_cache.add_value_at_index(idx, rain_mm);
        }
        if let Some(idx) = self.recorder_idx_evap_mm {
            data_cache.add_value_at_index(idx, evap_mm);
        }
        if let Some(idx) = self.recorder_idx_pond_diversion {
            data_cache.add_value_at_index(idx, self.pond_diversion);
        }
        if let Some(idx) = self.recorder_idx_pond_demand {
            data_cache.add_value_at_index(idx, pond_demand);
        }
        if let Some(idx) = self.recorder_idx_dsflow {
            data_cache.add_value_at_index(idx, self.dsflow);
        }
        if let Some(idx) = self.recorder_idx_sid_flux {
            data_cache.add_value_at_index(idx, 
                // if interior of forced_level provided data
                if self.was_forcing_level && self.is_forcing_level
                     { self.sid_adjustment_volume } 
                else { f64::NAN });
        }
        if let Some(idx) = self.recorder_idx_adjustment_volume {
            data_cache.add_value_at_index(idx, self.sid_adjustment_volume);
        }
        // Per-outlet records. Outlet 0 (ds_1) carries the spill: its outlet
        // component is flow minus spill; the other outlets never spill.
        for i in 0..MAX_DS_LINKS {
            if let Some(idx) = self.recorder_idx_ds[i] {
                data_cache.add_value_at_index(idx, self.ds_flows[i]);
            }
            if let Some(idx) = self.recorder_idx_ds_outlet[i] {
                let outlet_flow = if i == 0 {
                    (self.ds_flows[0] - self.spill).max(0.0)
                } else {
                    self.ds_flows[i]
                };
                data_cache.add_value_at_index(idx, outlet_flow);
            }
            if let Some(idx) = self.recorder_idx_ds_spill[i] {
                data_cache.add_value_at_index(idx, if i == 0 { self.spill } else { 0.0 });
            }
            if let Some(idx) = self.recorder_idx_ds_force_release[i] {
                data_cache.add_value_at_index(idx, self.force_release_output(i));
            }
        }

        // Reset upstream inflow for next timestep
        self.usflow = 0.0;
    }

    fn add_usflow(&mut self, flow: f64, _inlet: u8) {
        self.usflow += flow;
    }

    /// Storage node processing follows BackwardEuler with a variation that
    /// diversion takes precedence over other fluxes. This means we can rely on:
    ///      * being able to extract the full start-of-day storage volume (at least)
    ///      * plus inflow if we know it
    ///      * plus rainfall in excess of seep and evap on the empty storage area (none
    ///        where that area is 0)
    ///      * that a large demand will leave volume = 0 at the end of the day
    fn remove_dsflow(&mut self, outlet: u8) -> f64 {
        let idx = outlet as usize;
        if idx < MAX_DS_LINKS {
            let outflow = self.ds_flows[idx];
            self.ds_flows[idx] = 0.0;
            outflow
        } else {
            0.0
        }
    }

    #[inline(always)]
    fn remove_dsflow_primary(&mut self) -> f64 {
        std::mem::take(&mut self.ds_flows[0])
    }

    fn get_internal_mbal(&self) -> f64 {
        self.internal_mbal
    }

    fn dsorders_mut(&mut self) -> &mut [f64] {
        &mut self.ds_orders
    }
}
