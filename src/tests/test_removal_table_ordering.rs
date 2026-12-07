//! Orders through a loss table and a splitter table, against an oracle of the
//! intended behaviour (ADR-0029).
//!
//!   (1) The node orders the smallest inflow q whose passing flow, q - f(q),
//!       reaches the order on ds_1.
//!   (2) Where more inflow passes no more, the order is held at the smallest
//!       inflow that passes the most the table ever passes.
//!
//! The oracle works the answer out from the table's rows alone, by a method that
//! shares nothing with `RemovalTable` or `TableDiscontinuous`.
//!
//! Run with `cargo test removal_table_ordering -- --nocapture` to see the tables
//! of numbers behind the assertions.

use crate::data_management::data_cache::DataCache;
use crate::hydrology::accounts::account_manager::AccountManager;
use crate::io::ini_model_io::IniModelIO;
use crate::model::Model;
use crate::nodes::loss_node::LossNode;
use crate::nodes::splitter_node::SplitterNode;
use crate::nodes::Node;
use crate::numerical::table::Table;

type Rows = [(f64, f64)];

// ---------------------------------------------------------------------------
// The oracle
// ---------------------------------------------------------------------------

/// What the node should order.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Oracle {
    /// The order can be met; this is the smallest inflow that meets it.
    Met(f64),
    /// No inflow meets the order. `q` is the smallest inflow that passes the
    /// most the table can ever pass, `max_passing`.
    Capped { q: f64, max_passing: f64 },
}

impl Oracle {
    fn q(&self) -> f64 {
        match *self {
            Oracle::Met(q) => q,
            Oracle::Capped { q, .. } => q,
        }
    }
}

/// A passing slope closer to zero than this is flat. A segment that removes all
/// additional inflow has a passing slope of zero in real arithmetic, but the two
/// columns rarely subtract to the same number at both ends, so the computed slope
/// comes out a few 1e-16 either side of zero (ADR-0029 §3).
const FLAT_TOL: f64 = 1e-9;

/// The rows the table means: a row that repeats the row before it is left out
/// (ADR-0029 §5).
fn distinct(rows: &Rows) -> Vec<(f64, f64)> {
    let mut out: Vec<(f64, f64)> = vec![];
    for &row in rows {
        if out.last() != Some(&row) {
            out.push(row);
        }
    }
    out
}

/// The smallest inflow q >= 0 with q - f(q) >= x, where f is linear between the
/// rows and the last segment is extended. No rows, or one row, removes nothing
/// (ADR-0029 §4).
///
/// The method is one walk over the segments in ascending inflow, tracking the
/// passing flow p at the start of each. Within a segment p is linear, so the
/// first q that reaches x is solved for: q_lo + (x - p_lo) / slope. Nothing is
/// sampled.
///
/// Across a flat segment p does not change, so the walk finds no solution inside
/// it. An order equal to the flat level was already met at the segment's lower
/// end, so the oracle picks the lowest inflow of a flat. An order above the level
/// is first met in a later, rising segment.
///
/// If the walk ends without meeting x and the extended last segment does not
/// rise, x cannot be met. The most a continuous piecewise-linear p passes is then
/// passed at a row, so it is never approached without being reached.
///
/// An order of zero is met by q = 0.
fn oracle(rows: &Rows, x: f64) -> Oracle {
    let rows = distinct(rows);
    if !(x > 0.0) {
        return Oracle::Met(0.0);
    }
    if rows.len() < 2 {
        return Oracle::Met(x);
    }

    let mut p = rows[0].0 - rows[0].1;
    let mut q = rows[0].0;
    let mut best = (q, p);
    let mut tail_slope = 1.0;
    for i in 0..rows.len() - 1 {
        let (q_lo, r_lo) = rows[i];
        let (q_hi, r_hi) = rows[i + 1];
        let dq = q_hi - q_lo;
        let mut slope = 1.0 - (r_hi - r_lo) / dq;
        if slope.abs() <= FLAT_TOL {
            slope = 0.0;
        }
        tail_slope = slope;
        let p_hi = p + slope * dq;
        if slope > 0.0 && p_hi >= x {
            return Oracle::Met((q_lo + (x - p) / slope).min(q_hi));
        }
        if p_hi > best.1 {
            best = (q_hi, p_hi);
        }
        p = p_hi;
        q = q_hi;
    }
    if tail_slope > 0.0 {
        Oracle::Met(q + (x - p) / tail_slope)
    } else {
        Oracle::Capped { q: best.0, max_passing: best.1 }
    }
}

/// The splitter with an order on ds_2 as well. The flow phase gives ds_2 the
/// larger of the table flow and its order, so ds_1 receives
/// min(q - f(q), q - ds_2_order). Both terms are non-decreasing in q, so the
/// smallest q that brings ds_1 to x (or to the most it can be) is the larger of
/// the two inflows that do so term by term (ADR-0029 §6).
fn splitter_oracle(rows: &Rows, ds_1_order: f64, ds_2_order: f64) -> f64 {
    let o = oracle(rows, ds_1_order);
    let reachable = match o {
        Oracle::Met(_) => ds_1_order,
        Oracle::Capped { max_passing, .. } => max_passing,
    };
    o.q().max(reachable + ds_2_order)
}

// ---------------------------------------------------------------------------
// The engine, driven directly
// ---------------------------------------------------------------------------

fn table(rows: &Rows) -> Table {
    let mut t = Table::new(2);
    for (i, (inflow, removed)) in rows.iter().enumerate() {
        t.set_value(i, 0, *inflow);
        t.set_value(i, 1, *removed);
    }
    t
}

fn loss_node(rows: &Rows) -> Result<LossNode, String> {
    let mut n = LossNode::new();
    n.name = "loss".to_string();
    n.loss_table = table(rows);
    n.initialise(&mut DataCache::new(), &mut AccountManager::new())?;
    Ok(n)
}

fn splitter_node(rows: &Rows) -> Result<SplitterNode, String> {
    let mut n = SplitterNode::new();
    n.name = "split".to_string();
    n.splitter_table = table(rows);
    n.ds_2_linked = true;
    n.initialise(&mut DataCache::new(), &mut AccountManager::new())?;
    Ok(n)
}

