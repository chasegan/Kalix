//! High-level run-style entry points used by the CLI and the Python bindings.
//!
//! These wrap the `Model` lifecycle (load → configure → run → optional writes)
//! so the same code path is exercised regardless of caller. CLI-only concerns
//! (profiling, mass-balance verification) stay in `bin/kalix.rs`.

use crate::io::ini_model_io::IniModelIO;

/// Outcome of a non-interactive optimisation run.
///
/// Mirrors the information the CLI prints to the terminal, packaged for
/// programmatic callers (e.g. the Python bindings). Holds no model state —
/// `optimised_model_ini` is the tuned model serialised back to an INI string,
/// so callers can re-load it without a stateful handle.
pub struct OptimisationOutcome {
    /// Best objective value found (lower is better).
    pub best_objective: f64,
    /// Total number of function evaluations performed.
    pub n_evaluations: usize,
    /// Whether the optimiser terminated successfully.
    pub success: bool,
    /// Termination message from the optimiser.
    pub message: String,
    /// Optimised parameters as (target, physical value) pairs, in config order.
    /// Targets look like `node.<name>.<param>` or `const.<constant>`.
    pub parameters: Vec<(String, f64)>,
    /// Parameters set by the optimised ratios, as (address, value) pairs,
    /// e.g. Sacramento's sarva from sarvaonpctim. Not targets.
    pub parameters_from_ratios: Vec<(String, f64)>,
    /// The optimised model serialised to an INI string (lossless round-trip).
    pub optimised_model_ini: String,
}

