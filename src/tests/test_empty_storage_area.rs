// Storage: the empty storage area, which is the area in the first row of the
// dimensions table, and what a storage does when that area is above zero.
//
// Until this work the first row had to be (level, 0, 0, 0), so an empty
// storage had no surface and could never fill by rain alone. These tests pin
// the behaviour agreed for an empty storage area above zero. Units: mm x km2 = ML.
//
//   R1  Load: the empty storage area may be above zero; it must be finite and
//       not negative.
//   R2  Solved timestep: rain is credited in full on area(v_end), with
//       area(0) the empty storage area. Evaporation and seepage are evap x area and seep x area,
//       except when the storage ends the step empty without the water to cover
//       them: then together they equal the water actually lost, shared in
//       proportion to their rates. The node balance closes on every step.
//   R3  Both solver paths give the same answers for the same physics.
//   R4  Pond demand may also take same-step net rain on the empty storage.
//   R5  Forced level is unchanged: fluxes at the forced volume, not limited.
//   R6  `exists` = 0 is unchanged; a storage that comes back empty fills by rain.
//   R7  Nothing changes for a table whose empty storage area is 0.
//   R8  A negative rate runs the other way (ADR-0038 §8).
//
// Every expected number is derived in the comment beside it. None is copied
// from the engine. The fuzz and continuity tests are in
// test_empty_storage_area_fuzz.rs, which reuses the rig and the oracle below.
//
// Private node state (area, rain_vol, evap_vol, seep_vol, pond_diversion,
// adjustment_volume, level) is read through the node's own recorders, by
// registering the result series in the DataCache before initialise. No test
// accessor on StorageNode is needed.
use crate::data_management::data_cache::DataCache;
use crate::hydrology::accounts::account_manager::AccountManager;
use crate::io::ini_model_io::IniModelIO;
use crate::model_inputs::dynamic_input::DynamicInput;
use crate::nodes::storage_node::{OutletDefinition, StorageNode};
use crate::nodes::Node;
use crate::numerical::table::Table;

// ---------------------------------------------------------------------------
// Tables. Rows are Level [m], Volume [ML], Area [km2], Spill [ML].
// ---------------------------------------------------------------------------

pub(crate) type Rows = &'static [[f64; 4]];

/// The docs example table with an empty storage area of 1 km2.
/// On the first segment area(v) = 1 + v/1000.
pub(crate) const T: Rows = &[
    [80.0, 0.0, 1.0, 0.0],
    [90.0, 1000.0, 2.0, 0.0],
    [90.1, 1010.0, 2.0, 1e8],
    [90.2, 1020.0, 2.0, 1e8],
];

/// The docs example table as published: empty storage area 0. area(v) = v/500.
pub(crate) const DOCS: Rows = &[
    [80.0, 0.0, 0.0, 0.0],
    [90.0, 1000.0, 2.0, 0.0],
    [90.1, 1010.0, 2.0, 1e8],
    [90.2, 1020.0, 2.0, 1e8],
];

/// A flat-floored tank: area is 1 km2 at every volume.
pub(crate) const TANK: Rows = &[
    [0.0, 0.0, 1.0, 0.0],
    [3.0, 3000.0, 1.0, 0.0],
    [3.1, 3100.0, 1.0, 1e8],
];

/// Talgai Weir (test_storage_floor_blowup.rs) with an empty storage area of 0.01.
pub(crate) const TALGAI_WITH_AREA: Rows = &[
    [0.0, 0.0, 0.01, 0.0],
    [406.5, 0.001, 0.01, 0.0],
    [407.0, 1.0, 0.01, 0.0],
    [408.0, 25.0, 0.05, 0.0],
    [409.1, 92.0, 0.09, 0.0],
    [410.0, 215.0, 0.15, 0.0],
    [411.0, 395.0, 0.21, 0.0],
    [412.0, 640.0, 0.28, 0.0],
    [413.0, 985.0, 0.42, 1.0e9],
];

pub(crate) const TOL: f64 = 1e-9;
pub(crate) const NAME: &str = "dam";

pub(crate) fn table(rows: Rows) -> Table {
    let csv: String = rows.iter().flatten().map(|x| format!("{x:e},")).collect();
    Table::from_csv_string(&csv, 4, false).unwrap()
}

pub(crate) fn konst(v: f64) -> DynamicInput {
    DynamicInput::Constant { value: v, original: v.to_string() }
}

/// Linear interpolation in the table by volume, written here so that expected
/// areas and levels do not come from the engine's own table code.
pub(crate) fn lookup(rows: Rows, col: usize, v: f64) -> f64 {
    let mut i = 0;
    while i + 2 < rows.len() && v > rows[i + 1][1] {
        i += 1;
    }
    let (lo, hi) = (rows[i], rows[i + 1]);
    lo[col] + (hi[col] - lo[col]) * (v - lo[1]) / (hi[1] - lo[1])
}

// ---------------------------------------------------------------------------
// Solver paths (R3).
// ---------------------------------------------------------------------------

/// Which of the two solvers the node takes. The physics is the same in all
/// three: only the code path differs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Path {
    /// No outlet curve anywhere: `solve_no_rating`.
    Plain,
    /// A MOL on ds_2, which is given no order, so it constrains nothing but
    /// sends the node down `solve_rating`. Tests on this path leave ds_2's
    /// due at zero.
    UnusedMol,
    /// A rating table on ds_4 whose capacity is 1e12 ML at every level. It
    /// never binds, so ds_4 may carry a due, and the node takes `solve_rating`.
    SlackRating,
}

/// The two paths every single-outlet case runs on.
pub(crate) const BOTH: [Path; 2] = [Path::Plain, Path::UnusedMol];

pub(crate) fn node(rows: Rows, path: Path) -> StorageNode {
    let mut n = StorageNode::new();
    // The node is stepped on its own, with no model to tell it its links
    // (ADR-0026 §2).
    n.outlet_linked = [true; 4];
    n.name = NAME.to_string();
    n.dimensions = table(rows);
    match path {
        Path::Plain => {}
        Path::UnusedMol => {
            n.outlet_definition[1] = OutletDefinition::OutletWithMOL(rows[rows.len() / 2][0]);
        }
        Path::SlackRating => {
            n.outlet_definition[3] = OutletDefinition::OutletWithRatingTable(vec![
                (rows[0][0], 1e12),
                (rows[rows.len() - 1][0], 1e12),
            ]);
        }
    }
    n
}

// ---------------------------------------------------------------------------
// The rig: one node stepped by hand, results read through its recorders.
// ---------------------------------------------------------------------------

/// What drives one timestep.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Drive {
    pub usflow: f64,
    pub rain: f64,
    pub evap: f64,
    pub seep: f64,
    pub pond: f64,
    pub dues: [f64; 4],
}

/// Shorthand for a due on ds_1 alone.
pub(crate) fn ds1(order: f64) -> [f64; 4] {
    [order, 0.0, 0.0, 0.0]
}

/// What one timestep reported.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Out {
    pub v_start: f64,
    pub v: f64,
    pub level: f64,
    pub area: f64,
    pub rain_vol: f64,
    pub evap_vol: f64,
    pub seep_vol: f64,
    pub pond: f64,
    pub adj: f64,
    pub ds: [f64; 4],
    pub usflow: f64,
}

impl Out {
    /// The node closure of R2, with the forced-level adjustment (zero on a
    /// solved step) counted as water created:
    /// v_end - v_start - (usflow + rain_vol - evap_vol - seep_vol - pond - sum(ds) + adj).
    pub fn residual(&self) -> f64 {
        (self.v - self.v_start)
            - (self.usflow + self.rain_vol - self.evap_vol - self.seep_vol - self.pond
                - self.ds.iter().sum::<f64>()
                + self.adj)
    }
}

const RECORDED: [&str; 7] =
    ["level", "area", "rain_vol", "evap_vol", "seep_vol", "pond_diversion", "adjustment_volume"];

pub(crate) struct Rig {
    pub node: StorageNode,
    pub rows: Rows,
    dc: DataCache,
    acc: AccountManager,
    idx: [usize; 7],
    /// False while the test holds `exists` at 0: the table-area check in
    /// `step` does not apply to a storage that is not there.
    pub exists: bool,
}

impl Rig {
    /// Initialises `node`, returning the initialise error if there is one.
    pub fn try_from_node(mut node: StorageNode, rows: Rows) -> Result<Rig, String> {
        let mut dc = DataCache::new();
        dc.step_size = 86400;
        let mut acc = AccountManager::new();
        // A node records a result only if its series is in the cache.
        let idx = RECORDED.map(|r| dc.get_or_add_new_series(&format!("node.{}.{}", node.name, r), false));
        node.initialise(&mut dc, &mut acc)?;
        Ok(Rig { node, rows, dc, acc, idx, exists: true })
    }

    pub fn new(rows: Rows, path: Path) -> Rig {
        Self::with(rows, path, |_| {})
    }

    /// As `new`, with the node configured further before initialise.
    pub fn with(rows: Rows, path: Path, configure: impl FnOnce(&mut StorageNode)) -> Rig {
        let mut n = node(rows, path);
        configure(&mut n);
        Self::try_from_node(n, rows).expect("the node should initialise")
    }

    /// A rig holding `v0` ML.
    pub fn holding(rows: Rows, path: Path, v0: f64) -> Rig {
        let mut rig = Self::new(rows, path);
        rig.node.volume = v0;
        rig
    }

