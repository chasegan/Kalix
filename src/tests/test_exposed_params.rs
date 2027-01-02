//! Exposed parameters are listed, read and set by address (src/exposed_params.rs).

use crate::exposed_params::{self, ExposedParamError};
use crate::io::ini_model_io::IniModelIO;
use crate::model::Model;

const MODEL: &str = "\
[kalix]
start = 2000-01-01T00:00:00
end = 2000-03-31T00:00:00

[const]
rain = 6.5
unused = 1

[node.G]
type = gr4j
loc = 0, 0
area = 30
rain = const.rain
evap = 3
params = 350, 0.5, 90, 1.7   # as calibrated
ds_1 = sac

[node.sac]
type = sacramento
loc = 10, 0
area = 80
rain = const.rain
evap = 3
params = 0.01, 40.0, 23.0, 0.009,
         0.043, 130.0, 0.01, 0.063,
         1.0, 0.01, 0.0, 0.0,
         40.0, 0.245, 50.0, 40.0,
         0.1

[outputs]
node.G.ds_1
node.sac.ds_1
";

fn model() -> Model {
    IniModelIO::read_model_string(MODEL).unwrap()
}

/// The sum of an output series after a run, as a fingerprint of the results.
fn run_and_sum(model: &mut Model, series: &str) -> f64 {
    model.configure().unwrap();
    model.run().unwrap();
    let idx = model.data_cache.get_existing_series_idx(series).unwrap();
    model.data_cache.series(idx).values.iter().sum()
}

#[test]
fn the_list_gives_constants_then_each_node_in_file_order() {
    let addresses = exposed_params::list(&model());
    assert_eq!(&addresses[..2], ["const.rain", "const.unused"]);
    // A node is listed by the name the model holds, which is lowercase.
    assert_eq!(&addresses[2..6], ["node.g.x1", "node.g.x2", "node.g.x3", "node.g.x4"]);
    assert!(addresses.contains(&"node.sac.sarvaonpctim".to_string()), "{addresses:?}");
    // A ratio is offered in place of the numerator it sets.
    assert!(!addresses.contains(&"node.sac.sarva".to_string()), "{addresses:?}");
}

#[test]
fn every_listed_address_reads_back() {
    let model = model();
    for address in exposed_params::list(&model) {
        exposed_params::get(&model, &address).unwrap_or_else(|e| panic!("{address}: {e}"));
    }
}

#[test]
fn get_reads_what_the_model_holds_in_any_case() {
    let model = model();
    assert_eq!(exposed_params::get(&model, "node.G.x1").unwrap(), 350.0);
    assert_eq!(exposed_params::get(&model, "NODE.g.X1").unwrap(), 350.0);
    assert_eq!(exposed_params::get(&model, "const.rain").unwrap(), 6.5);
    // Accepted, though the list leaves it out.
    assert!(exposed_params::get(&model, "node.sac.sarva").is_ok());
}

#[test]
fn set_changes_the_value_and_the_results() {
    let mut model = model();
    let before = run_and_sum(&mut model, "node.g.ds_1");

    exposed_params::set(&mut model, &[("node.G.x1", 120.0), ("const.rain", 9.0)]).unwrap();
    assert_eq!(exposed_params::get(&model, "node.G.x1").unwrap(), 120.0);
    assert_eq!(exposed_params::get(&model, "const.rain").unwrap(), 9.0);

    let after = run_and_sum(&mut model, "node.g.ds_1");
    assert_ne!(before, after);
}

/// Setting in place and running gives the results of a model that was loaded
/// with those values in its file.
#[test]
fn a_set_model_runs_as_the_same_model_loaded_from_text() {
    let mut set_in_place = model();
    exposed_params::set(&mut set_in_place, &[
        ("node.G.x1", 123.456789012345),
        ("node.G.x4", 2.25),
        ("const.rain", 7.125),
        ("node.sac.uztwm", 61.0),
    ]).unwrap();
    let text = IniModelIO::model_to_string(&set_in_place);
    let mut loaded = IniModelIO::read_model_string(&text).unwrap();

    for series in ["node.g.ds_1", "node.sac.ds_1"] {
        assert_eq!(run_and_sum(&mut set_in_place, series), run_and_sum(&mut loaded, series), "{series}");
    }
}

#[test]
fn a_ratio_is_worked_out_from_the_denominator_set_with_it() {
    // The ratio is written first and the denominator second. The ratio is
    // still applied last.
    let mut model = model();
    exposed_params::set(&mut model, &[("node.sac.sarvaonpctim", 0.5), ("node.sac.pctim", 0.08)]).unwrap();
    assert_eq!(exposed_params::get(&model, "node.sac.pctim").unwrap(), 0.08);
    assert!((exposed_params::get(&model, "node.sac.sarva").unwrap() - 0.04).abs() < 1e-15);
}

