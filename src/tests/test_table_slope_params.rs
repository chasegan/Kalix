//! The slope of each segment of a loss or splitter table as an optimisable
//! parameter, `table_slope_<i>` (ADR-0030).

use crate::data_management::data_cache::DataCache;
use crate::hydrology::accounts::account_manager::AccountManager;
use crate::io::ini_model_io::IniModelIO;
use crate::nodes::loss_node::LossNode;
use crate::nodes::splitter_node::SplitterNode;
use crate::nodes::Node;
use crate::numerical::opt::optimisable_component::OptimisableComponent;
use crate::numerical::opt::{ObjectiveFunction, Optimisable, OptimisationProblem, ParameterMappingConfig};
use crate::numerical::opt::objectives::NseObjective;
use crate::numerical::table::Table;
use crate::timeseries::Timeseries;

type Rows = [(f64, f64)];

fn table(rows: &Rows) -> Table {
    let mut t = Table::new(2);
    for (i, (inflow, removed)) in rows.iter().enumerate() {
        t.set_value(i, 0, *inflow);
        t.set_value(i, 1, *removed);
    }
    t
}

fn loss_node(rows: &Rows) -> LossNode {
    let mut n = LossNode::new();
    n.name = "loss".to_string();
    n.loss_table = table(rows);
    n
}

fn splitter_node(rows: &Rows) -> SplitterNode {
    let mut n = SplitterNode::new();
    n.name = "split".to_string();
    n.splitter_table = table(rows);
    n
}

fn rows_of(t: &Table) -> Vec<(f64, f64)> {
    (0..t.nrows()).map(|r| (t.get_value(r, 0), t.get_value(r, 1))).collect()
}

/// Slopes 0, 0.5, 0.25 and 1 on segments 1000, 1000, 2000 and 6000 wide.
const BREAKOUT: [(f64, f64); 5] = [(0.0, 0.0), (1000.0, 0.0), (2000.0, 500.0), (4000.0, 1000.0), (10000.0, 7000.0)];

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-12 * a.abs().max(b.abs()).max(1.0)
}

/// One parameter for each segment, on both node types. A node with no table, or
/// a table of one row, has none, and a row that repeats the row before it adds
/// none (ADR-0029 §4, §5).
#[test]
fn a_table_lists_one_slope_for_each_segment() {
    let names = vec!["table_slope_0", "table_slope_1", "table_slope_2", "table_slope_3"];
    assert_eq!(loss_node(&BREAKOUT).list_params(), names);
    assert_eq!(splitter_node(&BREAKOUT).list_params(), names);

    for rows in [&[][..], &[(0.0, 0.0)], &[(0.0, 0.0), (0.0, 0.0)]] {
        assert!(loss_node(rows).list_params().is_empty(), "{rows:?}");
        assert!(splitter_node(rows).list_params().is_empty(), "{rows:?}");
    }

    let repeated = [(0.0, 0.0), (100.0, 10.0), (100.0, 10.0), (200.0, 60.0), (200.0, 60.0)];
    assert_eq!(loss_node(&repeated).list_params(), vec!["table_slope_0", "table_slope_1"]);
}

/// The parameters are there before the node has run, and running it does not
/// change them: a node with no table still has none afterwards.
#[test]
fn the_parameters_do_not_depend_on_whether_the_node_has_run() {
    for rows in [&[][..], &[(0.0, 0.0)], &BREAKOUT] {
        let mut l = loss_node(rows);
        let mut s = splitter_node(rows);
        let before = (l.list_params(), s.list_params());
        l.initialise(&mut DataCache::new(), &mut AccountManager::new()).unwrap();
        s.initialise(&mut DataCache::new(), &mut AccountManager::new()).unwrap();
        assert_eq!((l.list_params(), s.list_params()), before, "{rows:?}");
    }
}

#[test]
fn a_slope_reads_as_removed_per_unit_of_inflow_along_its_segment() {
    let l = loss_node(&BREAKOUT);
    let s = splitter_node(&BREAKOUT);
    for (i, expected) in [0.0, 0.5, 0.25, 1.0].into_iter().enumerate() {
        let name = format!("table_slope_{i}");
        assert_eq!(l.get_param(&name).unwrap(), expected);
        assert_eq!(s.get_param(&name).unwrap(), expected);
    }
}