    /// Runs one flow phase and checks what must hold on every step of every
    /// test in these files:
    /// - everything reported is finite; volume, flows and the climate volumes
    ///   are not negative;
    /// - rain is credited in full: rain_vol = rain x area;
    /// - evap_vol <= evap x area and seep_vol <= seep x area, and where either
    ///   falls short the storage ended empty and the two are in proportion to
    ///   their rates;
    /// - the reported area and level are the table's at the end volume;
    /// - the node balance closes to 1e-9.
    pub fn step(&mut self, d: Drive) -> Out {
        let n = &mut self.node;
        n.rain_mm_input = konst(d.rain);
        n.evap_mm_input = konst(d.evap);
        n.seep_mm_input = konst(d.seep);
        n.pond_demand_input = konst(d.pond);
        n.ds_orders_due = d.dues;
        let v_start = n.volume;
        n.add_usflow(d.usflow, 0);
        n.run_flow_phase(&mut self.dc, &mut self.acc);
        let mut ds = [0.0; 4];
        for (i, f) in ds.iter_mut().enumerate() {
            *f = n.remove_dsflow(i as u8);
        }
        let r = self.idx.map(|i| self.dc.get_current_value(i));
        let o = Out {
            v_start,
            v: n.volume,
            level: r[0],
            area: r[1],
            rain_vol: r[2],
            evap_vol: r[3],
            seep_vol: r[4],
            pond: r[5],
            adj: r[6],
            ds,
            usflow: d.usflow,
        };

        let ctx = format!("\n  drive {d:?}\n  out   {o:?}");
        for x in [o.v, o.level, o.area, o.rain_vol, o.evap_vol, o.seep_vol, o.pond, o.adj]
            .iter()
            .chain(o.ds.iter())
        {
            assert!(x.is_finite(), "every result must be finite{ctx}");
        }
        assert!(o.v >= 0.0, "volume must not be negative{ctx}");
        assert!(o.ds.iter().all(|f| *f >= 0.0), "flows must not be negative{ctx}");
        assert!(o.pond >= 0.0 && o.pond <= d.pond + 1e-12, "0 <= pond_diversion <= demand{ctx}");
        assert!(o.evap_vol >= 0.0 && o.seep_vol >= 0.0, "losses must not be negative{ctx}");
        assert!((o.rain_vol - d.rain * o.area).abs() <= 1e-12, "rain_vol = rain x area{ctx}");
        assert!(o.evap_vol <= d.evap * o.area + 1e-12, "evap_vol <= evap x area{ctx}");
        assert!(o.seep_vol <= d.seep * o.area + 1e-12, "seep_vol <= seep x area{ctx}");
        let short = d.evap * o.area - o.evap_vol > TOL || d.seep * o.area - o.seep_vol > TOL;
        if short {
            assert!(o.v == 0.0, "losses fall short only where the storage ends empty{ctx}");
            assert!((o.evap_vol * d.seep - o.seep_vol * d.evap).abs() <= TOL,
                    "limited losses share in proportion to their rates{ctx}");
        }
        if self.exists {
            assert!((o.area - lookup(self.rows, 2, o.v)).abs() <= TOL,
                    "area is the table area at the end volume{ctx}");
            // 1e-6 and not 1e-9: Talgai's first segment climbs 406.5 m in
            // 0.001 ML, so rounding in the volume is magnified 4e5 times.
            assert!((o.level - lookup(self.rows, 0, o.v)).abs() <= 1e-6,
                    "level is the table level at the end volume{ctx}");
        }
        assert!(o.residual().abs() <= TOL, "the node balance must close, residual {:e}{ctx}", o.residual());
        o
    }
}

/// The expected result of one step. Fields left out of a literal are zero.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Expect {
    pub v: f64,
    pub area: f64,
    pub rain_vol: f64,
    pub evap_vol: f64,
    pub seep_vol: f64,
    pub pond: f64,
    pub ds: [f64; 4],
}

pub(crate) fn assert_out(o: &Out, e: &Expect, ctx: &str) {
    let pairs = [
        ("volume", o.v, e.v),
        ("area", o.area, e.area),
        ("rain_vol", o.rain_vol, e.rain_vol),
        ("evap_vol", o.evap_vol, e.evap_vol),
        ("seep_vol", o.seep_vol, e.seep_vol),
        ("pond_diversion", o.pond, e.pond),
        ("ds_1", o.ds[0], e.ds[0]),
        ("ds_2", o.ds[1], e.ds[1]),
        ("ds_3", o.ds[2], e.ds[2]),
        ("ds_4", o.ds[3], e.ds[3]),
    ];
    for (what, got, want) in pairs {
        assert!((got - want).abs() <= TOL, "{ctx}: {what} expected {want}, got {got}\n  out {o:?}");
    }
}

/// One step from `v0` on table T on both solver paths, against one expectation.
fn check_t(v0: f64, d: Drive, e: Expect) {
    for path in BOTH {
        let o = Rig::holding(T, path, v0).step(d);
        assert_out(&o, &e, &format!("{path:?}"));
    }
}

// ---------------------------------------------------------------------------
// The oracle: the settled behaviour written out as arithmetic, for storages
// with no outlet curve working below their spillway. It shares no code with
// the engine. The fuzz and the scenario tests compare against it; the
// hand-derived cases above it are what check the oracle itself.
// ---------------------------------------------------------------------------

pub(crate) fn oracle(rows: Rows, v_start: f64, d: &Drive) -> Expect {
    let empty_area = rows[0][2];
    let net = d.rain - d.evap - d.seep;
    let demand: f64 = d.dues.iter().sum();

    // Inflow, then the pond: stored water first, then net rain on the empty storage (R4).
    let w0 = v_start + d.usflow;
    let from_store = d.pond.min(w0);
    let from_rain = (d.pond - from_store).min((net * empty_area).max(0.0));
    let w = w0 - from_store - from_rain;
    let pond = from_store + from_rain;

    // g(v) = v - (w + net x area(v) - demand), rising in v. Its root is the end volume.
    let g = |v: f64| v - (w + net * lookup(rows, 2, v) - demand);

    if g(0.0) >= 0.0 {
        // The demands exceed the water there is: the storage ends empty.
        // Evaporation and seepage come first, limited to the water available
        // and shared by rate; the releases then take what is left, in order.
        let available = w + d.rain * empty_area;
        let loss = ((d.evap + d.seep) * empty_area).min(available.max(0.0));
        let share = |rate: f64| if loss > 0.0 { loss * rate / (d.evap + d.seep) } else { 0.0 };
        let mut left = available - loss;
        let mut ds = [0.0; 4];
        for (f, due) in ds.iter_mut().zip(d.dues) {
            *f = due.min(left.max(0.0));
            left -= *f;
        }
        return Expect {
            v: 0.0,
            area: empty_area,
            rain_vol: d.rain * empty_area,
            evap_vol: share(d.evap),
            seep_vol: share(d.seep),
            pond,
            ds,
        };
    }

    // Interior: every due is met. g is linear between rows, so the root is
    // exact on the first segment whose upper row has g >= 0.
    for i in 0..rows.len() - 1 {
        assert!(rows[i + 1][3] == 0.0, "the oracle does not cover spill: v_start {v_start}, {d:?}");
        let (lo, hi) = (rows[i][1], rows[i + 1][1]);
        let (g_lo, g_hi) = (g(lo), g(hi));
        if g_hi >= 0.0 {
            let v = lo + (hi - lo) * (-g_lo) / (g_hi - g_lo);
            let area = lookup(rows, 2, v);
            return Expect {
                v,
                area,
                rain_vol: d.rain * area,
                evap_vol: d.evap * area,
                seep_vol: d.seep * area,
                pond,
                ds: d.dues,
            };
        }
    }
    unreachable!()
}

// ===========================================================================
// R1. Load
// ===========================================================================

fn init_error(first_row: [f64; 4]) -> Result<(), String> {
    let mut n = node(T, Path::Plain);
    for (col, x) in first_row.iter().enumerate() {
        n.dimensions.set_value(0, col, *x);
    }
    Rig::try_from_node(n, T).map(|_| ())
}

fn assert_area_error(result: Result<(), String>) {
    let message = result.expect_err("initialise should reject this empty storage area");
    assert!(message.contains(NAME), "the error should name the node: {message}");
    assert!(message.to_lowercase().contains("area"), "the error should concern area: {message}");
}

#[test]
fn r1_an_empty_storage_area_above_zero_loads() {
    assert_eq!(init_error([80.0, 0.0, 1.0, 0.0]), Ok(()));
    assert_eq!(init_error([80.0, 0.0, 1e-6, 0.0]), Ok(()));
}

#[test]
fn r1_an_empty_storage_area_of_zero_still_loads() {
    assert_eq!(init_error([80.0, 0.0, 0.0, 0.0]), Ok(()));
}

#[test]
fn r1_a_negative_empty_storage_area_is_rejected() {
    assert_area_error(init_error([80.0, 0.0, -0.5, 0.0]));
    assert_area_error(init_error([80.0, 0.0, -1e-12, 0.0]));
}

#[test]
fn r1_a_nan_empty_storage_area_is_rejected() {
    assert_area_error(init_error([80.0, 0.0, f64::NAN, 0.0]));
}

#[test]
fn r1_an_infinite_empty_storage_area_is_rejected() {
    assert_area_error(init_error([80.0, 0.0, f64::INFINITY, 0.0]));
    assert_area_error(init_error([80.0, 0.0, f64::NEG_INFINITY, 0.0]));
}

