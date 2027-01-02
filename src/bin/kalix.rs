use clap::{CommandFactory, Parser, Subcommand, ValueEnum};
use kalix::io::ini_model_io::IniModelIO;
use kalix::misc::configuration::SaveMethod;
use kalix::perf::benchmarks;
use kalix::misc::cli_helpers::describe_cli_api;
use kalix::misc::simulation_context::install_simulation_panic_hook;
use kalix::apis::stdio::handlers::run_stdio_session;
use std::fs;
use std::io::{self, Read, Write};
use std::thread;
use std::time::{Duration, Instant};


#[derive(Parser)]
#[command(name = "kalix")]
#[command(about = "A command line interface for the Kalix hydrological modeling system")]
#[command(version = env!("KALIX_VERSION"))]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Open an interactive session over STDIO
    NewSession {
        /// The session uid, in place of a generated one: 12 characters from
        /// A-Z, a-z, 0-9, '-' and '_'
        // A uid may start with '-', as one in 64 generated uids does.
        #[arg(long, allow_hyphen_values = true)]
        uid: Option<String>,
    },
    /// Run performance tests
    Test {
        //#[clap(subcommand)]
        #[arg(long)]
        sim_duration_seconds: Option<i32>,
        //#[clap(subcommand)]
        #[arg(long)]
        new_session: Option<i32>,
    },
    /// Return API spec as JSON on STDOUT
    GetAPI,
    /// Run a simulation
    #[command(visible_alias = "sim")]
    Simulate {
        /// Path to the model file
        model_file: String,
        /// Path to the output file
        #[arg(short, long)]
        output_file: Option<String>,
        /// Mass balance
        #[arg(short, long)]
        mass_balance: Option<String>,
        /// Verify mass balance
        #[arg(short, long)]
        verify_mass_balance: Option<String>,
        /// Report execution time profile
        #[arg(short = 'p', long)]
        profile: bool,
        /// Write results to the output file every N steps and release them
        /// from memory. The output file must be a Pixie file (.pxy)
        #[arg(long, value_name = "N", requires = "output_file")]
        stream_steps: Option<usize>,
    },
    /// Run parameter optimisation
    #[command(visible_alias = "opt", alias = "optimize")]
    Optimise {
        /// Path to the optimisation configuration file (.ini)
        config_file: String,
        /// Path to the model file (.ini). Overrides model_file in config if specified
        model_file: Option<String>,
        /// Path to save the optimised model file (.ini)
        #[arg(short = 's', long = "save-model")]
        save_model: Option<String>,
        /// Suppress terminal output and plotting
        #[arg(short = 'q', long = "quiet")]
        quiet: bool,
        /// Report frequency (plot updates every N evaluations)
        #[arg(short = 'r', long = "report-frequency", default_value = "20")]
        report_frequency: usize,
        /// Report execution time profile
        #[arg(short = 'p', long)]
        profile: bool,
    },
    /// Load a model and save it back out, without simulating.
    ///
    /// Used to exercise the save/round-trip path in isolation, e.g. to verify
    /// that a canonical save reproduces a model that reloads and simulates
    /// identically to the source.
    ///
    /// How to save is the caller's choice, not the model's: --save-method selects
    /// it, and a model file has no say (and no record) either way.
    // (No alias: the derived name is already `resave`, and clap's debug-build
    // asserts panic on a self-duplicating alias — every debug `kalix` run died
    // on it, discovered when smoke-testing `convert`.)
    Resave {
        /// Path to the model file to load
        model_file: String,
        /// Path to write the resaved model file
        #[arg(required_unless_present = "in_place")]
        output_file: Option<String>,
        /// Overwrite the model file with the resaved model
        #[arg(long = "in-place", conflicts_with = "output_file")]
        in_place: bool,
        /// How to write the output
        #[arg(long = "save-method", value_enum, ignore_case = true, default_value = "standard")]
        save_method: SaveMethodArg,
    },
    /// Convert a timeseries file between formats (csv, csv.zip, csv.gz and pixie)
    ///
    /// Formats are chosen by extension: .csv for date-indexed CSV, .csv.zip
    /// for the same CSV zip-compressed (one file per archive, as pandas
    /// reads and writes), .csv.gz for the same CSV gzip-compressed, and
    /// .pxy for Pixie.
    ///
    /// The input may also be an old Pixie pair (.pxt and .pxb), named by
    /// either file. The old pair cannot be written.
    ///
    /// Example: kalix convert flows.csv flows.pxy
    Convert {
        /// Path to the input file (.csv, .csv.zip, .csv.gz, .pxy, or an old .pxt or .pxb)
        input_file: String,
        /// Path to the output file (.csv, .csv.zip, .csv.gz or .pxy)
        output_file: String,
        /// Codec for a .pxy output: raw, px1 or lz4s. The default is lz4s
        #[arg(long = "codec")]
        codec: Option<String>,
    },
    /// List the series in a Pixie file (.pxy)
    ///
    /// Prints one line per series: its number, the number of values, the first
    /// and last timestamps, the codec, the bytes stored and the name.
    ///
    /// Example: kalix list flows.pxy
    List {
        /// Path to the Pixie file
        file: String,
    },
}