fn loss_order(n: &mut LossNode, x: f64) -> f64 {
    n.dsorders[0] = x;
    n.run_order_phase(&mut DataCache::new(), &mut AccountManager::new());
    n.usorders
}

fn splitter_order(n: &mut SplitterNode, x: f64, ds_2: f64) -> f64 {
    n.dsorders[0] = x;
    n.dsorders[1] = ds_2;
    n.run_order_phase(&mut DataCache::new(), &mut AccountManager::new());
    n.usorders
}

/// What the node sends down ds_1 from an inflow of `q`, with no orders.
fn loss_flow(rows: &Rows, q: f64) -> f64 {
    let mut n = loss_node(rows).expect("table should be accepted");
    n.add_usflow(q, 0);
    n.run_flow_phase(&mut DataCache::new(), &mut AccountManager::new());
    n.remove_dsflow_primary()
}
fn splitter_flow(rows: &Rows, q: f64) -> f64 {
    let mut n = splitter_node(rows).expect("table should be accepted");
    n.add_usflow(q, 0);
    n.run_flow_phase(&mut DataCache::new(), &mut AccountManager::new());
    n.remove_dsflow_primary()
}

/// One-shot conveniences for the named cases.
fn loss(rows: &Rows, x: f64) -> f64 {
    loss_order(&mut loss_node(rows).expect("table should be accepted"), x)
}
fn split(rows: &Rows, x: f64, ds_2: f64) -> f64 {
    splitter_order(&mut splitter_node(rows).expect("table should be accepted"), x, ds_2)
}

// ---------------------------------------------------------------------------
// Comparison
// ---------------------------------------------------------------------------

fn close(a: f64, b: f64) -> bool {
    a == b || (a - b).abs() <= 1e-6 * a.abs().max(b.abs()) + 1e-9
}

/// At a flat passing segment the right answer jumps: an order at the flat level
/// takes the lowest inflow, an order a hair above takes the far end. An order
/// within rounding of the level may legitimately land either side, so the engine
/// is accepted if it agrees with the oracle at x or a hair either side of x.
fn agrees(engine: f64, expected: impl Fn(f64) -> f64, x: f64) -> bool {
    let d = 1e-9 * x.abs() + 1e-12;
    close(engine, expected(x)) || close(engine, expected(x - d)) || close(engine, expected(x + d))
}

/// Orders below, at, between and above every passing level of the table, and
/// far beyond it.
fn order_grid(rows: &Rows) -> Vec<f64> {
    let mut levels: Vec<f64> = rows.iter().map(|r| r.0 - r.1).filter(|p| *p > 0.0).collect();
    levels.extend(rows.iter().map(|r| r.0).filter(|q| *q > 0.0));
    levels.sort_by(|a, b| a.partial_cmp(b).unwrap());
    levels.dedup();
    let mut orders = vec![0.0, 1e-9, 0.31, 1.0, 28.8];
    let mut prev = 0.0_f64;
    for l in &levels {
        orders.extend([0.5 * (prev + l), l * (1.0 - 1e-6), *l, l * (1.0 + 1e-6)]);
        prev = *l;
    }
    let top = levels.last().copied().unwrap_or(100.0);
    orders.extend([top + 1.0, 2.0 * top + 10.0, 1e3 * top + 1e3, 1e6, 1e9, 1e12]);
    orders.sort_by(|a, b| a.partial_cmp(b).unwrap());
    orders.dedup();
    orders
}

// The fields are read by Debug, when a mismatch is printed.
#[allow(dead_code)]
#[derive(Debug, Clone)]
struct Mismatch {
    node: &'static str,
    order: f64,
    ds_2: f64,
    engine: f64,
    oracle: f64,
}

const DS_2_ORDERS: [f64; 3] = [0.0, 3.0, 1e7];

/// Every (order, ds_2 order) on the grid where the engine and the oracle differ,
/// for both node types. A breach of what holds for any order is reported as a
/// mismatch too: the order sent upstream is finite, is not negative, and does not
/// fall as the order on ds_1 rises.
fn mismatches(rows: &Rows) -> Vec<Mismatch> {
    let mut out = vec![];
    let orders = order_grid(rows);

    let mut l = loss_node(rows).expect("loss table should be accepted");
    let mut prev = 0.0_f64;
    for &x in &orders {
        let engine = loss_order(&mut l, x);
        let expected = |x: f64| oracle(rows, x).q();
        let sane = engine.is_finite() && engine >= 0.0 && engine >= prev - 1e-9 * prev.abs();
        if !sane || !agrees(engine, expected, x) {
            out.push(Mismatch { node: "loss", order: x, ds_2: 0.0, engine, oracle: expected(x) });
        }
        prev = engine;
    }

    let mut s = splitter_node(rows).expect("splitter table should be accepted");
    for ds_2 in DS_2_ORDERS {
        let mut prev = 0.0_f64;
        for &x in &orders {
            let engine = splitter_order(&mut s, x, ds_2);
            let expected = |x: f64| splitter_oracle(rows, x, ds_2);
            let sane = engine.is_finite() && engine >= 0.0 && engine >= prev - 1e-9 * prev.abs();
            if !sane || !agrees(engine, expected, x) {
                out.push(Mismatch { node: "splitter", order: x, ds_2, engine, oracle: expected(x) });
            }
            prev = engine;
        }
    }
    out
}

fn report(name: &str, rows: &Rows) -> Vec<Mismatch> {
    let m = mismatches(rows);
    println!("[{name}] table {rows:?}: {} mismatches over {} orders", m.len(), order_grid(rows).len());
    for x in m.iter().take(12) {
        println!("    {x:?}");
    }
    m
}

fn assert_matches_intent(name: &str, rows: &Rows) {
    let m = report(name, rows);
    assert!(m.is_empty(), "{name}: expected the engine to match the oracle, got {m:?}");
}

// ---------------------------------------------------------------------------
// The oracle checks itself against the table read as the flow phase reads it
// ---------------------------------------------------------------------------

/// The flow passing at inflow q.
fn passing(rows: &Rows, q: f64) -> f64 {
    let rows = distinct(rows);
    if rows.len() < 2 {
        return q;
    }
    q - table(&rows).interpolate_or_extrapolate(0, 1, q)
}