#[test]
fn r1_an_empty_storage_area_does_not_excuse_a_first_row_volume_above_zero() {
    let message = init_error([80.0, 5.0, 1.0, 0.0]).expect_err("volume must begin at 0");
    assert!(message.contains(NAME) && message.contains("volume"), "{message}");
}

#[test]
fn r1_an_empty_storage_area_does_not_excuse_a_first_row_spill_above_zero() {
    let message = init_error([80.0, 0.0, 1.0, 3.0]).expect_err("spill must begin at 0");
    assert!(message.contains(NAME) && message.contains("spill"), "{message}");
}

fn model_ini_with_area(empty_storage_area: &str) -> String {
    format!(
        r#"
[kalix]
start = 2020-01-01
end = 2020-01-03

[node.dam]
type = storage
loc = 0, 0
rain = 10
dimensions = Level [m], Volume [ML], Area [km2], Spill [ML],
             80.0,      0,           {empty_storage_area}, 0,
             90.0,      1000,        2,          0,
             90.1,      1010,        2,          1e8,
             90.2,      1020,        2,          1e8
ds_1 = below

[node.below]
type = gauge
loc = 0, 10

[outputs]
node.dam.volume
node.dam.area
node.dam.rain_vol
node.dam.ds_1
"#
    )
}

/// The whole route a modeller takes: model file, configure, run.
/// Each day v = (v_prev + 10) / 0.99, from v = v_prev + 10 x (1 + v/1000).
#[test]
fn r1_a_model_file_with_an_empty_storage_area_runs_and_fills_by_rain() {
    let mut model = IniModelIO::read_model_string(&model_ini_with_area("1")).expect("model should load");
    model.configure().expect("model should configure");
    model.run().expect("model should run");
    let series = |model: &mut crate::model::Model, name: &str| -> Vec<f64> {
        let idx = model.data_cache.get_series_idx(name, false).unwrap_or_else(|| panic!("missing {name}"));
        model.data_cache.series(idx).values.clone()
    };
    let volume = series(&mut model, "node.dam.volume");
    let area = series(&mut model, "node.dam.area");
    let rain_vol = series(&mut model, "node.dam.rain_vol");
    let ds_1 = series(&mut model, "node.dam.ds_1");
    assert_eq!(volume.len(), 3);
    let mut v = 0.0;
    for day in 0..3 {
        let v_prev = v;
        v = (v_prev + 10.0) / 0.99;
        assert!((volume[day] - v).abs() <= TOL, "day {day}: volume expected {v}, got {}", volume[day]);
        assert!((area[day] - (1.0 + v / 1000.0)).abs() <= TOL, "day {day}: area {}", area[day]);
        assert!((rain_vol[day] - (v - v_prev)).abs() <= TOL, "day {day}: rain_vol {}", rain_vol[day]);
        assert!(ds_1[day].abs() <= TOL, "day {day}: nothing is released, got {}", ds_1[day]);
    }
}

#[test]
fn r1_a_model_file_with_a_negative_empty_storage_area_does_not_run() {
    let result = IniModelIO::read_model_string(&model_ini_with_area("-1")).map_err(|e| e.to_string()).and_then(|mut model| {
        model.configure()?;
        model.run()
    });
    let message = result.expect_err("a negative empty storage area must stop the model");
    assert!(message.contains(NAME), "the error should name the node: {message}");
    assert!(message.to_lowercase().contains("area"), "the error should concern area: {message}");
}

// ===========================================================================
// R2. Solved timestep. Each case runs on both solver paths (R3).
// Table T: empty storage area 1 km2, area(v) = 1 + v/1000.
// ===========================================================================

/// v = 10 x (1 + v/1000), so v = 10/0.99. All of it is rain.
#[test]
fn r2_an_empty_storage_fills_by_rain_alone() {
    let v = 10.0 / 0.99;
    check_t(0.0, Drive { rain: 10.0, ..Default::default() },
            Expect { v, area: 1.0 + v / 1000.0, rain_vol: v, ..Default::default() });
}

/// The first row's level is reported while the storage is empty, and the
/// level rises with the volume: level = 80 + 10 x v/1000.
#[test]
fn r2_the_level_follows_the_table_from_the_first_row() {
    for path in BOTH {
        let mut rig = Rig::new(T, path);
        let dry = rig.step(Drive::default());
        assert!((dry.level - 80.0).abs() <= TOL, "{path:?}: empty level, got {}", dry.level);
        let wet = rig.step(Drive { rain: 10.0, ..Default::default() });
        let level = 80.0 + 10.0 * (10.0 / 0.99) / 1000.0;
        assert!((wet.level - level).abs() <= TOL, "{path:?}: expected {level}, got {}", wet.level);
    }
}

/// T with two more rows below the spillway, so that a step can leave the
/// solver's warm start high in the table without going near the spill curve.
/// The first segment is T's: area(v) = 1 + v/1000.
const T_TALL: Rows = &[
    [80.0, 0.0, 1.0, 0.0],
    [90.0, 1000.0, 2.0, 0.0],
    [95.0, 3000.0, 3.0, 0.0],
    [100.0, 6000.0, 4.0, 0.0],
    [100.1, 6010.0, 4.0, 1e8],
];

/// The solver starts its search from the row it stopped on last step. The
/// answer must not depend on that row: the same v = 10/0.99 on the first
/// step, after steps spent empty, and after a step spent at 600 ML or at
/// 5,000 ML (a warm start three rows up) with the storage then emptied.
#[test]
fn r2_filling_by_rain_does_not_depend_on_the_solver_warm_start() {
    let v = 10.0 / 0.99;
    let e = Expect { v, area: 1.0 + v / 1000.0, rain_vol: v, ..Default::default() };
    let rain = Drive { rain: 10.0, ..Default::default() };
    for path in BOTH {
        assert_out(&Rig::new(T_TALL, path).step(rain), &e, &format!("{path:?} on the first step"));

        let mut after_dry = Rig::new(T_TALL, path);
        after_dry.step(Drive::default());
        after_dry.step(Drive::default());
        assert_out(&after_dry.step(rain), &e, &format!("{path:?} after two empty steps"));

        for held in [600.0, 5000.0] {
            let mut rig = Rig::holding(T_TALL, path, held);
            let idle = rig.step(Drive::default());
            assert!((idle.v - held).abs() <= TOL, "{path:?}: an idle step holds {held}, got {}", idle.v);
            rig.node.volume = 0.0;
            assert_out(&rig.step(rain), &e, &format!("{path:?} after a step at {held} ML"));
        }
    }
}

/// With nothing driving it an empty storage stays empty, and the area
/// reported is the empty storage area.
#[test]
fn r2_an_idle_empty_storage_reports_the_empty_storage_area_and_no_fluxes() {
    check_t(0.0, Drive::default(), Expect { area: 1.0, ..Default::default() });
}

/// Rain on the empty storage area is 10 x 1 = 10 ML. The order of 25 takes all of it, so the
/// storage ends empty.
#[test]
fn r2_an_order_can_take_the_rain_that_falls_on_the_empty_storage() {
    check_t(0.0, Drive { rain: 10.0, dues: ds1(25.0), ..Default::default() },
            Expect { area: 1.0, rain_vol: 10.0, ds: ds1(10.0), ..Default::default() });
}

/// Rain 10 ML against an order of 4: 0 = v - (10 x (1 + v/1000) - 4), so
/// v = 6/0.99 and the order is met in full.
#[test]
fn r2_an_order_smaller_than_the_rain_is_met_and_the_rest_is_kept() {
    let v = 6.0 / 0.99;
    let area = 1.0 + v / 1000.0;
    check_t(0.0, Drive { rain: 10.0, dues: ds1(4.0), ..Default::default() },
            Expect { v, area, rain_vol: 10.0 * area, ds: ds1(4.0), ..Default::default() });
}

/// Rain brings 3 x 1 = 3 ML. Evaporation asks 8 x 1 = 8 and gets the 3.
#[test]
fn r2_evaporation_from_an_empty_storage_is_limited_to_the_rain() {
    check_t(0.0, Drive { rain: 3.0, evap: 8.0, ..Default::default() },
            Expect { area: 1.0, rain_vol: 3.0, evap_vol: 3.0, ..Default::default() });
}

/// Held 2 + rain 3 = 5 ML available. Evaporation asks 8 and gets the 5.
#[test]
fn r2_evaporation_that_empties_the_storage_is_limited_to_the_water_there() {
    check_t(2.0, Drive { rain: 3.0, evap: 8.0, ..Default::default() },
            Expect { area: 1.0, rain_vol: 3.0, evap_vol: 5.0, ..Default::default() });
}

/// 2 ML available against evap 3 + seep 2 = 5. They share the 2 by rate:
/// evap 2 x 3/5 = 1.2, seep 2 x 2/5 = 0.8.
#[test]
fn r2_limited_evaporation_and_seepage_share_in_proportion_to_their_rates() {
    check_t(2.0, Drive { evap: 3.0, seep: 2.0, ..Default::default() },
            Expect { area: 1.0, evap_vol: 1.2, seep_vol: 0.8, ..Default::default() });
}

/// Seepage alone is limited the same way: 2 ML available against 5.
#[test]
fn r2_seepage_alone_is_limited_to_the_water_there() {
    check_t(2.0, Drive { seep: 5.0, ..Default::default() },
            Expect { area: 1.0, seep_vol: 2.0, ..Default::default() });
}