/// Setting a slope moves every row after its segment, so that each later segment
/// keeps its slope. The inflows and the rows before it stay as they were.
#[test]
fn setting_a_slope_keeps_every_other_slope() {
    let mut l = loss_node(&BREAKOUT);
    l.set_param("table_slope_1", 0.1).unwrap();
    assert_eq!(rows_of(&l.loss_table), vec![(0.0, 0.0), (1000.0, 0.0), (2000.0, 100.0), (4000.0, 600.0), (10000.0, 6600.0)]);

    let mut s = splitter_node(&BREAKOUT);
    s.set_param("table_slope_0", 1.0).unwrap();
    assert_eq!(rows_of(&s.splitter_table), vec![(0.0, 0.0), (1000.0, 1000.0), (2000.0, 1500.0), (4000.0, 2000.0), (10000.0, 8000.0)]);
    s.set_param("table_slope_3", 0.0).unwrap();
    assert_eq!(rows_of(&s.splitter_table), vec![(0.0, 0.0), (1000.0, 1000.0), (2000.0, 1500.0), (4000.0, 2000.0), (10000.0, 2000.0)]);
}

/// A row that repeats the row before it goes on repeating it.
#[test]
fn setting_a_slope_keeps_a_repeated_row_repeated() {
    let mut l = loss_node(&[(0.0, 0.0), (100.0, 10.0), (100.0, 10.0), (200.0, 60.0), (200.0, 60.0)]);
    l.set_param("table_slope_0", 0.5).unwrap();
    assert_eq!(rows_of(&l.loss_table), vec![(0.0, 0.0), (100.0, 50.0), (100.0, 50.0), (200.0, 100.0), (200.0, 100.0)]);
    l.set_param("table_slope_1", 1.0).unwrap();
    assert_eq!(rows_of(&l.loss_table), vec![(0.0, 0.0), (100.0, 50.0), (100.0, 50.0), (200.0, 150.0), (200.0, 150.0)]);
    l.initialise(&mut DataCache::new(), &mut AccountManager::new()).unwrap();
}

#[test]
fn a_name_that_is_not_a_slope_of_the_table_is_refused() {
    let mut l = loss_node(&BREAKOUT);
    assert_eq!(l.get_param("table_slope_4").unwrap_err(),
        "Node 'loss': parameter 'table_slope_4' out of range - the table has 4 segments (table_slope_0 to table_slope_3)");
    assert_eq!(l.set_param("table_slope_x", 0.5).unwrap_err(), "Node 'loss': invalid index in parameter 'table_slope_x'");
    assert_eq!(l.set_param("loss_0", 0.5).unwrap_err(), "Node 'loss': unknown parameter 'loss_0'");
    assert_eq!(rows_of(&l.loss_table), BREAKOUT.to_vec(), "a refused name changes nothing");

    // Only the plain form of a number names a segment.
    for alias in ["table_slope_01", "table_slope_+1", "table_slope_1 ", "table_slope_"] {
        assert_eq!(l.get_param(alias).unwrap_err(), format!("Node 'loss': invalid index in parameter '{alias}'"));
    }
    assert_eq!(loss_node(&[(0.0, 0.0), (100.0, 10.0)]).get_param("table_slope_1").unwrap_err(),
        "Node 'loss': parameter 'table_slope_1' out of range - the table has 1 segment (table_slope_0)");

    let mut s = splitter_node(&[]);
    assert_eq!(s.set_param("table_slope_0", 0.5).unwrap_err(),
        "Node 'split' has no table of two or more rows; 'table_slope_0' is not optimisable here");
    assert_eq!(s.splitter_table.nrows(), 0, "a node with no table gains none");
}

/// A slope outside 0 to 1 is written as given, and the node refuses the table
/// when it initialises. An optimiser scores that candidate as infeasible.
#[test]
fn a_slope_outside_zero_to_one_makes_a_table_the_node_refuses() {
    for value in [-0.1, 1.1] {
        let mut l = loss_node(&BREAKOUT);
        l.set_param("table_slope_1", value).unwrap();
        assert!(l.initialise(&mut DataCache::new(), &mut AccountManager::new()).is_err(), "slope {value}");
        let mut s = splitter_node(&BREAKOUT);
        s.set_param("table_slope_1", value).unwrap();
        assert!(s.initialise(&mut DataCache::new(), &mut AccountManager::new()).is_err(), "slope {value}");
    }
}

