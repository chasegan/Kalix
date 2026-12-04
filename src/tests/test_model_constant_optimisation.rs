use crate::io::csv_io::read_ts;
use crate::io::ini_model_io::IniModelIO;
use crate::model::Model;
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

/// An expression subtree of constants is recomputed at every run start, so a
/// constant changed between runs, as the optimiser does, is seen by the next.
#[test]
fn test_hoisted_constant_follows_change_between_runs() {
    let ini = "[kalix]\n\
        start = 2020-01-01\n\
        end = 2020-01-03\n\
        \n\
        [const]\n\
        const.a = 3\n\
        \n\
        [node.a]\n\
        loc = 0, 0\n\
        type = inflow\n\
        inflow = (const.a - 1) * 2 + sim.step\n\
        ds_1 = sink\n\
        \n\
        [node.sink]\n\
        loc = 0, 10\n\
        type = blackhole\n\
        \n\
        [outputs]\n\
        node.a.ds_1\n";
    let mut model = IniModelIO::read_model_string(ini).expect("model should parse");
    model.configure().unwrap();
    // sim.step is not run-constant: it must still count up within each run.
    let values = |model: &Model| {
        let idx = model.data_cache.get_existing_series_idx("node.a.ds_1").unwrap();
        model.data_cache.series(idx).values[..3].to_vec()
    };
    model.run().unwrap();
    assert_eq!(values(&model), [4.0, 5.0, 6.0]);
    model.data_cache.constants.set_value("const.a", 6.0);
    model.run().unwrap();
    assert_eq!(values(&model), [10.0, 11.0, 12.0]);
}