/// Held 5 + rain 3 = 8 ML, and evaporation asks 8 x 1 = 8: just enough. The
/// storage ends empty with evaporation in full.
#[test]
fn r2_evaporation_is_in_full_when_the_water_just_covers_it() {
    check_t(5.0, Drive { rain: 3.0, evap: 8.0, ..Default::default() },
            Expect { area: 1.0, rain_vol: 3.0, evap_vol: 8.0, ..Default::default() });
}

/// One ML more and the storage keeps water: v = 6 - 5 x (1 + v/1000), so
/// v = 1/1.005, with rain and evaporation both on area(v).
#[test]
fn r2_evaporation_is_on_the_solved_area_when_the_storage_keeps_water() {
    let v = 1.0 / 1.005;
    let area = 1.0 + v / 1000.0;
    check_t(6.0, Drive { rain: 3.0, evap: 8.0, ..Default::default() },
            Expect { v, area, rain_vol: 3.0 * area, evap_vol: 8.0 * area, ..Default::default() });
}

/// Held 20. Evaporation takes its 5 x 1 = 5 first, and the order of 100 gets
/// the remaining 15.
#[test]
fn r2_evaporation_comes_before_a_release_that_empties_the_storage() {
    check_t(20.0, Drive { evap: 5.0, dues: ds1(100.0), ..Default::default() },
            Expect { area: 1.0, evap_vol: 5.0, ds: ds1(15.0), ..Default::default() });
}

/// Held 20, evap 3 + seep 2 = 5 on the empty storage area, in full. The order gets 15.
#[test]
fn r2_evaporation_and_seepage_both_come_before_a_release() {
    check_t(20.0, Drive { evap: 3.0, seep: 2.0, dues: ds1(100.0), ..Default::default() },
            Expect { area: 1.0, evap_vol: 3.0, seep_vol: 2.0, ds: ds1(15.0), ..Default::default() });
}

/// Held 3 against evaporation of 5 and an order of 100: evaporation takes all
/// 3 and the order gets nothing.
#[test]
fn r2_a_release_gets_nothing_when_losses_take_all_the_water() {
    check_t(3.0, Drive { evap: 5.0, dues: ds1(100.0), ..Default::default() },
            Expect { area: 1.0, evap_vol: 3.0, ..Default::default() });
}

/// Inflow of 2 into an empty storage with evaporation asking 10: it gets the 2.
#[test]
fn r2_evaporation_from_an_empty_storage_is_limited_to_the_inflow() {
    check_t(0.0, Drive { usflow: 2.0, evap: 10.0, ..Default::default() },
            Expect { area: 1.0, evap_vol: 2.0, ..Default::default() });
}

/// Bone dry, no rain: there is nothing to lose, and nothing is divided by the
/// zero water available.
#[test]
fn r2_a_bone_dry_storage_loses_nothing() {
    check_t(0.0, Drive { evap: 8.0, seep: 2.0, ..Default::default() },
            Expect { area: 1.0, ..Default::default() });
}

/// Held 9 + rain 4 = 13 on the empty storage area. Losses 2 + 1 = 3 in full leave 10. The
/// releases take it in outlet order: ds_1 6 of 6, ds_2 4 of 7, ds_3 nothing.
/// ds_2 carries a due, so this runs on the plain path and on the slack rating.
#[test]
fn r2_releases_share_what_the_losses_leave_in_outlet_order() {
    let d = Drive { rain: 4.0, evap: 2.0, seep: 1.0, dues: [6.0, 7.0, 5.0, 0.0], ..Default::default() };
    let e = Expect { area: 1.0, rain_vol: 4.0, evap_vol: 2.0, seep_vol: 1.0,
                     ds: [6.0, 4.0, 0.0, 0.0], ..Default::default() };
    for path in [Path::Plain, Path::SlackRating] {
        assert_out(&Rig::holding(T, path, 9.0).step(d), &e, &format!("{path:?}"));
    }
}

/// On the flat-floored tank area is 1 km2 at every volume, so 10 mm is 10 ML
/// whatever the volume, and three days of it hold 30.
#[test]
fn r2_a_flat_floored_tank_fills_by_rain() {
    for path in BOTH {
        let mut rig = Rig::new(TANK, path);
        for day in 1..=3 {
            let o = rig.step(Drive { rain: 10.0, ..Default::default() });
            let e = Expect { v: 10.0 * day as f64, area: 1.0, rain_vol: 10.0, ..Default::default() };
            assert_out(&o, &e, &format!("{path:?} day {day}"));
        }
    }
}

/// Talgai with an empty storage area of 0.01 km2. Area is 0.01 from 0 to 1 ML, so 10 mm is
/// 0.1 ML, and 8 mm of evaporation from 0.05 ML held takes only that 0.05.
#[test]
fn r2_a_small_weir_with_an_empty_storage_area_fills_by_rain_and_dries_by_evaporation() {
    for path in BOTH {
        let wet = Rig::new(TALGAI_WITH_AREA, path).step(Drive { rain: 10.0, ..Default::default() });
        assert_out(&wet, &Expect { v: 0.1, area: 0.01, rain_vol: 0.1, ..Default::default() },
                   &format!("{path:?} wet"));
        let dry = Rig::holding(TALGAI_WITH_AREA, path, 0.05).step(Drive { evap: 8.0, ..Default::default() });
        assert_out(&dry, &Expect { area: 0.01, evap_vol: 0.05, ..Default::default() },
                   &format!("{path:?} dry"));
    }
}

/// Dry-down then re-wet on T, evaporation 5 mm every day, from 12 ML.
///   day 1: v = 12 - 5 x (1 + v/1000), so v1 = 7/1.005
///   day 2: v2 = (v1 - 5)/1.005, about 1.955
///   day 3: v2 < 5, so the storage empties and evap_vol = v2
///   day 4: bone dry, evap_vol = 0
///   day 5: rain 10, net 5: v = 5 x (1 + v/1000), so v5 = 5/0.995
/// Over days 1 to 4 the evaporation reported is the 12 ML lost.
#[test]
fn r2_a_drying_storage_evaporates_what_it_held_then_nothing_then_refills() {
    for path in BOTH {
        let mut rig = Rig::holding(T, path, 12.0);
        let dry = Drive { evap: 5.0, ..Default::default() };
        let v1 = 7.0 / 1.005;
        let v2 = (v1 - 5.0) / 1.005;
        let a = |v: f64| 1.0 + v / 1000.0;
        let o1 = rig.step(dry);
        assert_out(&o1, &Expect { v: v1, area: a(v1), evap_vol: 5.0 * a(v1), ..Default::default() },
                   &format!("{path:?} day 1"));
        let o2 = rig.step(dry);
        assert_out(&o2, &Expect { v: v2, area: a(v2), evap_vol: 5.0 * a(v2), ..Default::default() },
                   &format!("{path:?} day 2"));
        let o3 = rig.step(dry);
        assert_out(&o3, &Expect { area: 1.0, evap_vol: v2, ..Default::default() }, &format!("{path:?} day 3"));
        let o4 = rig.step(dry);
        assert_out(&o4, &Expect { area: 1.0, ..Default::default() }, &format!("{path:?} day 4"));
        let lost = o1.evap_vol + o2.evap_vol + o3.evap_vol + o4.evap_vol;
        assert!((lost - 12.0).abs() <= TOL, "{path:?}: evaporation over the dry-down is the 12 ML held, got {lost}");

        let v5 = 5.0 / 0.995;
        let o5 = rig.step(Drive { rain: 10.0, evap: 5.0, ..Default::default() });
        assert_out(&o5, &Expect { v: v5, area: a(v5), rain_vol: 10.0 * a(v5), evap_vol: 5.0 * a(v5),
                                  ..Default::default() },
                   &format!("{path:?} day 5"));
    }
}

// ===========================================================================
// R3. Outlet curves that do constrain. These take `solve_rating` for real.
// ===========================================================================

/// ds_1's MOL is at 85 m (500 ML), far above the rain, so the outlet is shut
/// and the order of 25 gets nothing. Each day v = (v_prev + 10)/0.99.
#[test]
fn r3_rain_accumulates_below_a_mol_that_shuts_the_outlet() {
    let mut rig = Rig::with(T, Path::Plain, |n| n.outlet_definition[0] = OutletDefinition::OutletWithMOL(85.0));
    let mut v = 0.0;
    for day in 1..=4 {
        let o = rig.step(Drive { rain: 10.0, dues: ds1(25.0), ..Default::default() });
        let v_prev = v;
        v = (v_prev + 10.0) / 0.99;
        let e = Expect { v, area: 1.0 + v / 1000.0, rain_vol: v - v_prev, ..Default::default() };
        assert_out(&o, &e, &format!("day {day}"));
    }
}

/// The loss limit holds behind a shut outlet too: 2 ML against evap 3 + seep 2.
#[test]
fn r3_losses_are_limited_below_a_mol_that_shuts_the_outlet() {
    let mut rig = Rig::with(T, Path::Plain, |n| n.outlet_definition[0] = OutletDefinition::OutletWithMOL(85.0));
    rig.node.volume = 2.0;
    let o = rig.step(Drive { evap: 3.0, seep: 2.0, dues: ds1(100.0), ..Default::default() });
    assert_out(&o, &Expect { area: 1.0, evap_vol: 1.2, seep_vol: 0.8, ..Default::default() }, "");
}

fn molcap_at_floor(capacity: f64) -> Rig {
    Rig::with(T, Path::Plain, move |n| {
        n.outlet_definition[0] = OutletDefinition::OutletWithMOLAndCapacity(80.0, capacity)
    })
}