/// A value that is not a finite number is refused when it is set, and the table
/// is left as it was. NaN would pass every check on the table, which are
/// comparisons, and infinity is not a slope.
#[test]
fn a_value_that_is_not_a_finite_number_is_refused() {
    for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let mut l = loss_node(&BREAKOUT);
        assert!(l.set_param("table_slope_0", value).unwrap_err().contains("cannot be set to"), "{value}");
        assert_eq!(rows_of(&l.loss_table), BREAKOUT.to_vec());
    }
}

/// A loss node with `loss_rate` has the slopes of its table too: the table does
/// not set the loss there, and it still translates orders (ADR-0030 §9).
#[test]
fn a_loss_node_with_a_loss_rate_still_has_the_slopes_of_its_table() {
    let ini = rig("loss").replace("type = loss\n", "type = loss\nloss_rate = 5\n");
    assert!(ini.contains("loss_rate = 5"));
    let mut model = IniModelIO::read_model_string(&ini).unwrap();
    let idx = model.get_node_idx("thing").unwrap();
    let node = model.nodes[idx].optimisable_mut().unwrap();
    assert_eq!(node.list_params().len(), 4);
    node.set_param("table_slope_1", 0.1).unwrap();
    assert_eq!(node.get_param("table_slope_1").unwrap(), 0.1);
}

/// splitmix64, so the sweep depends on the version of no crate.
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

const STEPS: [f64; 12] = [0.7, 36.1, 83.4, 0.1, 47.3, 12.7, 250.9, 1.0, 100.0, 2500.0, 1e6, 1e8];

/// Every slope from 0 to 1 in every segment gives a table both nodes accept
/// (ADR-0030 §2), the ends of the range included, whatever order the slopes are
/// set in and whatever the table held before. Each slope then reads back as it
/// was set, and the orders the node sends upstream are sane.
#[test]
fn every_slope_from_zero_to_one_gives_a_table_the_node_accepts() {
    let mut rng = Rng(20261208);
    let mut corners = 0;
    for case in 0..3000 {
        let segments = 1 + rng.below(12) as usize;
        let mut rows = vec![(0.0, 0.0)];
        let (mut inflow, mut removed) = (0.0_f64, 0.0_f64);
        for _ in 0..segments {
            let step = STEPS[rng.below(12) as usize];
            inflow += step;
            removed += rng.unit() * step;
            rows.push((inflow, removed));
        }
        let mut slopes: Vec<f64> = (0..segments).map(|_| match rng.below(5) {
            0 => 0.0,
            1 | 2 => 1.0,
            _ => rng.unit(),
        }).collect();
        if case % 10 == 0 {
            slopes = vec![1.0; segments];
            corners += 1;
        }
        // Set them in a random order.
        let mut order: Vec<usize> = (0..segments).collect();
        for i in (1..segments).rev() {
            order.swap(i, rng.below(i as u64 + 1) as usize);
        }

        let mut l = loss_node(&rows);
        let mut s = splitter_node(&rows);
        for &i in &order {
            l.set_param(&format!("table_slope_{i}"), slopes[i]).unwrap();
            s.set_param(&format!("table_slope_{i}"), slopes[i]).unwrap();
        }
        assert_eq!(rows_of(&l.loss_table), rows_of(&s.splitter_table));
        for (i, row) in rows_of(&l.loss_table).iter().enumerate() {
            assert_eq!(row.0, rows[i].0, "the inflows are not changed");
        }
        for i in 0..segments {
            let read = l.get_param(&format!("table_slope_{i}")).unwrap();
            assert!((read - slopes[i]).abs() < 1e-6, "case {case}: slope {i} set {} read {read}", slopes[i]);
        }
        l.initialise(&mut DataCache::new(), &mut AccountManager::new())
            .unwrap_or_else(|e| panic!("case {case}: {e}\nslopes {slopes:?}\ntable {:?}", rows_of(&l.loss_table)));
        s.ds_2_linked = true;
        s.initialise(&mut DataCache::new(), &mut AccountManager::new())
            .unwrap_or_else(|e| panic!("case {case}: {e}\nslopes {slopes:?}\ntable {:?}", rows_of(&s.splitter_table)));

        // What can be said of an order without working the table out again: it
        // is finite and does not fall as the order rises. Where the last slope
        // is 1 nothing more passes above the table, so no order asks for more
        // than its last inflow. Where every slope is 0.99 or less, at least a
        // hundredth of any inflow passes.
        let capped = slopes[segments - 1] == 1.0;
        let passes_a_hundredth = slopes.iter().all(|s| *s <= 0.99);
        let mut previous = 0.0;
        for x in [0.0, 0.5 * inflow, inflow, 10.0 * inflow + 1.0] {
            l.dsorders[0] = x;
            l.run_order_phase(&mut DataCache::new(), &mut AccountManager::new());
            let sent = l.usorders;
            assert!(sent.is_finite() && sent >= previous, "case {case}: order {x} sent {sent} after {previous}");
            if capped {
                assert!(sent <= inflow * (1.0 + 1e-12), "case {case}: order {x} sent {sent} past the table's last inflow {inflow}\nslopes {slopes:?}");
            }
            if passes_a_hundredth {
                assert!(sent <= 100.0 * x * (1.0 + 1e-9) + 1e-9, "case {case}: order {x} sent {sent}\nslopes {slopes:?}");
            }
            s.dsorders[0] = x;
            s.dsorders[1] = 0.0;
            s.run_order_phase(&mut DataCache::new(), &mut AccountManager::new());
            // The two nodes agree to within what a narrow last segment allows:
            // its slope is known only as well as its two rows resolve it, and an
            // order above the table extends it.
            assert!((s.usorders - sent).abs() <= 1e-6 * sent.max(1.0), "case {case}: order {x}: splitter {} loss {sent}", s.usorders);
            previous = sent;
        }
    }
    assert!(corners >= 300);
}

