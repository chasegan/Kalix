// Tests for a splitter whose ds_2 has no link. ds_2 and above exist only
// where they have a link (ADR-0026 §2): without one the
// splitter has no ds_2, the effluent leaves the model at the splitter, and
// dsflow is the water on ds_1. The effluent result records the flow the
// splitter takes off the main channel either way.

use crate::io::ini_model_io::IniModelIO;
use crate::model::Model;
use std::collections::HashMap;

/// river (100) -> splitter -> gauge, with the table sending 30 of the 100 down
/// the effluent. `{ds_2}` is the splitter's ds_2 line and the node below it, or nothing.
fn rig(ds_2: &str, outputs: &str) -> String {
    format!(r#"
[kalix]
start = 2020-01-01
end = 2020-01-10

[node.river]
type = inflow
loc = 0, 0
inflow = 100
ds_1 = split

[node.split]
type = splitter
loc = 0, 10
table = 0, 0, 100, 30, 200, 60
ds_1 = below
{ds_2}
[node.below]
type = gauge
loc = 0, 30

[outputs]
node.split.usflow
node.split.dsflow
node.split.ds_1
node.split.effluent
{outputs}
"#)
}

const BREAKOUT: &str = "ds_2 = breakout\n\n[node.breakout]\ntype = gauge\nloc = 10, 20\n";

fn run(ini: &str) -> Model {
    let mut model = IniModelIO::read_model_string(ini).expect("model should load");
    model.configure().expect("model should configure");
    model.run().expect("simulation should run");
    model
}

fn series(model: &mut Model, name: &str) -> Vec<f64> {
    let idx = model.data_cache.get_series_idx(name, false)
        .unwrap_or_else(|| panic!("missing series {}", name));
    model.data_cache.series[idx].values.clone()
}

fn mass_balance(model: &Model) -> HashMap<String, f64> {
    model.get_mass_balance_data().into_iter().map(|(name, _, v)| (name, v)).collect()
}

#[test]
fn test_without_ds_2_the_effluent_leaves_the_model_at_the_splitter() {
    let mut model = run(&rig("", ""));
    assert!(series(&mut model, "node.split.effluent").iter().all(|&v| v == 30.0));
    assert!(series(&mut model, "node.split.ds_1").iter().all(|&v| v == 70.0));
    assert!(series(&mut model, "node.split.dsflow").iter().all(|&v| v == 70.0), "dsflow is the sum of the outlets that exist");
    let mbal = mass_balance(&model);
    assert_eq!(mbal["split"], -30.0);
    assert_eq!(mbal["below"], -70.0);
    assert_eq!(mbal.values().sum::<f64>(), 0.0, "the model balances");
}

#[test]
fn test_with_ds_2_the_effluent_goes_down_it() {
    let mut model = run(&rig(BREAKOUT, "node.split.ds_2\nnode.breakout.usflow"));
    assert!(series(&mut model, "node.split.effluent").iter().all(|&v| v == 30.0));
    assert!(series(&mut model, "node.split.ds_2").iter().all(|&v| v == 30.0), "ds_2 and effluent are the same water");
    assert!(series(&mut model, "node.breakout.usflow").iter().all(|&v| v == 30.0));
    assert!(series(&mut model, "node.split.dsflow").iter().all(|&v| v == 100.0));
    let mbal = mass_balance(&model);
    assert_eq!(mbal["split"], 0.0);
    assert_eq!(mbal["breakout"], -30.0);
    assert_eq!(mbal.values().sum::<f64>(), 0.0, "the model balances");
}

#[test]
fn test_without_ds_2_there_is_no_ds_2_result() {
    // In [outputs] the entry records nothing
    let mut model = run(&rig("", "node.split.ds_2\nnode.split.ds_2_order"));
    for name in ["node.split.ds_2", "node.split.ds_2_order"] {
        let recorded = match model.data_cache.get_series_idx(name, false) {
            Some(idx) => !model.data_cache.series[idx].values.is_empty(),
            None => false,
        };
        assert!(!recorded, "{name} should have no result");
    }
    // In an expression it is an error when the model is configured
    let ini = rig("", "").replace("[node.below]\ntype = gauge", "[node.below]\ntype = inflow\ninflow = node.split.ds_2[-1, 0]");
    let mut model = IniModelIO::read_model_string(&ini).expect("model should load");
    let error = model.configure().expect_err("a reference to an outlet that is not there");
    assert!(error.contains("has no output 'ds_2'"), "{error}");
    assert!(error.contains("exists only where it has a link"), "the error says why: {error}");
    // A node type with no ds_2 at all gets no such advice
    let ini = rig("", "").replace("[node.below]\ntype = gauge", "[node.below]\ntype = inflow\ninflow = node.river.ds_2[-1, 0]");
    let mut model = IniModelIO::read_model_string(&ini).expect("model should load");
    let error = model.configure().expect_err("an inflow node has no ds_2");
    assert!(error.contains("has no output 'ds_2'") && !error.contains("has a link"), "{error}");
}

#[test]
fn test_the_effluent_result_can_be_read_without_ds_2() {
    let ini = rig("", "node.below.inflow").replace("[node.below]\ntype = gauge", "[node.below]\ntype = inflow\ninflow = node.split.effluent");
    let mut model = run(&ini);
    assert!(series(&mut model, "node.below.inflow").iter().all(|&v| v == 30.0));
}