/// A MOL at the floor level with capacity 6: the outlet runs at 6 whenever
/// the storage holds water. v = 10 x (1 + v/1000) - 6, so v = 4/0.99.
#[test]
fn r3_a_capacity_at_the_floor_releases_rain_at_capacity_and_keeps_the_rest() {
    let v = 4.0 / 0.99;
    let area = 1.0 + v / 1000.0;
    let o = molcap_at_floor(6.0).step(Drive { rain: 10.0, dues: ds1(25.0), ..Default::default() });
    assert_out(&o, &Expect { v, area, rain_vol: 10.0 * area, ds: ds1(6.0), ..Default::default() }, "");
}

/// Capacity 50 does not bind on an order of 25, and the 10 ML of rain cannot
/// meet the order: the storage ends on its floor and releases the 10.
#[test]
fn r3_a_slack_capacity_at_the_floor_releases_all_the_rain_to_an_order() {
    let o = molcap_at_floor(50.0).step(Drive { rain: 10.0, dues: ds1(25.0), ..Default::default() });
    assert_out(&o, &Expect { area: 1.0, rain_vol: 10.0, ds: ds1(10.0), ..Default::default() }, "");
}

/// Held 20, evaporation 5 first, then the order through a slack capacity: 15.
#[test]
fn r3_evaporation_comes_before_a_release_through_a_capacity_at_the_floor() {
    let mut rig = molcap_at_floor(50.0);
    rig.node.volume = 20.0;
    let o = rig.step(Drive { evap: 5.0, dues: ds1(100.0), ..Default::default() });
    assert_out(&o, &Expect { area: 1.0, evap_vol: 5.0, ds: ds1(15.0), ..Default::default() }, "");
}

/// Held 20 with capacity 6 binding: v = 20 - 5 x (1 + v/1000) - 6, so
/// v = 9/1.005. The storage keeps water, so evaporation is on area(v).
#[test]
fn r3_a_binding_capacity_at_the_floor_keeps_the_storage_wet() {
    let mut rig = molcap_at_floor(6.0);
    rig.node.volume = 20.0;
    let v = 9.0 / 1.005;
    let area = 1.0 + v / 1000.0;
    let o = rig.step(Drive { evap: 5.0, dues: ds1(100.0), ..Default::default() });
    assert_out(&o, &Expect { v, area, evap_vol: 5.0 * area, ds: ds1(6.0), ..Default::default() }, "");
}

/// The loss limit with a capacity at the floor: 2 held + 3 rain against 8.
#[test]
fn r3_losses_are_limited_with_a_capacity_at_the_floor() {
    let mut rig = molcap_at_floor(50.0);
    rig.node.volume = 2.0;
    let o = rig.step(Drive { rain: 3.0, evap: 8.0, dues: ds1(100.0), ..Default::default() });
    assert_out(&o, &Expect { area: 1.0, rain_vol: 3.0, evap_vol: 5.0, ..Default::default() }, "");
}

/// A rating of 0 at 80 m rising to 500 ML at 90 m. Level is linear in volume
/// on this segment, so capacity(v) = 0.5 x v.
fn rating_from_zero_at_floor() -> Rig {
    Rig::with(T, Path::Plain, |n| {
        n.outlet_definition[0] = OutletDefinition::OutletWithRatingTable(vec![(80.0, 0.0), (90.0, 500.0)])
    })
}

/// v = 10 x (1 + v/1000) - 0.5 x v, so v = 10/1.49. The release is the
/// capacity there, 0.5 x v = 5/1.49, about 3.36: less than the order of 25.
#[test]
fn r3_a_rating_with_no_capacity_at_the_floor_lets_rain_accumulate() {
    let v = 10.0 / 1.49;
    let area = 1.0 + v / 1000.0;
    let o = rating_from_zero_at_floor().step(Drive { rain: 10.0, dues: ds1(25.0), ..Default::default() });
    assert_out(&o, &Expect { v, area, rain_vol: 10.0 * area, ds: ds1(0.5 * v), ..Default::default() }, "");
}

/// Held 20: v = 20 - 5 x (1 + v/1000) - 0.5 x v, so v = 15/1.505.
#[test]
fn r3_a_rating_with_no_capacity_at_the_floor_tapers_a_release_under_evaporation() {
    let mut rig = rating_from_zero_at_floor();
    rig.node.volume = 20.0;
    let v = 15.0 / 1.505;
    let area = 1.0 + v / 1000.0;
    let o = rig.step(Drive { evap: 5.0, dues: ds1(100.0), ..Default::default() });
    assert_out(&o, &Expect { v, area, evap_vol: 5.0 * area, ds: ds1(0.5 * v), ..Default::default() }, "");
}

/// The loss limit under the rating: rain 3 against evaporation 8, empty.
#[test]
fn r3_losses_are_limited_under_a_rating_with_no_capacity_at_the_floor() {
    let o = rating_from_zero_at_floor().step(Drive { rain: 3.0, evap: 8.0, dues: ds1(25.0), ..Default::default() });
    assert_out(&o, &Expect { area: 1.0, rain_vol: 3.0, evap_vol: 3.0, ..Default::default() }, "");
}

// ===========================================================================
// R4. Pond demand
// ===========================================================================

/// Net rain on the empty storage is 10 x 1 = 10 ML, and the pond takes all of it.
#[test]
fn r4_the_pond_takes_net_rain_on_the_empty_storage() {
    check_t(0.0, Drive { rain: 10.0, pond: 100.0, ..Default::default() },
            Expect { area: 1.0, rain_vol: 10.0, pond: 10.0, ..Default::default() });
}

/// The pond takes its 4 and the solve proceeds without it:
/// v = -4 + 10 x (1 + v/1000), so v = 6/0.99.
#[test]
fn r4_a_pond_demand_smaller_than_the_rain_is_met_and_the_rest_is_kept() {
    let v = 6.0 / 0.99;
    let area = 1.0 + v / 1000.0;
    check_t(0.0, Drive { rain: 10.0, pond: 4.0, ..Default::default() },
            Expect { v, area, rain_vol: 10.0 * area, pond: 4.0, ..Default::default() });
}

/// The pond's 100 takes all 10 ML of rain before ds_1's order sees any.
#[test]
fn r4_the_pond_comes_before_a_release_for_the_rain() {
    check_t(0.0, Drive { rain: 10.0, pond: 100.0, dues: ds1(25.0), ..Default::default() },
            Expect { area: 1.0, rain_vol: 10.0, pond: 10.0, ..Default::default() });
}

/// The pond takes its 4 of the 10, and the order of 25 gets the other 6.
#[test]
fn r4_a_release_gets_the_rain_the_pond_leaves() {
    check_t(0.0, Drive { rain: 10.0, pond: 4.0, dues: ds1(25.0), ..Default::default() },
            Expect { area: 1.0, rain_vol: 10.0, pond: 4.0, ds: ds1(6.0), ..Default::default() });
}

/// Net rain is (10 - 6) x 1 = 4, and that is all the pond can have.
/// Evaporation is in full.
#[test]
fn r4_evaporation_comes_before_the_pond_for_the_rain() {
    check_t(0.0, Drive { rain: 10.0, evap: 6.0, pond: 100.0, ..Default::default() },
            Expect { area: 1.0, rain_vol: 10.0, evap_vol: 6.0, pond: 4.0, ..Default::default() });
}

/// Net rain is (10 - 4 - 3) x 1 = 3 for the pond.
#[test]
fn r4_evaporation_and_seepage_both_come_before_the_pond_for_the_rain() {
    check_t(0.0, Drive { rain: 10.0, evap: 4.0, seep: 3.0, pond: 100.0, ..Default::default() },
            Expect { area: 1.0, rain_vol: 10.0, evap_vol: 4.0, seep_vol: 3.0, pond: 3.0, ..Default::default() });
}

/// Net rain is negative, so the pond gets none, and evaporation is limited
/// to the 3 ML of rain.
#[test]
fn r4_the_pond_gets_no_rain_when_losses_exceed_it() {
    check_t(0.0, Drive { rain: 3.0, evap: 8.0, pond: 100.0, ..Default::default() },
            Expect { area: 1.0, rain_vol: 3.0, evap_vol: 3.0, ..Default::default() });
}

/// The pond takes the 2 held and the 3 of inflow as it always has, then the
/// 10 of rain: 15.
#[test]
fn r4_the_pond_takes_stored_water_and_inflow_first_then_the_rain() {
    check_t(2.0, Drive { usflow: 3.0, rain: 10.0, pond: 100.0, ..Default::default() },
            Expect { area: 1.0, rain_vol: 10.0, pond: 15.0, ..Default::default() });
}

/// The pond's 4 is met from the 50 held, so it has no unmet demand and takes
/// no rain: v = 46 + 10 x (1 + v/1000), so v = 56/0.99.
#[test]
fn r4_a_pond_demand_met_from_storage_takes_no_rain() {
    let v = 56.0 / 0.99;
    let area = 1.0 + v / 1000.0;
    check_t(50.0, Drive { rain: 10.0, pond: 4.0, ..Default::default() },
            Expect { v, area, rain_vol: 10.0 * area, pond: 4.0, ..Default::default() });
}

