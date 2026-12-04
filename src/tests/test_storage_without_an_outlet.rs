// Tests for a storage that forces a release through an outlet with no link.
// ds_2 and above exist only where the model file defines them (ADR-0026 §2):
// without the line the storage has no such outlet, the release leaves the
// model at the storage, and dsflow does not count it. The force_release
// result records what the modeller wrote either way.

use crate::io::ini_model_io::IniModelIO;
use crate::model::Model;
use std::collections::HashMap;

/// river (100) -> dam -> gauge, with a forced release of 7 through ds_3.
/// `{ds_3}` is the dam's ds_3 line and the node below it, or nothing.
fn rig(ds_3: &str, outputs: &str) -> String {
    format!(r#"
[kalix]
start = 2020-01-01
end = 2020-01-10

[node.river]
type = inflow
loc = 0, 0
inflow = 100
ds_1 = dam

[node.dam]
type = storage
loc = 0, 10
initial_volume = 1000
dimensions = Level [m], Volume [ML], Area [km2], Spill [ML],
             0, 0, 0, 0,
             5000, 5000, 0, 0,
             5001, 5001, 0, 1,
ds_3_force_release = 7
ds_1 = below
{ds_3}
[node.below]
type = gauge
loc = 0, 30

[outputs]
node.dam.volume
node.dam.dsflow
node.dam.ds_1
node.dam.ds_3_force_release
{outputs}
"#)
}

const PIPE: &str = "ds_3 = pipe\n\n[node.pipe]\ntype = gauge\nloc = 10, 20\n";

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
fn test_without_the_outlet_a_forced_release_leaves_the_model_at_the_storage() {
    let mut model = run(&rig("", "node.dam.ds_3"));
    assert_eq!(series(&mut model, "node.dam.volume")[..2], [1093.0, 1186.0], "the release still leaves the storage");
    assert!(series(&mut model, "node.dam.ds_3_force_release").iter().all(|&v| v == 7.0), "recorded as written");
    assert!(series(&mut model, "node.dam.dsflow").iter().all(|&v| v == 0.0), "dsflow is the sum of the outlets that exist");
    let recorded = match model.data_cache.get_series_idx("node.dam.ds_3", false) {
        Some(idx) => !model.data_cache.series[idx].values.is_empty(),
        None => false,
    };
    assert!(!recorded, "an outlet with no link has no result");
    let mbal = mass_balance(&model);
    assert_eq!(mbal["dam"], -100.0, "nothing leaves by a link");
    assert_eq!(mbal.values().sum::<f64>(), 0.0, "the model balances");
}

#[test]
fn test_with_the_outlet_a_forced_release_goes_down_it() {
    // The storage works a release out from its change in volume, so it is the 7 to
    // rounding and not exactly
    let near = |v: f64, x: f64| (v - x).abs() < 1e-9;
    let mut model = run(&rig(PIPE, "node.dam.ds_3\nnode.pipe.usflow"));
    assert!(series(&mut model, "node.dam.volume")[..2].iter().zip([1093.0, 1186.0]).all(|(&v, x)| near(v, x)));
    assert!(series(&mut model, "node.dam.ds_3").iter().all(|&v| near(v, 7.0)));
    assert!(series(&mut model, "node.pipe.usflow").iter().all(|&v| near(v, 7.0)));
    assert!(series(&mut model, "node.dam.dsflow").iter().all(|&v| near(v, 7.0)));
    let mbal = mass_balance(&model);
    assert!(near(mbal["dam"], -93.0));
    assert!(near(mbal["pipe"], -7.0));
    assert!(mbal.values().sum::<f64>().abs() < 1e-9, "the model balances");
}
