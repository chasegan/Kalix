//! A GR4J node refuses parameters it cannot run with, at the start of a run,
//! and names the parameter.

use crate::io::ini_model_io::IniModelIO;
use crate::model::Model;

fn model(params: &str) -> Model {
    IniModelIO::read_model_string(&format!("\
[kalix]
start = 2020-01-01
end = 2020-01-10

[node.g]
type = gr4j
loc = 0, 0
area = 10
rain = 5
evap = 2
params = {params}

[outputs]
node.g.dsflow
")).unwrap()
}

fn run(model: &mut Model) -> Result<(), String> {
    model.configure()?;
    model.run()
}

#[test]
fn a_model_with_good_parameters_runs() {
    run(&mut model("350, 0, 90, 1.7")).unwrap();
    // A very short unit hydrograph is still a unit hydrograph.
    run(&mut model("350, -8, 90, 0.0001")).unwrap();
}

#[test]
fn a_parameter_the_model_cannot_run_with_is_refused_by_name() {
    for (params, name, problem) in [
        ("350, 0, 90, 0", "x4", "must be positive, but was 0."),
        ("350, 0, 90, -1", "x4", "must be positive, but was -1."),
        ("350, 0, 90, nan", "x4", "must be positive, but was NaN."),
        ("350, 0, 90, inf", "x4", "must be positive, but was inf."),
        ("0, 0, 90, 1.7", "x1", "must be positive, but was 0."),
        ("-5, 0, 90, 1.7", "x1", "must be positive, but was -5."),
        ("nan, 0, 90, 1.7", "x1", "must be positive, but was NaN."),
        ("350, 0, 0, 1.7", "x3", "must be positive, but was 0."),
        ("350, nan, 90, 1.7", "x2", "must be finite, but was NaN."),
        ("350, inf, 90, 1.7", "x2", "must be finite, but was inf."),
    ] {
        let error = run(&mut model(params)).expect_err(params);
        let expected = format!("Error in node 'g'. GR4J parameter {name} {problem}");
        assert!(error.contains(&expected), "params = {params}: {error}");
    }
}

/// The optimiser sets a parameter before anything has checked it.
#[test]
fn setting_a_bad_x4_does_not_panic_and_the_run_refuses_it() {
    for x4 in [0.0, -1.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let mut model = model("350, 0, 90, 1.7");
        let idx = model.get_node_idx("g").unwrap();
        model.nodes[idx].optimisable_mut().unwrap().set_param("x4", x4).unwrap();
        let error = run(&mut model).expect_err("a bad x4 runs");
        assert!(error.contains("GR4J parameter x4 must be positive"), "x4 = {x4}: {error}");

        // Set right again, the model runs.
        model.nodes[idx].optimisable_mut().unwrap().set_param("x4", 1.7).unwrap();
        run(&mut model).unwrap();
    }
}