/// The 2 held meets part of the pond's 5, and the 3 still unmet is less than
/// the 10 of rain on the empty storage area, so the pond takes all 5. The solve
/// then starts 3 below zero: v = -3 + 10 x (1 + v/1000), so v = 7/0.99.
#[test]
fn r4_a_pond_demand_partly_met_from_storage_takes_the_rest_from_the_rain() {
    let v = 7.0 / 0.99;
    let area = 1.0 + v / 1000.0;
    check_t(2.0, Drive { rain: 10.0, pond: 5.0, ..Default::default() },
            Expect { v, area, rain_vol: 10.0 * area, pond: 5.0, ..Default::default() });
}

/// STORED WATER IS THE POND'S FIRST. R4 keeps today's rule that the pond
/// takes min(demand, volume after inflow) before anything else, so with 20
/// held and a demand of 100 the pond takes all 20 and evaporation, which
/// would have been 5, finds nothing. Evaporation comes before the pond only
/// for the same-step rain (the tests above).
#[test]
fn r4_the_pond_takes_stored_water_before_evaporation_as_it_always_has() {
    check_t(20.0, Drive { evap: 5.0, pond: 100.0, ..Default::default() },
            Expect { area: 1.0, pond: 20.0, ..Default::default() });
}

/// The pond takes 15 of the 20 held. The 5 left cannot cover evaporation of
/// 8, which is limited to it.
#[test]
fn r4_losses_are_limited_to_what_the_pond_leaves() {
    check_t(20.0, Drive { evap: 8.0, pond: 15.0, ..Default::default() },
            Expect { area: 1.0, evap_vol: 5.0, pond: 15.0, ..Default::default() });
}

// ===========================================================================
// R5. Forced level: unchanged by this work, and pinned so that it stays so.
// ===========================================================================

fn forced(level: f64, path: Path) -> Rig {
    Rig::with(T, path, move |n| n.forced_level_input = konst(level))
}

/// Forced empty with evaporation 5: fluxes are read at the forced volume and
/// are NOT limited to the water there. evap_vol is 5 x 1 = 5 from a storage
/// that held nothing, and the adjustment reports the 5 ML created for it:
/// adjustment = forced volume - (0 - 5) = +5.
#[test]
fn r5_a_forced_empty_storage_still_evaporates_in_full_and_reports_the_adjustment() {
    for path in BOTH {
        let o = forced(80.0, path).step(Drive { evap: 5.0, ..Default::default() });
        assert_out(&o, &Expect { area: 1.0, evap_vol: 5.0, ..Default::default() }, &format!("{path:?}"));
        assert!((o.adj - 5.0).abs() <= TOL, "{path:?}: adjustment_volume expected +5, got {}", o.adj);
    }
}

/// Forced empty with rain 10: rain_vol is 10 x 1, and forcing destroys it:
/// adjustment = 0 - (0 + 10) = -10.
#[test]
fn r5_a_forced_empty_storage_is_rained_on_and_the_adjustment_removes_it() {
    for path in BOTH {
        let o = forced(80.0, path).step(Drive { rain: 10.0, ..Default::default() });
        assert_out(&o, &Expect { area: 1.0, rain_vol: 10.0, ..Default::default() }, &format!("{path:?}"));
        assert!((o.adj + 10.0).abs() <= TOL, "{path:?}: adjustment_volume expected -10, got {}", o.adj);
    }
}

/// Forced releases are not limited to the water available either: the order
/// of 20 is released from nothing. adjustment = 0 - (0 - 5 - 20) = +25.
#[test]
fn r5_a_forced_empty_storage_meets_an_order_without_the_water() {
    for path in BOTH {
        let o = forced(80.0, path).step(Drive { evap: 5.0, dues: ds1(20.0), ..Default::default() });
        assert_out(&o, &Expect { area: 1.0, evap_vol: 5.0, ds: ds1(20.0), ..Default::default() },
                   &format!("{path:?}"));
        assert!((o.adj - 25.0).abs() <= TOL, "{path:?}: adjustment_volume expected +25, got {}", o.adj);
    }
}

/// Forced to 85 m: 500 ML, area 1.5. Evaporation 4 x 1.5 = 6, seepage
/// 2 x 1.5 = 3. From empty, adjustment = 500 - (0 - 6 - 3) = +509.
#[test]
fn r5_a_forced_level_reads_its_fluxes_at_the_forced_volume() {
    for path in BOTH {
        let o = forced(85.0, path).step(Drive { evap: 4.0, seep: 2.0, ..Default::default() });
        assert_out(&o, &Expect { v: 500.0, area: 1.5, evap_vol: 6.0, seep_vol: 3.0, ..Default::default() },
                   &format!("{path:?}"));
        assert!((o.adj - 509.0).abs() <= TOL, "{path:?}: adjustment_volume expected +509, got {}", o.adj);
    }
}

/// The pond's new access to rain (R4) belongs to the solved step. On a forced
/// step the pond takes stored water only, as before: nothing here, and the
/// 10 ML of rain goes to the adjustment, -10.
#[test]
fn r5_the_pond_takes_no_rain_on_a_forced_step() {
    for path in BOTH {
        let o = forced(80.0, path).step(Drive { rain: 10.0, pond: 100.0, ..Default::default() });
        assert_out(&o, &Expect { area: 1.0, rain_vol: 10.0, ..Default::default() }, &format!("{path:?}"));
        assert!((o.adj + 10.0).abs() <= TOL, "{path:?}: adjustment_volume expected -10, got {}", o.adj);
    }
}

// ===========================================================================
// R6. `exists`
// ===========================================================================

/// While it does not exist the storage passes its contents and inflow down
/// ds_1 (7 + 3 = 10), has no surface (area 0) and no climate volumes, and the
/// pond gets nothing, whatever the rain, evaporation and empty storage area.
#[test]
fn r6_a_storage_that_does_not_exist_has_no_area_and_no_climate_volumes() {
    for path in BOTH {
        let mut rig = Rig::with(T, path, |n| n.exists = konst(0.0));
        rig.exists = false;
        rig.node.volume = 7.0;
        let o = rig.step(Drive { usflow: 3.0, rain: 10.0, evap: 5.0, seep: 1.0, pond: 4.0, ..Default::default() });
        assert_out(&o, &Expect { ds: ds1(10.0), ..Default::default() }, &format!("{path:?}"));
    }
}

/// Two steps not existing, then it exists, empty: v = 10/0.99 as for any
/// empty storage.
#[test]
fn r6_a_storage_that_comes_back_into_existence_empty_fills_by_rain() {
    let v = 10.0 / 0.99;
    for path in BOTH {
        let mut rig = Rig::with(T, path, |n| n.exists = konst(0.0));
        rig.exists = false;
        rig.node.volume = 300.0;
        let rain = Drive { rain: 10.0, ..Default::default() };
        assert_out(&rig.step(rain), &Expect { ds: ds1(300.0), ..Default::default() }, &format!("{path:?} gone 1"));
        assert_out(&rig.step(rain), &Expect::default(), &format!("{path:?} gone 2"));
        rig.node.exists = konst(1.0);
        rig.exists = true;
        assert_out(&rig.step(rain), &Expect { v, area: 1.0 + v / 1000.0, rain_vol: v, ..Default::default() },
                   &format!("{path:?} back"));
    }
}

// ===========================================================================
// R7. An empty storage area of 0 behaves as it always has.
// ===========================================================================

/// The docs example table: an empty storage has no surface, so rain on it is
/// nothing and it stays empty, step after step.
#[test]
fn r7_an_empty_storage_with_an_empty_storage_area_of_zero_stays_empty_in_the_rain() {
    for path in BOTH {
        let mut rig = Rig::new(DOCS, path);
        for step in 1..=3 {
            let o = rig.step(Drive { rain: 10.0, ..Default::default() });
            assert_out(&o, &Expect::default(), &format!("{path:?} step {step}"));
        }
    }
}

/// With an empty storage area of zero there is no rain on the empty storage for the pond or for an
/// order to take.
#[test]
fn r7_the_pond_and_orders_get_no_rain_with_an_empty_storage_area_of_zero() {
    for path in BOTH {
        let o = Rig::new(DOCS, path)
            .step(Drive { rain: 10.0, pond: 100.0, dues: ds1(25.0), ..Default::default() });
        assert_out(&o, &Expect::default(), &format!("{path:?}"));
    }
}

/// With an empty storage area of zero a storage cannot be emptied by evaporation in one step:
/// area(v) = v/500, so v = 2 - 5 x v/500 and v = 2/1.01. Evaporation is in
/// full on that area, as it always was.
#[test]
fn r7_evaporation_with_an_empty_storage_area_of_zero_is_in_full_on_the_solved_area() {
    let v = 2.0 / 1.01;
    let area = v / 500.0;
    for path in BOTH {
        let o = Rig::holding(DOCS, path, 2.0).step(Drive { evap: 5.0, ..Default::default() });
        assert_out(&o, &Expect { v, area, evap_vol: 5.0 * area, ..Default::default() }, &format!("{path:?}"));
    }
}

/// An order that empties a storage with an empty storage area of zero leaves no surface, so
/// there is no rain and no evaporation: the order gets the 20 held.
#[test]
fn r7_a_storage_with_an_empty_storage_area_of_zero_drained_by_an_order_has_no_climate_volumes() {
    for path in BOTH {
        let o = Rig::holding(DOCS, path, 20.0)
            .step(Drive { rain: 10.0, evap: 5.0, dues: ds1(100.0), ..Default::default() });
        assert_out(&o, &Expect { ds: ds1(20.0), ..Default::default() }, &format!("{path:?}"));
    }
}