#[test]
fn a_ratio_set_alone_uses_the_denominator_the_model_holds() {
    let mut model = model();
    let pctim = exposed_params::get(&model, "node.sac.pctim").unwrap();
    exposed_params::set(&mut model, &[("node.sac.sarvaonpctim", 0.25)]).unwrap();
    assert_eq!(exposed_params::get(&model, "node.sac.pctim").unwrap(), pctim);
    assert!((exposed_params::get(&model, "node.sac.sarva").unwrap() - 0.25 * pctim).abs() < 1e-15);
}

#[test]
fn a_ratio_over_zero_reads_as_nan_and_is_refused_alone() {
    let mut model = model();
    exposed_params::set(&mut model, &[("node.sac.pctim", 0.0)]).unwrap();
    assert!(exposed_params::get(&model, "node.sac.sarvaonpctim").unwrap().is_nan());

    let error = exposed_params::set(&mut model, &[("node.sac.sarvaonpctim", 0.5)]).unwrap_err();
    assert!(matches!(error, ExposedParamError::UndefinedRatio { .. }), "{error}");
    // Set with its denominator, it is defined again.
    exposed_params::set(&mut model, &[("node.sac.sarvaonpctim", 0.5), ("node.sac.pctim", 0.02)]).unwrap();
    assert!((exposed_params::get(&model, "node.sac.sarva").unwrap() - 0.01).abs() < 1e-15);
}

#[test]
fn a_refused_set_changes_nothing() {
    let mut model = model();
    let cases: Vec<(Vec<(&str, f64)>, fn(&ExposedParamError) -> bool)> = vec![
        (vec![("node.G.x1", 1.0), ("node.nobody.x1", 1.0)], |e| matches!(e, ExposedParamError::NodeNotFound { .. })),
        (vec![("node.G.x1", 1.0), ("node.G.x9", 1.0)], |e| matches!(e, ExposedParamError::NotExposed { .. })),
        (vec![("node.G.x1", 1.0), ("const.typo", 1.0)], |e| matches!(e, ExposedParamError::UnknownConstant { .. })),
        (vec![("node.G.x1", 1.0), ("kalix.start", 1.0)], |e| matches!(e, ExposedParamError::InvalidAddress { .. })),
        (vec![("node.G.x1", 1.0), ("node.g.X1", 2.0)], |e| matches!(e, ExposedParamError::Duplicate { .. })),
        (vec![("node.G.x1", 1.0), ("node.sac.sarvaonpctim", 0.5), ("node.sac.sarva", 0.01)],
            |e| matches!(e, ExposedParamError::Clash { .. })),
    ];
    for (values, expected) in cases {
        let error = exposed_params::set(&mut model, &values).unwrap_err();
        assert!(expected(&error), "{values:?} gave {error}");
        assert_eq!(exposed_params::get(&model, "node.G.x1").unwrap(), 350.0, "{values:?}");
    }
    // A refused constant is not added to the model either.
    assert!(!exposed_params::list(&model).contains(&"const.typo".to_string()));
    assert!(!IniModelIO::model_to_string(&model).contains("typo"));
}

/// A property is read from the model's state, as its text is, and a patch
/// is applied to the model as it is now.
#[test]
fn properties_and_patches_follow_a_set() {
    use crate::io::model_patch::patch_merge;
    use crate::io::model_query::get_property;

    let mut model = model();
    assert_eq!(get_property(&model, "node.g", "params").unwrap(), "350, 0.5, 90, 1.7");

    exposed_params::set(&mut model, &[("node.G.x1", 120.0), ("const.rain", 9.0)]).unwrap();
    assert_eq!(get_property(&model, "node.g", "params").unwrap(), "120, 0.5, 90, 1.7");
    assert_eq!(get_property(&model, "const", "rain").unwrap(), "9");
    // An untouched section reads as written.
    assert!(get_property(&model, "node.sac", "params").unwrap().starts_with("0.01, 40.0, 23.0, 0.009,"));

    let patched = patch_merge(&model, "[node.g]\narea = 55\n").unwrap();
    assert_eq!(exposed_params::get(&patched, "node.g.x1").unwrap(), 120.0);
    assert_eq!(exposed_params::get(&patched, "const.rain").unwrap(), 9.0);
}

/// The model's text comes from its state.
#[test]
fn the_models_text_follows_a_set() {
    let mut model = model();
    assert_eq!(model.get_ini_string().unwrap(), MODEL);
    assert_eq!(IniModelIO::model_to_string(&model), MODEL);

    exposed_params::set(&mut model, &[("node.G.x1", 120.0)]).unwrap();
    let text = model.get_ini_string().unwrap();
    assert!(text.contains("params = 120, 0.5, 90, 1.7"), "{text}");
    assert_eq!(text, IniModelIO::model_to_string(&model));
}
