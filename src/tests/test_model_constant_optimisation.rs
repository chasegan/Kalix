use crate::io::csv_io::read_ts;
use crate::io::ini_model_io::IniModelIO;
use crate::numerical::opt::{DEConfig, DifferentialEvolution, ObjectiveFunction, OptimisationProblem, ParameterMappingConfig};


#[test]
// This test is intentionally ignored by default because it is very slow.
// Run it explicitly with: `cargo test -- --ignored test_model_constant_optimisation`
#[ignore]
fn test_model_constant_optimisation() {
    //Read the model
    let model_filename = "./src/tests/example_models/5/model.ini";
    println!("model_file = {}", model_filename);
    let mut m= IniModelIO::read_model_file(model_filename).unwrap();

    m.configure().expect("Configuration error");
    m.run().expect("Simulation error");

    // Configure the optimisation
    let par_map = ParameterMappingConfig::from_strings(vec![
        "const.a = lin_range(g(1), 0.0, 10.0)",
        "const.b = lin_range(g(2), 0.0, 10.0)",
    ]).unwrap();

    // Set optimisation target
    let all_data = read_ts("./src/tests/example_models/5/data.csv").unwrap();
    let observed_timeseries = all_data[0].clone();
    let target_model_output_name = "node.node2.ds_1".to_string();

    //
    use crate::numerical::opt::objectives::{ObjectiveFunction, NseObjective};
    let mut problem = OptimisationProblem::single_comparison(
        m,
        par_map,
        observed_timeseries,
        target_model_output_name,
        ObjectiveFunction::OneMinusNse(NseObjective::new()),
    );

    // Create DE optimiser
    let de_config = DEConfig {
        population_size: 50,
        termination_evaluations: 200,
        f: 0.8,
        cr: 0.9,
        seed: Some(42),
        n_threads: 1,
        progress_callback: None,
        interrupt_flag: None,
    };
    let optimiser = DifferentialEvolution::new(de_config);

    // Run optimisation
    let result = optimiser.optimise(&mut problem);

    println!("evaluations: {}", result.n_evaluations);
    println!("best_objective: {}", result.best_objective);
    print!("best_params: [");
    for px in result.best_params {
        print!("{}, ", px)
    }
    println!("]");
}

/// `[const]` follows the node that reads it, and sim.step counts up within a run.
const MODEL_WITH_RUN_CONSTANT: &str = "[kalix]
start = 2020-01-01
end = 2020-01-03

[node.a]
loc = 0, 0
type = inflow
inflow = (const.a - 1) * 2 + sim.step

[const]
a = 3

[outputs]
node.a.dsflow
";

/// A run constant is recomputed when a run starts, so a constant that changed
/// between runs, as the optimiser changes it, is seen by the next run.
#[test]
fn test_run_constant_follows_a_change_between_runs() {
    let mut model = IniModelIO::read_model_string(MODEL_WITH_RUN_CONSTANT).unwrap();
    model.configure().unwrap();
    model.run().unwrap();
    assert_eq!(model.get_output_series(None, false).unwrap()[0].values, [4.0, 5.0, 6.0]);
    model.data_cache.constants.set_value("const.a", 6.0);
    let mut copy = model.clone();
    for model in [&mut model, &mut copy] {
        model.run().unwrap();
        assert_eq!(model.get_output_series(None, false).unwrap()[0].values, [10.0, 11.0, 12.0]);
    }
}

/// The value is right as soon as the model is loaded, for a caller that steps
/// the model by hand.
#[test]
fn test_run_constant_is_right_after_loading() {
    let mut model = IniModelIO::read_model_string(MODEL_WITH_RUN_CONSTANT).unwrap();
    model.configure().unwrap();
    model.initialize_network().unwrap();
    model.data_cache.set_current_step(0);
    model.run_timestep(model.configuration.sim_start_timestamp);
    let idx = model.data_cache.get_existing_series_idx("node.a.dsflow").unwrap();
    assert_eq!(model.data_cache.series(idx).values[0], 4.0);
}