// ===========================================================================
// Scenarios: alternating wet and dry spells, checked step by step against the
// oracle, with the closure and loss checks of `Rig::step` on every step.
// ===========================================================================

/// Runs `days` on `path` against the oracle. Returns the outputs.
fn run_against_oracle(rows: Rows, path: Path, v0: f64, days: &[Drive]) -> Vec<Out> {
    let mut rig = Rig::holding(rows, path, v0);
    days.iter()
        .enumerate()
        .map(|(day, d)| {
            let e = oracle(rows, rig.node.volume, d);
            let o = rig.step(*d);
            assert_out(&o, &e, &format!("{path:?} day {day}"));
            o
        })
        .collect()
}

/// Thirty days on T: evaporation 4 mm every day, rain 8 mm on days 0, 1, 10,
/// 11 and 20. Hand-derived checkpoints, with a(v) = 1 + v/1000:
///   day 0: v = 4 x a(v), so v0 = 4/0.996
///   day 1: v1 = (v0 + 4)/0.996
///   day 2: v2 = (v1 - 4)/1.004
///   day 3: v3 = (v2 - 4)/1.004, about 0.032
///   day 4: v3 < 4: empty, evap_vol = v3
///   days 5 to 9: bone dry, evap_vol = 0
///   day 10: the same fill as day 0
/// Over the run, rain_vol - evap_vol summed is the volume at the end.
#[test]
fn scenario_wet_and_dry_spells_on_a_sloping_floor() {
    let wet = [0usize, 1, 10, 11, 20];
    let days: Vec<Drive> = (0..30)
        .map(|i| Drive { rain: if wet.contains(&i) { 8.0 } else { 0.0 }, evap: 4.0, ..Default::default() })
        .collect();
    let v0 = 4.0 / 0.996;
    let v1 = (v0 + 4.0) / 0.996;
    let v2 = (v1 - 4.0) / 1.004;
    let v3 = (v2 - 4.0) / 1.004;
    for path in BOTH {
        let out = run_against_oracle(T, path, 0.0, &days);
        for (day, v) in [(0, v0), (1, v1), (2, v2), (3, v3), (4, 0.0), (9, 0.0), (10, v0), (11, v1), (20, v0)] {
            assert!((out[day].v - v).abs() <= TOL, "{path:?} day {day}: volume expected {v}, got {}", out[day].v);
        }
        assert!((out[4].evap_vol - v3).abs() <= TOL, "{path:?}: day 4 evaporates what was left");
        for day in 5..10 {
            assert!(out[day].evap_vol == 0.0, "{path:?} day {day}: a bone-dry storage evaporates nothing");
        }
        let rain: f64 = out.iter().map(|o| o.rain_vol).sum();
        let evap: f64 = out.iter().map(|o| o.evap_vol).sum();
        assert!((rain - evap - out[29].v).abs() <= 1e-8, "{path:?}: cumulative balance, rain {rain} evap {evap}");
        // Rain is 8 x a(v) on each wet day: a(v0) and a(v1) in the two full
        // spells, a(v0) on day 20. The storage dries out after each spell.
        let rain_by_hand = 2.0 * (16.0 + 8.0 * (v0 + v1) / 1000.0) + 8.0 * (1.0 + v0 / 1000.0);
        assert!((rain - rain_by_hand).abs() <= TOL, "{path:?}: rain_vol expected {rain_by_hand}, got {rain}");
        assert!(out[29].v == 0.0);
    }
}

/// A pond on a tank that is usually dry: pond demand 3 and an order of 5 on
/// ds_1 every day, evaporation 2 and seepage 1, with showers and two inflow
/// pulses. Area is 1 at every volume, so day 0 by hand: rain 9, net 6; the
/// pond takes 3 of it, losses 3 in full, and the order gets the other 3.
#[test]
fn scenario_a_pond_and_an_order_on_a_tank_that_is_usually_dry() {
    let rain = [9.0, 0.0, 0.0, 2.0, 30.0, 0.0, 0.0, 0.0, 4.0, 0.0, 0.0, 12.0, 0.5, 0.0, 0.0, 0.0];
    let days: Vec<Drive> = rain
        .iter()
        .enumerate()
        .map(|(i, r)| Drive {
            usflow: if i == 6 || i == 13 { 7.5 } else { 0.0 },
            rain: *r,
            evap: 2.0,
            seep: 1.0,
            pond: 3.0,
            dues: ds1(5.0),
        })
        .collect();
    for path in BOTH {
        let out = run_against_oracle(TANK, path, 0.0, &days);
        assert_out(&out[0],
                   &Expect { area: 1.0, rain_vol: 9.0, evap_vol: 2.0, seep_vol: 1.0, pond: 3.0, ds: ds1(3.0),
                             ..Default::default() },
                   &format!("{path:?} day 0 by hand"));
        // Day 4: rain 30, net 27, pond 3, order 5: 30 - 3 - 3 - 5 = 19 kept.
        assert!((out[4].v - 19.0).abs() <= TOL, "{path:?} day 4: got {}", out[4].v);
        let total = |f: fn(&Out) -> f64| out.iter().map(f).sum::<f64>();
        let balance = total(|o| o.usflow) + total(|o| o.rain_vol)
            - total(|o| o.evap_vol) - total(|o| o.seep_vol) - total(|o| o.pond) - total(|o| o.ds[0])
            - out[out.len() - 1].v;
        assert!(balance.abs() <= 1e-8, "{path:?}: cumulative balance residual {balance}");
    }
}

/// Talgai with an empty storage area of 0.01 km2 through showers, a flow pulse and a long dry
/// spell with a small order. Its first segment is 0.001 ML deep and the next
/// 1 ML, both at 0.01 km2, so the storage crosses rows as it wets and dries.
#[test]
fn scenario_a_small_weir_through_showers_a_pulse_and_a_dry_spell() {
    let days: Vec<Drive> = (0..40)
        .map(|i| Drive {
            usflow: if i == 12 { 3.0 } else { 0.0 },
            rain: match i { 0 | 1 | 2 => 6.0, 8 => 0.05, 30..=33 => 15.0, _ => 0.0 },
            evap: 5.0,
            seep: 0.5,
            pond: 0.0,
            dues: ds1(if (14..18).contains(&i) { 0.4 } else { 0.0 }),
        })
        .collect();
    for path in BOTH {
        let out = run_against_oracle(TALGAI_WITH_AREA, path, 0.0, &days);
        // Day 0 by hand: net 0.5 mm on 0.01 km2 is 0.005 ML kept.
        assert!((out[0].v - 0.005).abs() <= TOL, "{path:?} day 0: got {}", out[0].v);
        // Days 1 and 2 keep 0.005 more each: 0.015. Day 3 loses 5.5 mm x 0.01
        // = 0.055 at most, so it takes the 0.015 and the weir is dry.
        assert!((out[2].v - 0.015).abs() <= TOL && out[3].v == 0.0, "{path:?} days 2 and 3");
        assert!((out[3].evap_vol + out[3].seep_vol - 0.015).abs() <= TOL, "{path:?} day 3 loses what was held");
        // Day 8, dry: 0.05 mm of rain is 0.0005 ML, all evaporated or seeped, 10:1.
        assert!((out[8].evap_vol - 0.0005 * 5.0 / 5.5).abs() <= TOL, "{path:?} day 8: {}", out[8].evap_vol);
        assert!((out[8].seep_vol - 0.0005 * 0.5 / 5.5).abs() <= TOL, "{path:?} day 8: {}", out[8].seep_vol);
        // Day 12: the pulse of 3 arrives at an empty storage and ends above 1 ML,
        // where area(v) = 0.01 + 0.04 x (v - 1)/24. With s = 5.5 x 0.04/24,
        // v = 3 - 5.5 x area(v) gives v = (2.945 + s)/(1 + s), about 2.927.
        let s = 5.5 * 0.04 / 24.0;
        let v12 = (2.945 + s) / (1.0 + s);
        assert!((out[12].v - v12).abs() <= TOL, "{path:?} day 12: expected {v12}, got {}", out[12].v);
    }
}

/// Wet and dry spells behind an outlet shut by its MOL (85 m, 500 ML): the
/// order never flows, so the storage behaves as the oracle's with no order.
#[test]
fn scenario_wet_and_dry_spells_below_a_mol() {
    let mut rig = Rig::with(T, Path::Plain, |n| n.outlet_definition[0] = OutletDefinition::OutletWithMOL(85.0));
    for day in 0..30 {
        let d = Drive { rain: if day % 7 < 2 { 9.0 } else { 0.0 }, evap: 3.0, seep: 1.0, ..Default::default() };
        let e = oracle(T, rig.node.volume, &d);
        let o = rig.step(Drive { dues: ds1(50.0), ..d });
        assert_out(&o, &e, &format!("day {day}"));
    }
}


// ---------------------------------------------------------------------------
// R8. A negative rate runs the other way (ADR-0038 §8). Negative rain takes
// water, and negative evaporation or seepage adds it. At the empty storage
// each flux counts by its direction: gains are in full, and whatever runs as
// a loss shares the water available in proportion to its rate.
//
// Rig::step asserts that rain is a gain and that losses are not negative, so
// these tests drive the node themselves. All use TANK, whose area is 1 km2 at
// every volume, so each mm is 1 ML.
// ---------------------------------------------------------------------------