/// A table whose slopes are all 1 removes the whole inflow, however its rows
/// round: an order through it sends nothing upstream.
#[test]
fn slopes_of_one_throughout_remove_the_whole_inflow() {
    let mut l = loss_node(&[(0.0, 0.0), (0.1, 0.0), (0.8, 0.0), (36.9, 0.0), (120.3, 0.0), (1e6, 0.0), (1e8 + 0.3, 0.0)]);
    for name in l.list_params() {
        l.set_param(&name, 1.0).unwrap();
    }
    for (inflow, removed) in rows_of(&l.loss_table) {
        assert!(removed <= inflow, "{removed} of {inflow}");
        assert!((inflow - removed).abs() <= 1e-7, "{removed} of {inflow}");
    }
    l.initialise(&mut DataCache::new(), &mut AccountManager::new()).unwrap();
    l.dsorders[0] = 50.0;
    l.run_order_phase(&mut DataCache::new(), &mut AccountManager::new());
    assert_eq!(l.usorders, 0.0);
}

fn rig(node_type: &str) -> String {
    let ds_2 = if node_type == "splitter" { "ds_2 = effluent_gauge\n" } else { "" };
    let sink = if node_type == "splitter" { "\n[node.effluent_gauge]\ntype = gauge\nloc = 10, 30\n" } else { "" };
    format!("
[kalix]
start = 2020-01-01
end = 2020-01-05

[node.headwater]
type = inflow
loc = 0, 0
inflow = 3000
ds_1 = thing

[node.thing]
type = {node_type}
loc = 0, 20
table = 0,     0,
        1000,  0,
        2000,  500,
        4000,  1000,
        10000, 7000
ds_1 = below
{ds_2}
[node.below]
type = gauge
loc = 0, 30
{sink}
[outputs]
node.thing.ds_1
")
}

/// Through the optimiser: the address resolves on both node types, a candidate's
/// slopes reach the run, and the model written afterwards holds the table they
/// made. An inflow of 3000 crosses segments 0, 1 and half of 2.
#[test]
fn the_optimiser_sets_slopes_runs_them_and_the_saved_model_holds_the_table() {
    for node_type in ["loss", "splitter"] {
        let model = IniModelIO::read_model_string(&rig(node_type)).unwrap();
        let config = ParameterMappingConfig::from_strings(vec![
            "node.thing.table_slope_1 = lin_range(g(1), 0, 1)",
            "node.thing.table_slope_2 = lin_range(g(2), 0, 1)",
        ]).unwrap();
        let mut observed = Timeseries::new_daily();
        observed.push(0, 0.0);
        let mut problem = OptimisationProblem::single_comparison(
            model, config, observed, "node.thing.ds_1".to_string(),
            ObjectiveFunction::OneMinusNse(NseObjective::new()),
        );
        problem.resolve().unwrap_or_else(|e| panic!("{node_type}: {e}"));

        problem.set_params(&[0.1, 0.6]).unwrap();
        problem.model.configure().unwrap();
        problem.model.run().unwrap();
        // Removed: 0 to 1000, 0.1 * 1000 to 2000, then 0.6 * 1000 to 3000.
        let idx = problem.model.data_cache.get_existing_series_idx("node.thing.ds_1").unwrap();
        for v in &problem.model.data_cache.series(idx).values {
            assert!(close(*v, 3000.0 - 700.0), "{node_type}: ds_1 {v}");
        }

        let saved = IniModelIO::model_to_string(&problem.model);
        let reloaded = IniModelIO::read_model_string(&saved).unwrap();
        let node = reloaded.get_node("thing").unwrap().optimisable().unwrap();
        for (name, expected) in [("table_slope_0", 0.0), ("table_slope_1", 0.1), ("table_slope_2", 0.6), ("table_slope_3", 1.0)] {
            assert!(close(node.get_param(name).unwrap(), expected), "{node_type} {name}: {}", node.get_param(name).unwrap());
        }
    }
}

fn drift_rig(node_type: &str) -> String {
    rig(node_type).replace(
        "table = 0,     0,\n        1000,  0,\n        2000,  500,\n        4000,  1000,\n        10000, 7000",
        "table = 0, 0, 3572.1, 1786.05, 6666.8, 4880.75")
}

fn problem_mapping_slope_0(node_type: &str) -> OptimisationProblem {
    let ini = drift_rig(node_type);
    assert!(ini.contains("3572.1"), "the rig's table should have been replaced");
    let model = IniModelIO::read_model_string(&ini).unwrap();
    let config = ParameterMappingConfig::from_strings(vec!["node.thing.table_slope_0 = lin_range(g(1), 0, 1)"]).unwrap();
    let mut observed = Timeseries::new_daily();
    observed.push(0, 0.0);
    let mut problem = OptimisationProblem::single_comparison(
        model, config, observed, "node.thing.ds_1".to_string(),
        ObjectiveFunction::OneMinusNse(NseObjective::new()),
    );
    problem.resolve().unwrap();
    problem
}

fn table_of(problem: &OptimisationProblem) -> Vec<(f64, f64)> {
    match problem.model.get_node("thing").unwrap() {
        crate::nodes::NodeEnum::LossNode(n) => rows_of(&n.loss_table),
        crate::nodes::NodeEnum::SplitterNode(n) => rows_of(&n.splitter_table),
        _ => panic!("not a loss node or a splitter"),
    }
}

/// A slope that is not mapped is held at the value the model file gave it, on
/// every candidate (ADR-0030 §4). The second segment of this table has a slope
/// of 1 and is not mapped. Worked out again from the table after each
/// candidate, it drifted: within a few hundred candidates it read
/// 1.000000000000005, the node refused the table, and nearly every candidate
/// after that was refused with it.
#[test]
fn a_slope_that_is_not_mapped_does_not_drift_over_many_candidates() {
    for node_type in ["loss", "splitter"] {
        let mut problem = problem_mapping_slope_0(node_type);
        problem.model.configure().unwrap();
        let mut rng = Rng(4242);
        for candidate in 0..5000 {
            problem.set_params(&[rng.unit()]).unwrap();
            if candidate % 50 == 0 || candidate > 4900 {
                problem.model.run().unwrap_or_else(|e| panic!("{node_type}: candidate {candidate} was refused: {e}"));
            }
            let rows = table_of(&problem);
            let slope_1 = (rows[2].1 - rows[1].1) / (rows[2].0 - rows[1].0);
            assert!((slope_1 - 1.0).abs() <= 4.0 * f64::EPSILON, "{node_type}: candidate {candidate}: the slope that is not mapped reads {slope_1:e}");
        }
    }
}

/// The table a candidate leaves depends on that candidate alone: the same gene
/// gives the same table, bit for bit, on a model that has seen thousands of
/// other candidates and on one that has seen none. So the best candidate
/// applied at the end, and each worker's copy of it, are the table that was
/// scored.
#[test]
fn a_candidates_table_does_not_depend_on_the_candidates_before_it() {
    for node_type in ["loss", "splitter"] {
        let mut fresh = problem_mapping_slope_0(node_type);
        fresh.set_params(&[0.3]).unwrap();

        let mut used = problem_mapping_slope_0(node_type);
        let mut rng = Rng(7);
        for _ in 0..3000 {
            used.set_params(&[rng.unit()]).unwrap();
        }
        used.set_params(&[0.3]).unwrap();
        assert_eq!(table_of(&used), table_of(&fresh), "{node_type}");
    }
}

/// A worker's copy of the problem gives the table the problem itself gives, bit
/// for bit, whenever the copy is made: DE copies the problem after its first
/// candidates have run on it. The table has slopes that are not mapped before,
/// between and after the mapped ones, 0 and 1 among them, and the mapped ones
/// are written out of row order. The rows before the first mapped segment are
/// not written at all, so they stay as the model file has them.
#[test]
fn a_workers_copy_gives_the_same_table_whenever_it_is_made() {
    let table = "table = 0, 0, 36.1, 7.3, 83.4, 54.6, 120.9, 54.6, 300.7, 100.1, 512.3, 311.7, 900.1, 311.7, 6666.8, 6078.4";
    for node_type in ["loss", "splitter"] {
        let make = || {
            let ini = drift_rig(node_type).replace("table = 0, 0, 3572.1, 1786.05, 6666.8, 4880.75", table);
            assert!(ini.contains("36.1"));
            let model = IniModelIO::read_model_string(&ini).unwrap();
            let config = ParameterMappingConfig::from_strings(vec![
                "node.thing.table_slope_4 = lin_range(g(1), 0, 1)",
                "node.thing.table_slope_2 = lin_range(g(2), 0, 1)",
            ]).unwrap();
            let mut observed = Timeseries::new_daily();
            observed.push(0, 0.0);
            OptimisationProblem::single_comparison(
                model, config, observed, "node.thing.ds_1".to_string(),
                ObjectiveFunction::OneMinusNse(NseObjective::new()),
            )
        };
        let genes = [0.37, 0.81];
        let mut fresh = make();
        let written = table_of(&fresh);
        fresh.set_params(&genes).unwrap();

        let mut parent = make();
        let mut before_resolving = parent.clone_for_worker();
        parent.resolve().unwrap();
        let mut after_resolving = parent.clone_for_worker();
        let mut rng = Rng(11);
        for _ in 0..500 {
            parent.set_params(&[rng.unit(), rng.unit()]).unwrap();
        }
        let mut after_use = parent.clone_for_worker();
        for problem in [&mut parent, &mut before_resolving, &mut after_resolving, &mut after_use] {
            for _ in 0..50 {
                problem.set_params(&[rng.unit(), rng.unit()]).unwrap();
            }
            problem.set_params(&genes).unwrap();
            assert_eq!(table_of(problem), table_of(&fresh), "{node_type}");
        }

        // Segments 0 and 1 come before the first mapped one: rows 0 to 2 are the file's.
        assert_eq!(table_of(&fresh)[..3], written[..3], "{node_type}");
        problem_runs(&mut fresh, node_type);
    }
}

fn problem_runs(problem: &mut OptimisationProblem, node_type: &str) {
    problem.model.configure().unwrap();
    problem.model.run().unwrap_or_else(|e| panic!("{node_type}: {e}"));
}

/// An address that is not a slope of the node's table stops the run before any
/// candidate, with the node's own message.
#[test]
fn the_optimiser_refuses_a_slope_the_table_does_not_have() {
    let model = IniModelIO::read_model_string(&rig("loss")).unwrap();
    let config = ParameterMappingConfig::from_strings(vec!["node.thing.table_slope_9 = lin_range(g(1), 0, 1)"]).unwrap();
    let mut observed = Timeseries::new_daily();
    observed.push(0, 0.0);
    let mut problem = OptimisationProblem::single_comparison(
        model, config, observed, "node.thing.ds_1".to_string(),
        ObjectiveFunction::OneMinusNse(NseObjective::new()),
    );
    let e = problem.resolve().unwrap_err();
    assert!(e.contains("Cannot optimise 'node.thing.table_slope_9'") && e.contains("out of range"), "{e}");
}