/// The save methods a caller may select on the command line.
///
/// Mirrors `SaveMethod`, kept CLI-side so the engine's `Configuration` never has
/// to know that clap exists.
#[derive(Copy, Clone, Debug, ValueEnum)]
enum SaveMethodArg {
    /// Rewrite only the sections that changed; preserve original formatting elsewhere
    Standard,
    /// Rewrite every section in canonical form
    Canonical,
}

impl From<SaveMethodArg> for SaveMethod {
    fn from(arg: SaveMethodArg) -> Self {
        match arg {
            SaveMethodArg::Standard => SaveMethod::Standard,
            SaveMethodArg::Canonical => SaveMethod::Canonical,
        }
    }
}

fn main() {
    install_simulation_panic_hook();
    let cli = Cli::parse();

    match cli.command {
        Commands::NewSession { uid } => {
            if let Err(e) = run_stdio_session(uid.as_deref()) {
                eprintln!("Session error: {}", e);
                std::process::exit(1);
            }
        }
        Commands::Test { sim_duration_seconds, new_session } => {
            if let Some(_) = new_session {
                println!("KALIX_SESSION_READY");

                let mut buffer=String::new();
                while buffer.trim().is_empty() {
                    io::stdin().read_to_string(&mut buffer).expect("Something went wrong reading stdin");
                    println!("Input was: {}", &buffer);
                }
                println!("KALIX_SESSION_ENDING");
            }
            match sim_duration_seconds {
                Some(sim_duration) => {
                    let total_steps = 100; // 100 steps for 0% to 100%
                    let step_duration = Duration::from_millis((sim_duration * 1000 / total_steps) as u64);
                    
                    println!("Running simulation for {} seconds...", sim_duration);
                    
                    for i in 0..=total_steps {
                        print!("\rProgress: {}%", i);
                        io::stdout().flush().unwrap(); // Force output to appear immediately
                        
                        if i < total_steps {
                            thread::sleep(step_duration);
                        }
                    }
                    
                    println!(); // New line after completion
                    println!("Simulation completed!");
                    thread::sleep(step_duration);
                },
                None => {
                    println!("Running performance tests...");
                    benchmarks::bench1();
                    println!("Performance tests completed!");
                }
            }
        }
        Commands::Simulate { model_file, output_file,
            mass_balance, verify_mass_balance, profile, stream_steps } => {

            // An output name that cannot be written is refused before the
            // run, not after it.
            if let Some(Err(s)) = output_file.as_deref().map(kalix::model::Model::check_output_name) {
                eprintln!("Error: {}", s);
                std::process::exit(1);
            }

            // So is a request to stream that cannot be met.
            if let (Some(steps), Some(f)) = (stream_steps, output_file.as_deref()) {
                if let Err(s) = kalix::model::Model::check_stream_request(f, steps) {
                    eprintln!("Error: {}", s);
                    std::process::exit(1);
                }
            }

            let total_start = Instant::now();

            // Load + configure
            let load_start = Instant::now();
            println!("Loading model file: {}", model_file);
            let mut m = match IniModelIO::read_model_file(model_file.as_str()) {
                Ok(model) => model,
                Err(s) => {
                    eprintln!("Error: {}", s);
                    std::process::exit(1);
                }
            };

            // Results that are streamed go to the output file as the run
            // goes. This is set before the model is configured, which is
            // when it learns how many steps to hold.
            if let (Some(steps), Some(f)) = (stream_steps, output_file.as_deref()) {
                if let Err(e) = m.stream_results_to(f, steps) {
                    eprintln!("Error: {}", e);
                    std::process::exit(1);
                }
            }

            println!("Running simulation...");
            if let Err(e) = m.configure() {
                eprintln!("Error: {}", e);
                std::process::exit(1);
            }
            let load_time = load_start.elapsed();

            // Run
            let sim_start = Instant::now();
            if let Err(e) = m.run() {
                eprintln!("Error: {}", e);
                std::process::exit(1);
            }
            let sim_time = sim_start.elapsed();

            // Output file
            let output_start = Instant::now();
            match output_file {
                // A run that streamed its results has already written them.
                Some(_) if stream_steps.is_some() => {}
                Some(f) => {
                    // A run whose output was not written has failed: say so
                    // and exit non-zero, so a script cannot take it for done.
                    if let Err(s) = m.write_outputs(f.as_str()) {
                        eprintln!("Error: {}", s);
                        std::process::exit(1);
                    }
                }
                None => {} // TODO: do we want to look at defaulting to some output here?
            }

            // Mass balance reporting and verification
            let mut mb_report = String::new();
            match mass_balance {
                Some(f) => {
                    mb_report = m.generate_mass_balance_report();
                    if let Err(s) = fs::write(&f, &mb_report) {
                        eprintln!("Error: Could not write file {}: {}", f, s);
                        std::process::exit(1);
                    }
                }
                None => {}
            }
            match verify_mass_balance {
                Some(f) => {
                    match fs::read_to_string(&f) {
                        Ok(mb_verification) => {

                            // Generate the mass balance report for the current model if we haven't already.
                            if mb_report.is_empty() {
                                mb_report = m.generate_mass_balance_report();
                            }

                            // Compare lines ignoring case and order, each under its node type:
                            // node names are stored lowercase, which can reorder a report saved
                            // from names written with capitals. The TOTAL is not compared: it is
                            // the sum of the node values, so with matching node lines it can
                            // differ only by summation order.
                            let parse = |s: &str| {
                                let (mut lines, mut heading) = (Vec::new(), String::new());
                                for line in s.lines().map(|l| l.trim().to_ascii_lowercase()).filter(|l| !l.is_empty()) {
                                    if line.starts_with("total =") {
                                        continue;
                                    }
                                    if line.ends_with(" nodes") {
                                        heading = line.clone();
                                    }
                                    lines.push(format!("{heading}|{line}"));
                                }
                                lines.sort();
                                lines
                            };
                            let red = "\x1b[31m";
                            let green = "\x1b[32m";
                            let reset = "\x1b[0m";
                            if parse(&mb_report) == parse(&mb_verification) {
                                println!("Mass balance verification: {green}VERIFIED!{reset}");
                            } else {
                                eprintln!("Mass balance verification: {red}FAILED!{reset}");
                                std::process::exit(1);
                            }
                        }
                        Err(s) => {
                            eprintln!("Error: Could not read mass balance report {}: {}", f, s);
                            std::process::exit(1);
                        }
                    }
                }
                None => {}
            }
            let output_time = output_start.elapsed();

            let total_time = total_start.elapsed();

            println!("Done!");

            if profile {
                let misc_time = total_time.saturating_sub(load_time + sim_time + output_time);
                println!("\n=== Execution Profile ===");
                println!("  Loading time:    {:>10.3} ms", load_time.as_secs_f64() * 1000.0);
                println!("  Simulation time: {:>10.3} ms", sim_time.as_secs_f64() * 1000.0);
                println!("  Output time:     {:>10.3} ms", output_time.as_secs_f64() * 1000.0);
                println!("  Misc:            {:>10.3} ms", misc_time.as_secs_f64() * 1000.0);
                println!("  ─────────────────────────────");
                println!("  Total time:      {:>10.3} ms", total_time.as_secs_f64() * 1000.0);
            }
        }
        // `in_place` is not read here: clap enforces exactly one of OUTPUT_FILE /
        // --in-place, so an absent output file already means "overwrite the source".
        // Its job is to make that destructive case something the caller asks for by
        // name rather than something they get by forgetting an argument.
        Commands::Resave { model_file, output_file, in_place: _, save_method } => {
            let mut model = match IniModelIO::read_model_file(model_file.as_str()) {
                Ok(model) => model,
                Err(s) => {
                    eprintln!("Error: {}", s);
                    std::process::exit(1);
                }
            };
            model.configuration.save_method = save_method.into();
            let model_string = IniModelIO::model_to_string(&model);
            let target_file = output_file.unwrap_or(model_file.clone());
            if let Err(s) = fs::write(&target_file, model_string) {
                eprintln!("Error: {}", s);
                std::process::exit(1);
            }
            println!("Resaved model to: {}", target_file);
        }
        Commands::Optimise { config_file, model_file, save_model, quiet, report_frequency, profile } => {
            use kalix::numerical::opt::{
                OptimisationConfig, OptimisationProblem,
                create_optimizer_with_callback, OptimizationProgress, Optimisable
            };
            use kalix::io::optimisation_config_io::load_observed_for_term;
            use kalix::numerical::opt::optimisation::ComparisonPair;
            use kalix::functions::parse_function;
            use kalix::terminal_plot::optimisation_plot::OptimisationPlot;
            use std::sync::{Arc, Mutex};

            let total_start = Instant::now();
            let setup_start = Instant::now();

            // Load optimisation configuration
            println!("Loading optimisation configuration: {}", config_file);
            let config = match OptimisationConfig::from_file(&config_file) {
                Ok(cfg) => cfg,
                Err(e) => {
                    eprintln!("Error loading optimisation config: {}", e);
                    std::process::exit(1);
                }
            };

            if !quiet {
                println!("Objective expression: {}", config.objective_expression);
                println!("Terms ({}):", config.terms.len());
                for term in &config.terms {
                    println!("  {} = {}(node series '{}', obs '{}')",
                        term.name, term.statistic.name(),
                        term.simulated_series, term.observed_file);
                }
                println!("Algorithm: {}", config.algorithm.name());
                println!("Population size: {}", config.algorithm.population_size());
                println!("Termination evaluations: {}", config.termination_evaluations);
                println!("Number of parameters: {}", config.parameter_config.n_genes());
            }

            // Determine model file: CLI argument takes precedence over config file
            let model_file_path = match model_file {
                Some(ref path) => path,
                None => match &config.model_file {
                    Some(path) => path,
                    None => {
                        eprintln!("Error: model_file must be specified either as a CLI argument or in optimisation config");
                        std::process::exit(1);
                    }
                }
            };

            println!("Loading model: {}", model_file_path);
            let mut model = match IniModelIO::read_model_file(model_file_path) {
                Ok(m) => m,
                Err(e) => {
                    eprintln!("Error loading model: {}", e);
                    std::process::exit(1);
                }
            };
            // A bad name or reference is refused here, before the observed data is read.
            if let Err(e) = model.validate_model_structure() {
                eprintln!("Error validating model: {}", e);
                std::process::exit(1);
            }

            // Build comparison pairs from terms
            let mut comparisons: Vec<ComparisonPair> = Vec::with_capacity(config.terms.len());
            for term in &config.terms {
                let observed = match load_observed_for_term(&term.observed_file, &term.observed_series) {
                    Ok(ts) => ts,
                    Err(e) => {
                        eprintln!("Error loading observed data for term '{}': {}", term.name, e);
                        std::process::exit(1);
                    }
                };
                if !quiet {
                    println!("Term '{}': loaded {} observed points from {}",
                        term.name, observed.timeseries.len(), term.observed_file);
                }
                comparisons.push(ComparisonPair {
                    name: term.name.clone(),
                    observed: observed.timeseries,
                    simulated_series_name: term.simulated_series.clone(),
                    statistic: term.statistic.clone(),
                });
            }

            let expression = match parse_function(&config.objective_expression) {
                Ok(e) => e,
                Err(e) => {
                    eprintln!("Error parsing objective_expression '{}': {}", config.objective_expression, e);
                    std::process::exit(1);
                }
            };

            let mut problem = OptimisationProblem::new(
                model,
                config.parameter_config.clone(),
                comparisons,
                expression,
            );

            // Fail on a bad parameter address before any candidate runs
            if let Err(e) = problem.resolve() {
                eprintln!("Error in [parameters]: {}", e);
                std::process::exit(1);
            }

            println!("\n=== Starting Optimisation ===");
            println!("Algorithm: {}", config.algorithm.name());
            println!("Population size: {}", config.algorithm.population_size());
            println!("Termination evaluations: {}", config.termination_evaluations);
            println!("Parameters to optimise: {}", problem.config.n_genes());
            println!("Objective: minimize ({})\n", config.objective_expression);

            // Create optimisation plot
            let opt_plot = Arc::new(Mutex::new(
                OptimisationPlot::new("KALIX//OPTIMISER", config.termination_evaluations, 50, 12)
            ));

            // Create progress callback for terminal plot
            use std::sync::atomic::{AtomicUsize, Ordering};
            let report_freq = report_frequency;
            let plot_clone = Arc::clone(&opt_plot);
            let last_report_eval = Arc::new(AtomicUsize::new(0));
            let progress_callback = if !quiet {
                Some(Box::new(move |progress: &OptimizationProgress| {
                    // Report every N evaluations (since OptimizationProgress doesn't have generation)
                    let last = last_report_eval.load(Ordering::Relaxed);
                    let should_report = (progress.n_evaluations / report_freq) > (last / report_freq);
                    if should_report {
                        last_report_eval.store(progress.n_evaluations, Ordering::Relaxed);
                        let mut plot = plot_clone.lock().unwrap();
                        plot.update_from_progress(progress);
                        print!("{}", plot.render());
                        io::stdout().flush().unwrap();
                    }
                }) as Box<dyn Fn(&OptimizationProgress) + Send + Sync>)
            } else {
                None
            };

            // Create optimizer with progress callback configured
            let optimizer = match create_optimizer_with_callback(&config, progress_callback) {
                Ok(opt) => opt,
                Err(e) => {
                    eprintln!("Error creating optimizer: {}", e);
                    std::process::exit(1);
                }
            };
            let setup_time = setup_start.elapsed();

            // Run optimization (callback already configured in optimizer)
            let mut problem_mut = problem;  // Make mutable for optimisation
            let result = optimizer.optimize(&mut problem_mut, None);
            let opt_time = result.elapsed;

            // Render final plot
            if !quiet {
                let mut plot = opt_plot.lock().unwrap();
                plot.render_final(result.best_objective, result.n_evaluations, result.elapsed);
                print!("{}", plot.render());
                io::stdout().flush().unwrap();
            }

            // Report results
            println!("\n\n=== Optimisation Complete ===");
            println!("Status: {}", if result.success { "SUCCESS" } else { "FAILED" });
            println!("Message: {}", result.message);
            println!("Function evaluations: {}", result.n_evaluations);
            println!("Best objective value: {:.6}", result.best_objective);

            // With no candidate that could run there are no optimised
            // parameters to report, and no model to save.
            if !result.found_a_model_that_runs() {
                eprintln!("Error: no candidate could be run, so there is no optimised model. Nothing was saved.");
                std::process::exit(1);
            }

            println!("\nOptimized Parameters (normalized [0,1]):");
            let gene_names = problem_mut.config.gene_names();
            for (i, val) in result.best_params.iter().enumerate() {
                let name = gene_names.get(i).cloned().unwrap_or_else(|| format!("g[{}]", i));
                println!("  {} = {:.6}", name, val);
            }

            // Evaluate parameters to get physical values (compute once, use twice)
            let param_values = problem_mut.config.evaluate(&result.best_params);
            println!("\nOptimized Parameters (physical values):");
            for (target, value) in &param_values {
                println!("  {} = {:.6}", target, value);
            }

            // Apply best parameters to model one final time to ensure it's in the optimal state
            if let Err(e) = problem_mut.set_params(&result.best_params) {
                eprintln!("Warning: Failed to apply final parameters: {}", e);
            }
            let from_ratios = problem_mut.params_from_ratios();
            if !from_ratios.is_empty() {
                println!("\nParameters set by ratios (not [parameters] targets):");
                for (address, value) in &from_ratios {
                    println!("  {} = {:.6}", address, value);
                }
            }

            // Save optimised model to file if specified
            let output_start = Instant::now();
            if let Some(model_path) = save_model {
                let model_string = IniModelIO::model_to_string(&problem_mut.model);
                match fs::write(&model_path, model_string) {
                    Ok(_) => println!("\nOptimized model written to: {}", model_path),
                    Err(e) => eprintln!("Error writing model: {}", e),
                }
            }

            // Write results to file if specified
            if let Some(output_path) = config.output_file {
                use std::fmt::Write as FmtWrite;
                let mut output = String::new();
                writeln!(&mut output, "=== Kalix Optimisation Results ===").unwrap();
                writeln!(&mut output, "Configuration file: {}", config_file).unwrap();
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
                for (target, value) in &param_values {
                    writeln!(&mut output, "  {} = {:.6}", target, value).unwrap();
                }
                if !from_ratios.is_empty() {
                    writeln!(&mut output, "\nParameters set by ratios (not [parameters] targets):").unwrap();
                    for (address, value) in &from_ratios {
                        writeln!(&mut output, "  {} = {:.6}", address, value).unwrap();
                    }
                }

                match fs::write(&output_path, output) {
                    Ok(_) => println!("\nResults written to: {}", output_path),
                    Err(e) => eprintln!("Error writing results: {}", e),
                }
            }
            let output_time = output_start.elapsed();

            let total_time = total_start.elapsed();

            println!("\nDone!");

            if profile {
                let misc_time = total_time.saturating_sub(setup_time + opt_time + output_time);
                println!("\n=== Execution Profile ===");
                println!("  Setup time:        {:>10.3} ms", setup_time.as_secs_f64() * 1000.0);
                println!("  Optimisation time: {:>10.3} ms", opt_time.as_secs_f64() * 1000.0);
                println!("  Output time:       {:>10.3} ms", output_time.as_secs_f64() * 1000.0);
                println!("  Misc:              {:>10.3} ms", misc_time.as_secs_f64() * 1000.0);
                println!("  ─────────────────────────────────");
                println!("  Total time:        {:>10.3} ms", total_time.as_secs_f64() * 1000.0);
            }
        }
        Commands::Convert { input_file, output_file, codec } => {
            use kalix::io::pixie::Codec;
            let codec = codec.map(|name| {
                Codec::parse(&name).unwrap_or_else(|message| {
                    eprintln!("Error: {}", message);
                    std::process::exit(1);
                })
            });
            match kalix::io::convert::convert_ts_file(&input_file, &output_file, codec) {
                Ok(summary) => {
                    println!(
                        "Converted {} series ({} points): {} -> {}",
                        summary.n_series, summary.n_points, input_file, summary.outputs.join(" + ")
                    );
                    if let Some(note) = summary.incomplete_note(&input_file) {
                        eprintln!("Warning: {note}.");
                    }
                }
                Err(e) => {
                    eprintln!("Error: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::List { file } => {
            // The old pair is refused with the conversion to run, as everywhere else.
            if kalix::io::oldpixie::is_old_pixie_path(&file) {
                eprintln!("Error: {}", kalix::io::oldpixie::read_refusal(&file));
                std::process::exit(1);
            }
            if !kalix::io::pixie::is_pixie_path(&file) {
                eprintln!("Error: '{}' is not named as a Pixie file (.pxy)", file);
                std::process::exit(1);
            }
            match kalix::io::pixie::PixieFile::open(&file) {
                Ok(pixie_file) => print!("{}", pixie_file.listing()),
                Err(e) => {
                    eprintln!("Error: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::GetAPI => {
            let command = Cli::command();
            let api_description = describe_cli_api(&command);
            println!("{}", serde_json::to_string_pretty(&api_description).unwrap());
        }
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_uid_may_start_with_a_hyphen() {
        for args in [["kalix", "new-session", "--uid", "-GlPstWQU4fr"].as_slice(),
                     ["kalix", "new-session", "--uid=-GlPstWQU4fr"].as_slice()] {
            let cli = Cli::try_parse_from(args).unwrap();
            assert!(matches!(cli.command, Commands::NewSession { uid: Some(ref uid) } if uid == "-GlPstWQU4fr"));
        }
        let cli = Cli::try_parse_from(["kalix", "new-session"]).unwrap();
        assert!(matches!(cli.command, Commands::NewSession { uid: None }));
    }

    #[test]
    fn save_method_is_read_in_any_case() {
        for arg in ["canonical", "Canonical", "CANONICAL"] {
            let cli = Cli::try_parse_from(["kalix", "resave", "m.ini", "out.ini", "--save-method", arg]).unwrap();
            assert!(matches!(cli.command, Commands::Resave { save_method: SaveMethodArg::Canonical, .. }), "{arg}");
        }
    }
}