/// Load a model from an INI file, run it, and write optional outputs.
///
/// Both output paths are optional — callers may pass `None` to skip a given
/// output (useful e.g. for benchmarking the run on its own). Returns `Err`
/// on any failure in load / configure / run / write.
///
/// With `stream_steps`, the results are written to `output_path` every
/// `stream_steps` steps as the run goes, and released from memory. The file must be a
/// Pixie file. The results are the same as without it.
pub fn simulate_from_file(
    model_path: &str,
    output_path: Option<&str>,
    mass_balance_path: Option<&str>,
    stream_steps: Option<usize>,
) -> Result<(), String> {
    // This boundary keeps a `Result<_, String>` signature, so the typed
    // KalixIoError is flattened explicitly here -- there is deliberately no
    // `From<KalixIoError> for String` to do it implicitly.
    // An output name that cannot be written is refused before the run, not after it.
    if let Some(p) = output_path {
        crate::model::Model::check_output_name(p)?;
    }
    // So is a request to stream that cannot be met.
    match (stream_steps, output_path) {
        (Some(steps), Some(p)) => crate::model::Model::check_stream_request(p, steps)?,
        (Some(_), None) => return Err(STREAMING_NEEDS_AN_OUTPUT_FILE.to_string()),
        (None, _) => {}
    }
    let mut m = IniModelIO::read_model_file(model_path).map_err(|e| e.to_string())?;
    if let (Some(steps), Some(p)) = (stream_steps, output_path) {
        m.stream_results_to(p, steps)?;
    }
    m.configure()?;
    m.run()?;
    // A run that streamed its results has already written them.
    if let (Some(p), None) = (output_path, stream_steps) {
        m.write_outputs(p)?;
    }
    if let Some(p) = mass_balance_path {
        let report = m.generate_mass_balance_report();
        std::fs::write(p, report).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// What a caller is told when it asks for results to be streamed and names
/// no file to stream them to.
pub const STREAMING_NEEDS_AN_OUTPUT_FILE: &str =
    "Results are streamed to the output file, and none was given. Name a Pixie file to write";

/// Load an optimisation config, run the calibration, and return the outcome.
///
/// The non-interactive core of the `kalix optimise` CLI subcommand: the same
/// load → build problem → optimise → apply-best path, minus the terminal plot
/// and profiling. Used by the Python bindings (and available to any in-process
/// caller).
///
/// Paths inside the config (`model_file`, each term's `observed_file`) are
/// resolved relative to the current working directory, exactly as the CLI does.
///
/// # Arguments
/// * `config_path` - Path to the optimisation config `.ini`.
/// * `model_path` - Optional model `.ini` path; overrides `model_file` in the
///   config when given (mirrors the CLI's positional `[model_file]`).
/// * `save_model_path` - Optional path to write the optimised model `.ini`
///   (mirrors the CLI's `-s/--save-model`).
/// * `progress_callback` - Optional callback invoked once per generation with
///   the current [`OptimizationProgress`]. Pass `None` for a silent run.
///
/// If the config specifies an `output_file`, a results summary is written there
/// too — same as the CLI.
pub fn optimise_from_file(
    config_path: &str,
    model_path: Option<&str>,
    save_model_path: Option<&str>,
    progress_callback: Option<Box<dyn Fn(&crate::numerical::opt::optimizer_trait::OptimizationProgress) + Send + Sync>>,
) -> Result<OptimisationOutcome, String> {
    use crate::numerical::opt::{OptimisationConfig, OptimisationProblem, Optimisable, create_optimizer_with_callback};
    use crate::numerical::opt::optimisation::ComparisonPair;
    use crate::io::optimisation_config_io::load_observed_for_term;
    use crate::functions::parse_function;

    // Load optimisation configuration.
    let config = OptimisationConfig::from_file(config_path)?;

    // Resolve the model file: explicit override wins, else the config's value.
    let model_file_path = match model_path {
        Some(p) => p,
        None => config.model_file.as_deref().ok_or_else(|| {
            "model_file must be specified either as an argument or in the optimisation config"
                .to_string()
        })?,
    };

    let mut model = IniModelIO::read_model_file(model_file_path).map_err(|e| e.to_string())?;
    model.validate_model_structure().map_err(|e| format!("Failed to validate model: {}", e))?;

    // Build comparison pairs from terms (load each observed series).
    let mut comparisons: Vec<ComparisonPair> = Vec::with_capacity(config.terms.len());
    for term in &config.terms {
        let observed = load_observed_for_term(&term.observed_file, &term.observed_series)
            .map_err(|e| format!("Failed to load observed data for term '{}': {}", term.name, e))?;
        comparisons.push(ComparisonPair {
            name: term.name.clone(),
            observed: observed.timeseries,
            simulated_series_name: term.simulated_series.clone(),
            statistic: term.statistic.clone(),
        });
    }

    // Parse the composite objective expression.
    let expression = parse_function(&config.objective_expression).map_err(|e| {
        format!("Failed to parse objective_expression '{}': {}", config.objective_expression, e)
    })?;

    let mut problem = OptimisationProblem::new(
        model,
        config.parameter_config.clone(),
        comparisons,
        expression,
    );

    // Fail on a bad parameter address before any candidate runs.
    problem.resolve()?;

    // Run the optimisation, wiring up the caller's progress callback (if any).
    let optimiser = create_optimizer_with_callback(&config, progress_callback)
        .map_err(|e| e.to_string())?;
    let result = optimiser.optimize(&mut problem, None);

    // With no candidate that could run there is no optimised model. That is
    // a failure of the call, not a result: the best genes are only the first
    // candidate tried, and the model they give cannot run.
    if !result.found_a_model_that_runs() {
        return Err(format!("{} No candidate could be run, so there is no optimised model.", result.message));
    }

    // Physical parameter values for the best genes.
    let parameters = problem.config.evaluate(&result.best_params);

    // Apply best parameters so the model is in its optimal state before saving.
    problem.set_params(&result.best_params)
        .map_err(|e| format!("Failed to apply best parameters: {}", e))?;
    let parameters_from_ratios = problem.params_from_ratios();

    let optimised_model_ini = IniModelIO::model_to_string(&problem.model);

    // Optionally write the optimised model to disk.
    if let Some(path) = save_model_path {
        std::fs::write(path, &optimised_model_ini)
            .map_err(|e| format!("Failed to write optimised model to '{}': {}", path, e))?;
    }

    // Optionally write the results-summary file requested by the config.
    if let Some(output_path) = &config.output_file {
        use std::fmt::Write as _;
        let mut output = String::new();
        writeln!(&mut output, "=== Kalix Optimisation Results ===").unwrap();
        writeln!(&mut output, "Configuration file: {}", config_path).unwrap();
        writeln!(&mut output, "Model file: {}", model_file_path).unwrap();
        writeln!(&mut output, "Terms:").unwrap();
        for term in &config.terms {
            writeln!(&mut output, "  {}: {} over (sim '{}', obs '{}')",
                term.name, term.statistic.name(),
                term.simulated_series, term.observed_file).unwrap();
        }
        writeln!(&mut output, "Objective expression: {}", config.objective_expression).unwrap();
        writeln!(&mut output, "Algorithm: {}", config.algorithm.name()).unwrap();
        writeln!(&mut output, "Population size: {}", config.algorithm.population_size()).unwrap();
        writeln!(&mut output, "Best objective value: {:.6}", result.best_objective).unwrap();
        writeln!(&mut output, "Function evaluations: {}\n", result.n_evaluations).unwrap();
        writeln!(&mut output, "Optimized Parameters:").unwrap();
        for (target, value) in &parameters {
            writeln!(&mut output, "  {} = {:.6}", target, value).unwrap();
        }
        if !parameters_from_ratios.is_empty() {
            writeln!(&mut output, "\nParameters set by ratios (not [parameters] targets):").unwrap();
            for (address, value) in &parameters_from_ratios {
                writeln!(&mut output, "  {} = {:.6}", address, value).unwrap();
            }
        }
        std::fs::write(output_path, output)
            .map_err(|e| format!("Failed to write results to '{}': {}", output_path, e))?;
    }

    Ok(OptimisationOutcome {
        best_objective: result.best_objective,
        n_evaluations: result.n_evaluations,
        success: result.success,
        message: result.message,
        parameters,
        parameters_from_ratios,
        optimised_model_ini,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The hourly example model run to a Pixie file reads back with the values
    /// the same run writes as CSV.
    #[test]
    fn a_run_written_as_pixie_reads_back_as_its_csv_does() {
        let model = "./src/tests/example_models/hourly_test/hourly.ini";
        let dir = std::env::temp_dir().join(format!("kalix_run_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let pxy = dir.join("out.pxy").display().to_string();
        let csv = dir.join("out.csv").display().to_string();

        simulate_from_file(model, Some(&pxy), None, None).expect("run to .pxy");
        simulate_from_file(model, Some(&csv), None, None).expect("run to .csv");

        let from_pxy = crate::io::pixie::read_all_series(&pxy).unwrap();
        let from_csv = crate::io::csv_io::read_ts(&csv).unwrap();
        assert!(!from_pxy.is_empty());
        assert_eq!(from_pxy.len(), from_csv.len());
        for (a, b) in from_pxy.iter().zip(&from_csv) {
            assert_eq!((&a.name, a.step_size, a.start_timestamp), (&b.name, b.step_size, b.start_timestamp));
            assert_eq!(a.values, b.values);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A run that streams its results writes the file a whole run writes, by
    /// its values, and its mass balance report is the same.
    #[test]
    fn a_streamed_run_writes_the_values_of_a_whole_run() {
        let model = "./src/tests/example_models/hourly_test/hourly.ini";
        let dir = std::env::temp_dir().join(format!("kalix_run_streamed_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = |name: &str| dir.join(name).display().to_string();

        simulate_from_file(model, Some(&path("whole.pxy")), Some(&path("whole.txt")), None).expect("whole run");
        simulate_from_file(model, Some(&path("streamed.pxy")), Some(&path("streamed.txt")), Some(2)).expect("streamed run");

        let whole = crate::io::pixie::read_all_series(&path("whole.pxy")).unwrap();
        let streamed = crate::io::pixie::read_all_series(&path("streamed.pxy")).unwrap();
        assert!(!whole.is_empty() && whole[0].values.len() > 4, "the run is longer than two writes");
        assert_eq!(whole.len(), streamed.len());
        for (a, b) in whole.iter().zip(&streamed) {
            assert_eq!((&a.name, a.step_size, a.start_timestamp), (&b.name, b.step_size, b.start_timestamp));
            assert_eq!(a.values.len(), b.values.len());
            assert!(a.values.iter().zip(&b.values).all(|(x, y)| x.to_bits() == y.to_bits()), "{}", a.name);
        }
        assert_eq!(std::fs::read(path("whole.txt")).unwrap(), std::fs::read(path("streamed.txt")).unwrap());
        // The values are the same and the files are not: a streamed file has
        // a chunk for each write, and this run has more than one.
        assert_ne!(std::fs::read(path("whole.pxy")).unwrap(), std::fs::read(path("streamed.pxy")).unwrap());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Streaming is refused before the run when there is no file to stream
    /// to, or the file is not a Pixie file.
    #[test]
    fn streaming_needs_a_pixie_file_to_stream_to() {
        let model = "./src/tests/example_models/hourly_test/hourly.ini";
        assert_eq!(simulate_from_file(model, None, None, Some(5)).unwrap_err(), STREAMING_NEEDS_AN_OUTPUT_FILE);
        let csv = std::env::temp_dir().join(format!("kalix_run_streamed_{}.csv", std::process::id()));
        let csv = csv.display().to_string();
        // The refusal comes before the model is loaded, so it is the same
        // for a model that does not exist.
        assert!(simulate_from_file("./no/such/model.ini", Some(&csv), None, Some(5)).unwrap_err()
            .starts_with("Results are streamed to a Pixie file"));
        assert_eq!(simulate_from_file(model, Some(&csv), None, Some(5)).unwrap_err(), format!(
            "Results are streamed to a Pixie file, and '{csv}' is not named as one. \
             Give the output a name that ends in .pxy"));
        assert!(std::fs::metadata(&csv).is_err(), "nothing was written");
    }

    /// An old Pixie name is refused before the model is loaded, so a run is
    /// never lost to it. The model here does not exist, and the name is still
    /// what the error is about.
    #[test]
    fn an_output_name_that_cannot_be_written_is_refused_before_the_run() {
        for name in ["results.pxt", "results.pxb", "RESULTS.PXB"] {
            let error = simulate_from_file("./no/such/model.ini", Some(name), None, None).unwrap_err();
            assert!(error.contains("no longer writes") && error.contains(".pxy"), "{error}");
            assert!(std::fs::metadata(name).is_err(), "nothing was written");
        }
        assert!(crate::model::Model::check_output_name("results.pxy").is_ok());
        assert!(crate::model::Model::check_output_name("results.anything").is_ok());
    }
}