/// One step with signed rates. Returns (end volume, rain_vol, evap_vol,
/// seep_vol, area, ds_1), having checked that the node balance closes and
/// that nothing is negative that cannot be.
fn signed_step(rows: Rows, path: Path, held: f64, rain: f64, evap: f64, seep: f64, due: f64) -> [f64; 6] {
    let mut rig = Rig::holding(rows, path, held);
    let n = &mut rig.node;
    n.rain_mm_input = konst(rain);
    n.evap_mm_input = konst(evap);
    n.seep_mm_input = konst(seep);
    n.ds_orders_due = [due, 0.0, 0.0, 0.0];
    n.run_flow_phase(&mut rig.dc, &mut rig.acc);
    let ds_1 = n.remove_dsflow(0);
    let v = n.volume;
    let r = rig.idx.map(|i| rig.dc.get_current_value(i));
    let (area, rain_vol, evap_vol, seep_vol) = (r[1], r[2], r[3], r[4]);
    let ctx = format!("{path:?} held {held} rain {rain} evap {evap} seep {seep} due {due}: v {v} rain_vol {rain_vol} evap_vol {evap_vol} seep_vol {seep_vol} ds_1 {ds_1}");
    for x in [v, area, rain_vol, evap_vol, seep_vol, ds_1] {
        assert!(x.is_finite(), "every result must be finite: {ctx}");
    }
    assert!(v >= 0.0 && ds_1 >= 0.0, "volume and flow must not be negative: {ctx}");
    let residual = (v - held) - (rain_vol - evap_vol - seep_vol - ds_1);
    assert!(residual.abs() <= TOL, "the node balance must close, residual {residual:e}: {ctx}");
    [v, rain_vol, evap_vol, seep_vol, area, ds_1]
}

fn assert_signed(got: [f64; 6], want: [f64; 4], ctx: &str) {
    for (g, w) in got.iter().zip(want.iter()) {
        assert!((g - w).abs() <= TOL, "{ctx}: got {got:?}, want (v, rain_vol, evap_vol, seep_vol) = {want:?}");
    }
}

/// Negative rain of 5 asks for 5 ML and the tank holds 2. It takes the 2.
#[test]
fn r8_negative_rain_takes_only_the_water_held() {
    for path in BOTH {
        assert_signed(signed_step(TANK, path, 2.0, -5.0, 0.0, 0.0, 0.0), [0.0, -2.0, 0.0, 0.0], "negative rain");
    }
}

/// Negative rain of 5 and evaporation of 3 are both losses: 8 asked of the 6
/// held, so each gets 6/8 of its rate. Rain -3.75, evaporation 2.25.
#[test]
fn r8_negative_rain_shares_a_shortfall_with_evaporation_by_rate() {
    for path in BOTH {
        assert_signed(signed_step(TANK, path, 6.0, -5.0, 3.0, 0.0, 0.0), [0.0, -3.75, 2.25, 0.0], "rain and evap as losses");
    }
}

/// An empty tank has nothing for negative rain or evaporation to take.
#[test]
fn r8_losses_of_either_sign_take_nothing_from_an_empty_storage() {
    for path in BOTH {
        assert_signed(signed_step(TANK, path, 0.0, -5.0, 3.0, 0.0, 0.0), [0.0, 0.0, 0.0, 0.0], "empty");
    }
}

/// Negative evaporation of 2 is a gain of 2, in full. With the 1 held that is
/// 3 available to a seepage of 5, which takes the 3.
#[test]
fn r8_negative_evaporation_is_a_gain_in_full() {
    for path in BOTH {
        assert_signed(signed_step(TANK, path, 1.0, 0.0, -2.0, 5.0, 0.0), [0.0, 0.0, -2.0, 3.0], "negative evap");
    }
}

/// Rain of 3 and negative evaporation of 2 give 5 to an empty tank, and a
/// seepage of 8 takes the 5.
#[test]
fn r8_rain_and_negative_evaporation_together_feed_the_seepage() {
    for path in BOTH {
        assert_signed(signed_step(TANK, path, 0.0, 3.0, -2.0, 8.0, 0.0), [0.0, 3.0, -2.0, 5.0], "two gains");
    }
}

/// Away from the empty storage nothing is limited: 1 held, rain -1, evaporation
/// -4 and seepage 2 change the volume by -1 + 4 - 2 = +1, to 2.
#[test]
fn r8_signed_rates_are_in_full_where_the_storage_holds_water() {
    for path in BOTH {
        assert_signed(signed_step(TANK, path, 1.0, -1.0, -4.0, 2.0, 0.0), [2.0, -1.0, -4.0, 2.0], "interior");
    }
}

/// A release gets what the losses leave, whatever their signs: 10 held, negative
/// rain of 4 and evaporation of 3 take 7, and an order of 100 gets the 3 left.
#[test]
fn r8_a_release_gets_what_signed_losses_leave() {
    for path in BOTH {
        let got = signed_step(TANK, path, 10.0, -4.0, 3.0, 0.0, 100.0);
        assert_signed(got, [0.0, -4.0, 3.0, 0.0], "losses then release");
        assert!((got[5] - 3.0).abs() <= TOL, "ds_1 should be 3, got {}", got[5]);
    }
}

/// The pond's rain take is of net rain, and net rain counts each rate by its
/// sign. On an empty tank with no rain, negative evaporation of 4 is a gain of
/// 4 ML, and a pond demand of 10 takes all of it (ADR-0038 §5, §8).
#[test]
fn r8_negative_evaporation_feeds_the_pond_on_an_empty_storage() {
    for path in BOTH {
        let mut rig = Rig::new(TANK, path);
        let n = &mut rig.node;
        n.evap_mm_input = konst(-4.0);
        n.pond_demand_input = konst(10.0);
        n.run_flow_phase(&mut rig.dc, &mut rig.acc);
        let v = n.volume;
        let r = rig.idx.map(|i| rig.dc.get_current_value(i));
        let (rain_vol, evap_vol, seep_vol, pond) = (r[2], r[3], r[4], r[5]);
        let ctx = format!("{path:?}: v {v} rain_vol {rain_vol} evap_vol {evap_vol} seep_vol {seep_vol} pond {pond}");
        assert!((pond - 4.0).abs() <= TOL, "the pond takes the 4 ML: {ctx}");
        assert!((evap_vol + 4.0).abs() <= TOL, "the gain is in full: {ctx}");
        assert!(v == 0.0 && rain_vol == 0.0 && seep_vol == 0.0, "nothing else moves: {ctx}");
        // 0 = rain_vol - evap_vol - seep_vol - pond
        assert!((rain_vol - evap_vol - seep_vol - pond - v).abs() <= TOL, "the node balance closes: {ctx}");
    }
}

/// Negative seepage of 2 is a gain of 2, in full, as negative evaporation is.
/// With the 1 held that is 3 available to an evaporation of 5, which takes the 3.
#[test]
fn r8_negative_seepage_is_a_gain_in_full() {
    for path in BOTH {
        assert_signed(signed_step(TANK, path, 1.0, 0.0, 5.0, -2.0, 0.0), [0.0, 0.0, 3.0, -2.0], "negative seep");
    }
}

/// Random signed rates on T and TANK, on both solver paths. signed_step checks
/// closure. Here: each flux has the sign of its rate and is no larger than its
/// rate x area, a gain is in full, and losses fall short only where the storage
/// ends empty, in proportion to their rates.
#[test]
fn r8_fuzz_signed_rates_close_and_limit_only_losses() {
    let mut state: u64 = 0x2545_F491_4F6C_DD1D;
    let mut next = || {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((state >> 11) as f64) / ((1u64 << 53) as f64)
    };
    for rows in [T, TANK] {
        for path in BOTH {
            for _ in 0..4000 {
                let held = if next() < 0.3 { 0.0 } else { 20.0 * next() };
                let rate = |u: f64, z: f64| if z < 0.25 { 0.0 } else { 20.0 * u - 10.0 };
                let (rain, evap, seep) = (rate(next(), next()), rate(next(), next()), rate(next(), next()));
                let due = if next() < 0.3 { 15.0 * next() } else { 0.0 };
                let [v, rain_vol, evap_vol, seep_vol, area, _] = signed_step(rows, path, held, rain, evap, seep, due);
                let ctx = format!("{path:?} held {held} rain {rain} evap {evap} seep {seep} due {due}");
                // (flux, rate, true where a positive rate is a gain)
                let fluxes = [(rain_vol, rain, true), (evap_vol, evap, false), (seep_vol, seep, false)];
                let mut short = [0.0; 3];
                for (k, (flux, rate, gain_when_positive)) in fluxes.into_iter().enumerate() {
                    let full = rate * area;
                    assert!(flux * full >= 0.0 && flux.abs() <= full.abs() + 1e-12, "sign and size: {ctx}");
                    let is_gain = (rate > 0.0) == gain_when_positive;
                    if is_gain {
                        assert!((flux - full).abs() <= 1e-12, "a gain is in full: {ctx}");
                    } else if full != 0.0 {
                        short[k] = 1.0 - flux / full;
                    }
                }
                let limited: Vec<f64> = fluxes.iter().zip(short.iter())
                    .filter(|((_, rate, gain_when_positive), _)| *rate != 0.0 && ((*rate > 0.0) != *gain_when_positive))
                    .map(|(_, s)| *s).collect();
                if limited.iter().any(|s| *s > 1e-9) {
                    assert!(v == 0.0, "losses fall short only where the storage ends empty: {ctx}");
                    for s in &limited {
                        assert!((s - limited[0]).abs() <= 1e-9, "losses share in proportion to their rates: {ctx}");
                    }
                }
            }
        }
    }
}