#[test]
fn oracle_answer_passes_the_order_and_nothing_smaller_does() {
    let shapes: [&Rows; 6] = [
        &[(0.0, 0.0), (100.0, 10.0)],
        &THRESHOLD_BREAKOUT,
        &FLAT_MIDDLE,
        &TWO_FLATS,
        &ONE_TO_ONE_TAIL,
        &[(0.0, 0.0), (100.0, 100.0)],
    ];
    for rows in shapes {
        for x in order_grid(rows) {
            match oracle(rows, x) {
                Oracle::Met(q) => {
                    assert!(passing(rows, q) >= x - 1e-9 * x.max(1.0), "{rows:?} x={x} q={q}");
                    if q > 0.0 {
                        let below = q * (1.0 - 1e-9);
                        assert!(passing(rows, below) < x, "{rows:?} x={x}: {below} already passes it");
                    }
                }
                Oracle::Capped { q, max_passing } => {
                    assert!(max_passing < x);
                    assert!((passing(rows, q) - max_passing).abs() < 1e-9);
                    for more in [q * 2.0 + 1.0, 1e9, 1e15] {
                        assert!(passing(rows, more) <= max_passing + 1e-6, "{rows:?}: more inflow helped");
                    }
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// The shapes a table can take
// ---------------------------------------------------------------------------

const THRESHOLD_BREAKOUT: [(f64, f64); 4] = [(0.0, 0.0), (1000.0, 0.0), (2000.0, 500.0), (1e8, 1e7)];
/// Passing: 0, 100, 100 (flat from inflow 100 to 200), then 150 at 300.
const FLAT_MIDDLE: [(f64, f64); 4] = [(0.0, 0.0), (100.0, 0.0), (200.0, 100.0), (300.0, 150.0)];
/// Passing: 0, 50, 50 (flat 100..200), 100, 100 (flat 300..500), 300 at 900.
const TWO_FLATS: [(f64, f64); 6] =
    [(0.0, 0.0), (100.0, 50.0), (200.0, 150.0), (300.0, 200.0), (500.0, 400.0), (900.0, 600.0)];
/// Passing: 0, 200, then 200 for ever.
const ONE_TO_ONE_TAIL: [(f64, f64); 3] = [(0.0, 0.0), (200.0, 0.0), (1000.0, 800.0)];

#[test]
fn shape_01_no_table_matches_intent() {
    assert_matches_intent("01 no table", &[]);
}

/// A table of one row can only be `0, 0`. It removes nothing, as no table does
/// (ADR-0029 §4), and the modeller's table is left as written.
#[test]
fn shape_02_one_row_table_removes_nothing() {
    let rows = [(0.0, 0.0)];
    assert_matches_intent("02 one row", &rows);
    let mut l = loss_node(&rows).unwrap();
    assert_eq!(l.loss_table.get_values_as_vec(), vec![0.0, 0.0], "the table is as written");
    let mut s = splitter_node(&rows).unwrap();
    for x in [0.0, 1.0, 50.0, 100.0, 150.0, 1e9] {
        assert_eq!(loss_order(&mut l, x), x);
        for ds_2 in DS_2_ORDERS {
            assert_eq!(splitter_order(&mut s, x, ds_2), x + ds_2);
        }
    }
}

#[test]
fn shape_03_all_zeros_matches_intent() {
    assert_matches_intent("03 all zeros", &[(0.0, 0.0), (50.0, 0.0), (700.0, 0.0)]);
}

#[test]
fn shape_04_proportional_matches_intent() {
    assert_matches_intent("04 proportional 10%", &[(0.0, 0.0), (100.0, 10.0)]);
    assert_matches_intent("04 proportional 10%, three rows", &[(0.0, 0.0), (36.1, 3.61), (83.4, 8.34)]);
    assert!(close(loss(&[(0.0, 0.0), (100.0, 10.0)], 90.0), 100.0));
    assert!(close(loss(&[(0.0, 0.0), (100.0, 10.0)], 9e6), 1e7), "extends the last segment");
}

#[test]
fn shape_05_threshold_breakout_matches_intent() {
    assert_matches_intent("05 threshold breakout", &THRESHOLD_BREAKOUT);
    assert_eq!(loss(&THRESHOLD_BREAKOUT, 1000.0), 1000.0);
    assert!(close(loss(&THRESHOLD_BREAKOUT, 1500.0), 2000.0));
}

/// An order AT the flat level takes the lowest inflow of the flat; an order just
/// above jumps to the far end.
#[test]
fn shape_06_flat_in_the_middle_matches_intent() {
    assert_matches_intent("06 flat middle", &FLAT_MIDDLE);
    assert_eq!(loss(&FLAT_MIDDLE, 100.0), 100.0);
    assert_eq!(split(&FLAT_MIDDLE, 100.0, 0.0), 100.0);
    assert!(close(loss(&FLAT_MIDDLE, 100.0001), 200.0002));
    assert!(close(split(&FLAT_MIDDLE, 100.0001, 0.0), 200.0002));
    assert!(close(loss(&FLAT_MIDDLE, 125.0), 250.0));
}

#[test]
fn shape_07_two_flats_matches_intent() {
    assert_matches_intent("07 two flats", &TWO_FLATS);
    assert_eq!(loss(&TWO_FLATS, 50.0), 100.0);
    assert!(close(loss(&TWO_FLATS, 75.0), 250.0));
    assert_eq!(loss(&TWO_FLATS, 100.0), 300.0);
    assert!(close(loss(&TWO_FLATS, 200.0), 700.0));
}

/// The capping case of intent (2), with breakpoints that subtract exactly.
#[test]
fn shape_08_one_to_one_tail_matches_intent() {
    assert_matches_intent("08 1:1 tail", &ONE_TO_ONE_TAIL);
    for x in [200.0, 201.0, 300.0, 1e6, 1e12] {
        assert_eq!(loss(&ONE_TO_ONE_TAIL, x), 200.0);
        assert_eq!(split(&ONE_TO_ONE_TAIL, x, 0.0), 200.0);
        assert_eq!(split(&ONE_TO_ONE_TAIL, x, 50.0), 250.0, "the ds_2 order adds to the capped ds_1 order");
    }
}

#[test]
fn shape_09_everything_removed_matches_intent() {
    assert_matches_intent("09 everything removed", &[(0.0, 0.0), (100.0, 100.0)]);
    assert_eq!(loss(&[(0.0, 0.0), (100.0, 100.0)], 50.0), 0.0);
    assert_eq!(split(&[(0.0, 0.0), (100.0, 100.0)], 50.0, 7.0), 7.0, "only the ds_2 order goes upstream");
    // Everything removed up to a point, then some passes.
    assert_matches_intent("09b everything removed, then half", &[(0.0, 0.0), (100.0, 100.0), (200.0, 150.0)]);
}

const FP_A: [(f64, f64); 3] = [(0.0, 0.0), (1.0, 0.7), (4.0, 3.7)];
const FP_B: [(f64, f64); 3] = [(0.0, 0.0), (36.1, 8.3), (83.4, 55.6)];

/// A 1:1 tail whose passing flow falls by rounding: 1 - 0.7 is
/// 0.30000000000000004 and 4 - 3.7 is 0.2999999999999998. Nothing more than 0.3
/// passes, so every order above it is held at the inflow of 1 (ADR-0029 §3).
/// Read as a fall, the tail gave a loss node an order of -1.35e14 for 0.31.
#[test]
fn shape_10a_one_to_one_tail_that_rounds_down_is_capped() {
    assert_eq!(1.0 - 0.7, 0.30000000000000004);
    assert_eq!(4.0 - 3.7, 0.2999999999999998);
    assert_eq!(oracle(&FP_A, 0.31), Oracle::Capped { q: 1.0, max_passing: 0.30000000000000004 });
    assert_matches_intent("10a tail rounds down", &FP_A);

    let mut l = loss_node(&FP_A).unwrap();
    assert!(close(loss_order(&mut l, 0.15), 0.5));
    assert!(close(loss_order(&mut l, 0.29), 0.29 / 0.3));
    for x in [0.3000001, 0.31, 1.0, 100.0, 1e12] {
        assert_eq!(loss_order(&mut l, x), 1.0, "order {x}");
        assert_eq!(split(&FP_A, x, 0.0), 1.0, "order {x}");
    }
    assert!(close(split(&FP_A, 0.31, 5.0), 5.3));
}

/// A 1:1 tail whose passing flow rises by rounding: 36.1 - 8.3 is 27.8 and
/// 83.4 - 55.6 is 27.800000000000004. Read as a rise, the tail gave both nodes
/// an order of 1.3e16 for 28.8.
#[test]
fn shape_10b_one_to_one_tail_that_rounds_up_is_capped() {
    assert_eq!(36.1 - 8.3, 27.8);
    assert_eq!(83.4 - 55.6, 27.800000000000004);
    assert_eq!(oracle(&FP_B, 28.8), Oracle::Capped { q: 36.1, max_passing: 27.8 });
    assert_matches_intent("10b tail rounds up", &FP_B);

    for x in [27.9, 28.8, 1e12] {
        assert_eq!(loss(&FP_B, x), 36.1, "order {x}");
        assert_eq!(split(&FP_B, x, 0.0), 36.1, "order {x}");
    }
}

/// A row that repeats the row before it is left out, wherever it is in the
/// table (ADR-0029 §5). As a final row it used to end the table for orders and
/// not for flows: an order of 500 went upstream as 100.
#[test]
fn shape_11_a_repeated_row_is_left_out() {
    let once: &Rows = &[(0.0, 0.0), (100.0, 10.0)];
    let variants: [&Rows; 4] = [
        &[(0.0, 0.0), (0.0, 0.0), (100.0, 10.0)],
        &[(0.0, 0.0), (100.0, 10.0), (100.0, 10.0)],
        &[(0.0, 0.0), (0.0, 0.0), (100.0, 10.0), (100.0, 10.0), (100.0, 10.0)],
        &[(0.0, 0.0), (100.0, 0.0), (100.0, 0.0), (200.0, 50.0)],
    ];
    for rows in variants {
        assert_matches_intent("11 repeated row", rows);
    }
    for rows in &variants[..3] {
        for x in [45.0, 90.0, 500.0] {
            assert_eq!(loss(rows, x), loss(once, x), "{rows:?} order {x}");
            assert_eq!(split(rows, x, 3.0), split(once, x, 3.0), "{rows:?} order {x}");
        }
    }
    assert!(close(loss(once, 500.0), 500.0 / 0.9), "the last segment extends");

    // `0, 0` twice is the one-row table.
    let zeros = [(0.0, 0.0), (0.0, 0.0)];
    assert_matches_intent("11 zeros", &zeros);
    assert_eq!(loss(&zeros, 50.0), 50.0);
    assert_eq!(split(&zeros, 50.0, 3.0), 53.0);

    // A repeated inflow with a different amount removed is still refused.
    assert!(loss_node(&[(0.0, 0.0), (100.0, 10.0), (100.0, 20.0)]).is_err());
    assert!(splitter_node(&[(0.0, 0.0), (100.0, 10.0), (100.0, 20.0)]).is_err());
}

/// The flow phase reads the working copy, so a repeated row is left out of the
/// flows as it is of the orders (ADR-0029 §5). Above a repeated final row the
/// last segment extends: 10% here, where the flow phase used to remove 10 at
/// every inflow above 100.
#[test]
fn shape_11_a_repeated_row_is_left_out_of_the_flows() {
    let once: &Rows = &[(0.0, 0.0), (100.0, 10.0)];
    let twice: &Rows = &[(0.0, 0.0), (100.0, 10.0), (100.0, 10.0)];
    let middle: &Rows = &[(0.0, 0.0), (100.0, 10.0), (100.0, 10.0), (200.0, 60.0)];
    let middle_once: &Rows = &[(0.0, 0.0), (100.0, 10.0), (200.0, 60.0)];
    for q in [0.0, 50.0, 99.99999999999999, 100.0, 100.00000000000001, 150.0, 510.0, 1e6] {
        assert_eq!(loss_flow(twice, q), loss_flow(once, q), "inflow {q}");
        assert_eq!(splitter_flow(twice, q), splitter_flow(once, q), "inflow {q}");
        assert_eq!(loss_flow(middle, q), loss_flow(middle_once, q), "inflow {q}");
        assert_eq!(splitter_flow(middle, q), splitter_flow(middle_once, q), "inflow {q}");
    }
    assert_eq!(loss_flow(twice, 510.0), 459.0);
}

/// The flows are the table's own: what passes at each inflow is the inflow less
/// the modeller's table interpolated there, bit for bit, on tables with 1:1
/// segments that do and do not subtract to one passing flow (ADR-0029 §3).
#[test]
fn flows_are_read_from_the_table_as_written() {
    let shapes: [&Rows; 6] = [&[(0.0, 0.0), (100.0, 10.0)], &THRESHOLD_BREAKOUT, &FLAT_MIDDLE, &ONE_TO_ONE_TAIL, &FP_A, &FP_B];
    for rows in shapes {
        let written = table(rows);
        for q in [0.0, 0.5, 1.0, 36.1, 60.0, 83.4, 100.0, 150.0, 1500.0, 5e8] {
            let expected = q - written.interpolate_or_extrapolate(0, 1, q).max(0.0).min(q);
            assert_eq!(loss_flow(rows, q), expected, "{rows:?} inflow {q}");
            assert_eq!(splitter_flow(rows, q), expected, "{rows:?} inflow {q}");
        }
    }
}

/// A table that removes nothing holds no order back at either node, even where
/// its last two rows are closer together than rounding at their inflow. The
/// splitter used to read those two rows as a last segment that passes no more,
/// and held an order of 2e9 on ds_1 to 1e9, where the loss node sent 2e9.
#[test]
fn a_table_that_removes_nothing_holds_no_order_back() {
    let rows = [(0.0, 0.0), (1e9, 0.0), (1000000000.0000002, 0.0)];
    assert!(rows[2].0 > rows[1].0);
    for x in [5e8, 1e9, 2e9, 1e12] {
        assert_eq!(loss(&rows, x), x);
        assert_eq!(split(&rows, x, 0.0), x);
        assert_eq!(split(&rows, x, 7.0), x + 7.0);
    }
}

/// How close two passing flows must be to be one (ADR-0029 §3). The second
/// segment runs from an inflow of 100 to 1e6 and passes `gain` more at its top
/// than at its bottom. A gain inside the tolerance of 8 * EPSILON * 1e6, about
/// 1.8e-9, is no gain: an order just above 100 is met on the segment after. A
/// gain of 1e-3 is a gain, and half of it is ordered from halfway along.
#[test]
fn a_gain_within_rounding_is_no_gain_and_a_larger_one_is() {
    let table_with = |gain: f64| [(0.0, 0.0), (100.0, 0.0), (1e6, 1e6 - 100.0 - gain), (2e6, 1.5e6)];

    let within = table_with(4.0 * f64::EPSILON * 1e6);
    assert!(within[2].0 - within[2].1 > 100.0, "the table does gain, by less than the tolerance");
    assert_eq!(loss(&within, 100.0), 100.0);
    for x in [100.0000000001, 100.000001, 100.5] {
        let q = loss(&within, x);
        assert!(q >= 1e6 && q < 1e6 + 2.0, "order {x} gave {q}");
        assert_eq!(split(&within, x, 0.0), q);
    }

    let beyond = table_with(1e-3);
    let gain = (beyond[2].0 - beyond[2].1) - 100.0;
    let q = loss(&beyond, 100.0 + 0.5 * gain);
    assert!((q - 500_050.0).abs() < 1.0, "half the gain should be ordered from halfway along: {q}");
    assert_eq!(split(&beyond, 100.0 + 0.5 * gain, 0.0), q);

    // Eight times the tolerance is a gain too, so the tolerance is no wider
    // than that. The segment is steep, and the order comes back within a few
    // ML of halfway.
    let just_beyond = table_with(64.0 * f64::EPSILON * 1e6);
    let gain = (just_beyond[2].0 - just_beyond[2].1) - 100.0;
    let q = loss(&just_beyond, 100.0 + 0.5 * gain);
    assert!(q > 400_000.0 && q < 600_000.0, "half the gain should be ordered from about halfway along: {q}");
}

/// A row passes more only if it also clears the most passed so far (ADR-0029
/// §3). Here 200 rows each pass a little less than the row before, inside the
/// tolerance each time, and then one row passes more than the row before it
/// while still passing less than the first did. That row is no gain. Read as
/// one, the passing flow would fall from one row to the next, and the order
/// translation would hold a segment that runs backwards.
#[test]
fn a_rise_after_a_drift_downward_does_not_lower_the_most_passed() {
    let mut rows = vec![(0.0, 0.0), (1e6, 5e5)];
    let (mut q, mut r) = (1e6_f64, 5e5_f64);
    for _ in 0..200 {
        q += 1e-6;
        r += 1e-6 + 1.2e-9;
        rows.push((q, r));
    }
    q += 1e-6;
    r += 1e-6 - 1e-8;
    rows.push((q, r));

    let n = rows.len();
    let passing = |i: usize| rows[i].0 - rows[i].1;
    assert!(passing(n - 1) > passing(n - 2) + 8.0 * f64::EPSILON * 1e6, "the last row clears the row before it");
    assert!(passing(n - 1) < passing(1), "and still passes less than the run began with");

    let mut l = loss_node(&rows).expect("each fall is inside the slope check's tolerance");
    let mut previous = 0.0;
    for x in [1.0, 250_000.0, 499_999.0, 500_000.0, 500_000.5, 600_000.0, 1e9] {
        let sent = loss_order(&mut l, x);
        assert!(sent.is_finite() && sent >= previous, "order {x} sent {sent} after {previous}");
        assert!(sent <= 1e6, "nothing more passes above an inflow of 1e6: order {x} sent {sent}");
        assert_eq!(split(&rows, x, 0.0), sent, "order {x}");
        previous = sent;
    }
    assert_eq!(loss(&rows, 600_000.0), 1e6);
}

/// The checks on a table, and their messages, for both node types. A table of
/// one row passes them only as `0, 0` (ADR-0029 §4).
#[test]
fn an_invalid_table_is_refused_with_a_message_naming_the_node() {
    let cases: [(&Rows, &str, &str); 7] = [
        (&[(0.0, 5.0)],
         "loss table has loss exceeding inflow. Table column 1 exceeds column 0 at row 1",
         "splitter table has effluent exceeding inflow. Table column 1 exceeds column 0 at row 1"),
        (&[(5.0, 0.0)],
         "loss table. Table must start at zero but starts at 5",
         "splitter table. Table must start at zero but starts at 5"),
        (&[(0.0, 0.0), (100.0, 10.0), (50.0, 20.0)],
         "loss table. Table is not monotonically increasing at row 3",
         "splitter table. Table is not monotonically increasing at row 3"),
        (&[(0.0, 0.0), (100.0, 10.0), (100.0, 20.0)],
         "loss table. Table is discontinuous at row 3",
         "splitter table. Table is discontinuous at row 3"),
        (&[(0.0, -1.0), (100.0, 0.0)],
         "loss table. Table contains a negative value at row 1",
         "splitter table. Table contains a negative value at row 1"),
        (&[(0.0, 0.0), (100.0, 110.0)],
         "loss table has loss exceeding inflow. Table column 1 exceeds column 0 at row 2",
         "splitter table has effluent exceeding inflow. Table column 1 exceeds column 0 at row 2"),
        (&[(0.0, 0.0), (100.0, 10.0), (200.0, 150.0)],
         "loss table slope exceeds 1:1 (outflow would decrease). Table slope between column 0 and column 1 exceeds 1:1 at row 3",
         "splitter table slope exceeds 1:1 (ds_1 flow would decrease). Table slope between column 0 and column 1 exceeds 1:1 at row 3"),
    ];
    for (rows, loss_message, splitter_message) in cases {
        assert_eq!(loss_node(rows).err().unwrap(), format!("Node 'loss' {loss_message}"), "{rows:?}");
        assert_eq!(splitter_node(rows).err().unwrap(), format!("Node 'split' {splitter_message}"), "{rows:?}");
    }
}

/// The splitter's two terms and its cap, on a table with a capped tail and one
/// without.
#[test]
fn splitter_ds_2_order_and_cap() {
    let ten: &Rows = &[(0.0, 0.0), (1000.0, 100.0)];
    // Table takes 11.1 of 111.1: a ds_2 order below that changes nothing.
    assert!(close(split(ten, 100.0, 5.0), 100.0 / 0.9));
    // A ds_2 order above the table's effluent: the plain sum.
    assert_eq!(split(ten, 100.0, 20.0), 120.0);
    assert_eq!(split(ten, 0.0, 20.0), 20.0);

    // Capped at 200 on ds_1: the ds_2 order is added to the CAPPED ds_1 order,
    // not to the order as placed.
    assert_eq!(split(&ONE_TO_ONE_TAIL, 300.0, 0.0), 200.0);
    assert_eq!(split(&ONE_TO_ONE_TAIL, 300.0, 50.0), 250.0);
    assert_eq!(split(&ONE_TO_ONE_TAIL, 300.0, 1e7), 200.0 + 1e7);
    // Beneath the cap.
    assert_eq!(split(&ONE_TO_ONE_TAIL, 150.0, 50.0), 200.0);
}

// ---------------------------------------------------------------------------
// The sweep
// ---------------------------------------------------------------------------

/// splitmix64, so the sweep does not depend on the version of any crate.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E3779B97F4A7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}

const AWKWARD_STEPS: [f64; 12] = [0.7, 36.1, 83.4, 0.1, 0.3, 1.1, 47.3, 12.7, 3.3, 250.9, 0.07, 8.3];
const ROUND_STEPS: [f64; 6] = [1.0, 5.0, 10.0, 100.0, 1000.0, 2500.0];

/// A table built from a slope for each segment: ascending inflows, a removed
/// slope in [0, 1] for each segment, and the removed column as the running sum
/// of slope * inflow step, all in floating point. Slopes of 0 and of 1 turn up
/// at random positions, and about a quarter of the segments with a slope of 1
/// do not subtract to the same passing flow at both ends.
fn random_table(rng: &mut Rng) -> Vec<(f64, f64)> {
    let nsegs = 1 + rng.below(6);
    let mut rows = vec![(0.0, 0.0)];
    let (mut inflow, mut removed) = (0.0_f64, 0.0_f64);
    for _ in 0..nsegs {
        let step = match rng.below(3) {
            0 => AWKWARD_STEPS[rng.below(12) as usize],
            1 => ROUND_STEPS[rng.below(6) as usize],
            _ => ((rng.unit() * 5000.0).round() / 10.0).max(0.1),
        };
        let slope = match rng.below(10) {
            0..=2 => 0.0,
            3..=5 => 1.0,
            6 => 0.5,
            7 => 0.1,
            _ => rng.unit(),
        };
        inflow += step;
        removed += slope * step;
        rows.push((inflow, removed));
    }
    rows
}

const SWEEP_SEED: u64 = 20261207;
const SWEEP_TABLES: usize = 5000;

/// Every table of the sweep is accepted, and both nodes order what the oracle
/// does at every order on the grid.
#[test]
fn sweep_of_tables_built_from_slopes_matches_intent() {
    let mut rng = Rng(SWEEP_SEED);
    let mut rounded_flats = 0;
    let mut bad: Vec<(Vec<(f64, f64)>, Vec<Mismatch>)> = vec![];
    for _ in 0..SWEEP_TABLES {
        let rows = random_table(&mut rng);
        if rows.windows(2).any(|w| {
            let (a, b) = (w[0].0 - w[0].1, w[1].0 - w[1].1);
            a != b && (a - b).abs() <= 1e-9 * a.abs().max(b.abs())
        }) {
            rounded_flats += 1;
        }
        let m = mismatches(&rows);
        if !m.is_empty() {
            bad.push((rows, m));
        }
    }
    println!("[sweep] {SWEEP_TABLES} tables, {rounded_flats} with a 1:1 segment that does not subtract to one passing flow, {} with a mismatch", bad.len());
    for (rows, m) in bad.iter().take(5) {
        println!("[sweep] table {rows:?}\n    {:?}", &m[..m.len().min(4)]);
    }
    assert!(rounded_flats > 500, "the sweep should exercise the rounding: {rounded_flats}");
    assert!(bad.is_empty(), "{} tables disagree with the oracle", bad.len());
}

/// A long run of 1:1 rows built by a running sum, as an optimiser would build
/// them. Each row is within rounding of the row before it, and after twenty the
/// passing flow has drifted further than rounding from where the run began. The
/// run is still one passing flow (ADR-0029 §3): compared only with the level
/// where the run began, a late row read as a rise, and an order of 28.8 went
/// upstream as 2.7e12.
#[test]
fn a_long_run_of_one_to_one_rows_does_not_drift_into_a_rise() {
    for (start, step, steps) in [((36.1, 8.3), 0.2, 21), ((36.1, 8.3), 0.2, 22), ((1024.0, 0.0), 0.4, 22), ((36.1, 8.3), 0.1, 400)] {
        let mut rows = vec![(0.0, 0.0), start];
        let (mut q, mut r): (f64, f64) = start;
        for _ in 0..steps {
            q += step;
            r += step;
            rows.push((q, r));
        }
        let most = start.0 - start.1;
        assert!(rows.iter().any(|row| (row.0 - row.1 - most).abs() > 8.0 * f64::EPSILON * row.0),
            "the run should drift further than one row's rounding: {start:?} {step} {steps}");
        assert_matches_intent("long 1:1 run", &rows);
        for x in [most + 1.0, 2.0 * most + 1000.0, 1e12] {
            assert_eq!(loss(&rows, x), start.0, "{start:?} {step} {steps} order {x}");
            assert_eq!(split(&rows, x, 0.0), start.0, "{start:?} {step} {steps} order {x}");
        }
    }
}

/// The sweep again with long tables: up to 80 segments, most of them in runs
/// that share one step and one slope, so that runs of twenty and more 1:1 rows
/// turn up.
#[test]
fn sweep_of_long_tables_with_runs_matches_intent() {
    let mut rng = Rng(SWEEP_SEED + 1);
    let mut long_runs = 0;
    let mut bad: Vec<(Vec<(f64, f64)>, Vec<Mismatch>)> = vec![];
    for _ in 0..1000 {
        let mut rows = vec![(0.0, 0.0)];
        let (mut inflow, mut removed) = (0.0_f64, 0.0_f64);
        let target = 20 + rng.below(61) as usize;
        while rows.len() <= target {
            let step = match rng.below(2) {
                0 => AWKWARD_STEPS[rng.below(12) as usize],
                _ => ROUND_STEPS[rng.below(6) as usize],
            };
            let slope = match rng.below(4) {
                0 => 0.0,
                1 => rng.unit(),
                _ => 1.0,
            };
            let run = 1 + rng.below(40) as usize;
            if slope == 1.0 && run >= 20 {
                long_runs += 1;
            }
            for _ in 0..run {
                inflow += step;
                removed += slope * step;
                rows.push((inflow, removed));
            }
        }
        let m = mismatches(&rows);
        if !m.is_empty() {
            bad.push((rows, m));
        }
    }
    println!("[long sweep] 1000 tables, {long_runs} runs of 20 or more 1:1 rows, {} with a mismatch", bad.len());
    for (rows, m) in bad.iter().take(3) {
        println!("[long sweep] table {rows:?}\n    {:?}", &m[..m.len().min(4)]);
    }
    assert!(long_runs > 200, "the sweep should exercise long runs: {long_runs}");
    assert!(bad.is_empty(), "{} tables disagree with the oracle", bad.len());
}

/// The three ways a table went wrong before ADR-0029 §3, each on a table the
/// sweep found.
#[test]
fn sweep_worst_cases() {
    // A 1:1 tail whose passing flow rounds up: both nodes ordered 4.2e28.
    let up = [(0.0, 0.0), (0.3, 0.0), (480.5, 480.2)];
    assert_eq!(oracle(&up, 1e12), Oracle::Capped { q: 0.3, max_passing: 0.3 });
    assert_eq!(loss(&up, 1e12), 0.3);
    assert_eq!(split(&up, 1e12, 0.0), 0.3);
    assert_eq!(loss(&up, 0.31), 0.3);

    // A 1:1 tail whose passing flow rounds down: the loss node ordered -4.6e28.
    let down = [(0.0, 0.0), (0.07, 0.035), (156.76999999999998, 156.73499999999999)];
    assert_eq!(oracle(&down, 1e12), Oracle::Capped { q: 0.07, max_passing: 0.035 });
    assert_eq!(loss(&down, 1e12), 0.07);
    assert_eq!(split(&down, 1e12, 0.0), 0.07);

    // A 1:1 segment that rounds down, followed by a 1:1 tail. The cap landed on
    // the far end of the first segment: 1000.3 was ordered to deliver the 0.3
    // that an inflow of 0.3 delivers.
    let over = [(0.0, 0.0), (0.3, 0.0), (1000.3, 1000.0), (1146.8999999999999, 1146.6)];
    assert_eq!(oracle(&over, 1.0), Oracle::Capped { q: 0.3, max_passing: 0.3 });
    assert_eq!(loss(&over, 1.0), 0.3);
    assert_eq!(split(&over, 1.0, 0.0), 0.3);

    // An order between the two rounded ends of a 1:1 segment (12.7 and
    // 12.700000000000003 here) was read off a segment of slope 2.8e16 and came
    // back as 0. The two ends are one passing flow now, so an order above 12.7
    // is met on the segment after.
    let sliver = [(0.0, 0.0), (12.7, 0.0), (112.7, 100.0), (433.3, 100.0)];
    assert_eq!(112.7 - 100.0, 12.700000000000003);
    assert_eq!(loss(&sliver, 12.7), 12.7);
    assert!(close(loss(&sliver, 12.700000000000001), 112.7));
    assert!(close(loss(&sliver, 12.71), 112.71));
}


// ---------------------------------------------------------------------------
// End to end
// ---------------------------------------------------------------------------

/// A storage above the node, a regulated user ordering `order` below it. The
/// storage can release up to 1000 through its outlet at the starting level
/// (12000 held, of which the outlet reaches all).
fn rig(node_type: &str, table: &str, order: f64) -> String {
    let (ds_2, sink) = if node_type == "splitter" {
        ("ds_2 = effluent_gauge\n", "\n[node.effluent_gauge]\ntype = gauge\nloc = 10, 30\n")
    } else {
        ("", "")
    };
    format!("
[kalix]
start = 2020-01-01
end = 2020-01-05

[node.dam]
type = storage
loc = 0, 0
initial_volume = 12000
dimensions = 0,  0,     0,  0,
             10, 12000, 10, 0,
             11, 12100, 10, 1000,
ds_1 = thing

[node.thing]
type = {node_type}
loc = 0, 20
table = {table}
ds_1 = user_1
{ds_2}
[node.user_1]
type = regulated_user
loc = 0, 30
order = {order}
{sink}
[outputs]
node.thing.usflow
node.thing.ds_1
node.user_1.diversion
node.dam.volume
")
}

fn run(ini: &str) -> Model {
    let mut model = IniModelIO::read_model_string(ini).unwrap_or_else(|e| panic!("model should load: {e}"));
    model.configure().unwrap_or_else(|e| panic!("model should configure: {e}"));
    model.run().unwrap_or_else(|e| panic!("model should run: {e}"));
    model
}

fn series(model: &Model, name: &str) -> Vec<f64> {
    let idx = model.data_cache.get_existing_series_idx(name).unwrap_or_else(|| panic!("missing series {name}"));
    model.data_cache.series(idx).values.clone()
}

fn end_to_end(node_type: &str, table: &str, order: f64) -> (Vec<f64>, Vec<f64>, Vec<f64>, Vec<f64>) {
    let m = run(&rig(node_type, table, order));
    let out = (
        series(&m, "node.thing.usflow"),
        series(&m, "node.thing.ds_1"),
        series(&m, "node.user_1.diversion"),
        series(&m, "node.dam.volume"),
    );
    println!("[e2e {node_type}] table {table} order {order}: usflow {:?} ds_1 {:?} diversion {:?} dam volume {:?}",
             out.0, out.1, out.2, out.3);
    out
}

fn all_close(values: &[f64], expected: f64) -> bool {
    values.iter().all(|v| (v - expected).abs() < 1e-9 * expected.abs().max(1.0))
}

/// The order can be met: the release is the oracle's inflow and ds_1 gets the order.
#[test]
fn end_to_end_reachable_orders_are_delivered() {
    for node_type in ["loss", "splitter"] {
        // Proportional: 100 needs 111.1.
        let (usflow, ds_1, diversion, _) = end_to_end(node_type, "0, 0, 1000, 100", 100.0);
        assert!(all_close(&usflow, oracle(&[(0.0, 0.0), (1000.0, 100.0)], 100.0).q()), "{node_type} {usflow:?}");
        assert!(all_close(&ds_1, 100.0));
        assert!(all_close(&diversion, 100.0));

        // Flat in the middle: 100 is passed by any inflow from 100 to 200. The lowest is released.
        let (usflow, ds_1, _, _) = end_to_end(node_type, "0, 0, 100, 0, 200, 100, 300, 150", 100.0);
        assert!(all_close(&usflow, 100.0), "{node_type} {usflow:?}");
        assert!(all_close(&ds_1, 100.0));

        // An order above the flat jumps it: 125 needs 250.
        let (usflow, ds_1, _, _) = end_to_end(node_type, "0, 0, 100, 0, 200, 100, 300, 150", 125.0);
        assert!(all_close(&usflow, 250.0), "{node_type} {usflow:?}");
        assert!(all_close(&ds_1, 125.0));
    }
}

/// The capped case, with breakpoints that subtract exactly: the most the table
/// passes is delivered, from the smallest release that does it.
#[test]
fn end_to_end_capped_order_delivers_the_maximum_without_a_runaway_release() {
    for node_type in ["loss", "splitter"] {
        let (usflow, ds_1, diversion, _) = end_to_end(node_type, "0, 0, 200, 0, 1000, 800", 300.0);
        assert!(all_close(&usflow, 200.0), "{node_type} {usflow:?}");
        assert!(all_close(&ds_1, 200.0));
        assert!(all_close(&diversion, 200.0));
    }
}

/// The capped case where the rows do not subtract to one passing flow. The order
/// of 28.8 cannot be met: the most the table passes is 27.8, from an inflow of
/// 36.1. The storage releases 36.1 a step. It used to be asked for 1.3e16, and
/// released all it held in the first step.
#[test]
fn end_to_end_capped_order_with_rounding_releases_what_helps() {
    for node_type in ["loss", "splitter"] {
        let (usflow, ds_1, _, volume) = end_to_end(node_type, "0, 0, 36.1, 8.3, 83.4, 55.6", 28.8);
        assert!(all_close(&usflow, 36.1), "{node_type} {usflow:?}");
        assert!(all_close(&ds_1, 27.8), "{node_type} {ds_1:?}");
        assert!(*volume.last().unwrap() > 11_000.0, "{node_type}: {volume:?}");

        let (usflow, ds_1, _, _) = end_to_end(node_type, "0, 0, 1, 0.7, 4, 3.7", 0.31);
        assert!(all_close(&usflow, 1.0), "{node_type} {usflow:?}");
        assert!(all_close(&ds_1, 0.3), "{node_type} {ds_1:?}");
    }
}

/// A table of one row, `0, 0`, in a model: the order goes upstream unchanged and
/// is delivered, at both nodes.
#[test]
fn end_to_end_one_row_table_passes_the_order() {
    for node_type in ["loss", "splitter"] {
        let (usflow, ds_1, _, _) = end_to_end(node_type, "0, 0", 50.0);
        assert!(all_close(&usflow, 50.0), "{node_type} {usflow:?}");
        assert!(all_close(&ds_1, 50.0), "{node_type} {ds_1:?}");
    }
}

/// A model saved after a run holds the table the modeller wrote: no table where
/// there was none, one row where there was one, and a repeated row still there.
/// The table the node runs on is its own working copy (Manifesto §2.2).
#[test]
fn saving_after_a_run_writes_the_table_as_the_modeller_wrote_it() {
    for node_type in ["loss", "splitter"] {
        for table in ["0, 0", "0, 0, 100, 10, 100, 10"] {
            let before = IniModelIO::read_model_string(&rig(node_type, table, 50.0)).unwrap();
            let after = run(&rig(node_type, table, 50.0));
            assert_eq!(IniModelIO::model_to_string(&after), IniModelIO::model_to_string(&before), "{node_type} {table}");
        }
        let ini = rig(node_type, "0, 0", 50.0).replace("table = 0, 0\n", "");
        let saved = IniModelIO::model_to_string(&run(&ini));
        assert!(!saved.contains("table"), "{node_type}: no table should be written for a node that has none:\n{saved}");
    }
}
