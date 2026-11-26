use std::collections::HashMap;
use std::sync::Arc;
use crate::apis::stdio::messages::{CommandSpec, ParameterSpec, ProgressInfo};
use crate::apis::stdio::session::Session;
use crate::io::ini_model_io::IniModelIO;
use crate::io::csv_io;
use crate::io::pixie;
use chrono;
use crate::tid;
use crate::numerical::opt::Optimisable;
use crate::nodes::Node;

pub trait Command: Send + Sync {
    fn name(&self) -> &str;
    fn description(&self) -> &str;
    fn parameters(&self) -> Vec<ParameterSpec>;
    fn interruptible(&self) -> bool;
    
    fn execute(
        &self,
        session: &mut Session,
        params: serde_json::Value,
        _progress_sender: Box<dyn Fn(ProgressInfo) + Send + Sync>,
    ) -> Result<serde_json::Value, CommandError>;

    fn get_spec(&self) -> CommandSpec {
        CommandSpec {
            name: self.name().to_string(),
            description: self.description().to_string(),
            parameters: self.parameters(),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum CommandError {
    #[error("Invalid parameters: {0}")]
    InvalidParameters(String),
    
    #[error("Command execution error: {0}")]
    ExecutionError(String),
    
    #[error("Task was interrupted")]
    Interrupted,
    
    #[error("Model not loaded")]
    ModelNotLoaded,
    
    #[error("Data not loaded")]
    DataNotLoaded,
    
    #[error("IO error: {0}")]
    IoError(String),

    #[error("Result not found: {0}")]
    ResultNotFound(String),
}

pub struct CommandRegistry {
    commands: HashMap<String, Arc<dyn Command>>,
}

impl CommandRegistry {
    pub fn new() -> Self {
        let mut registry = Self {
            commands: HashMap::new(),
        };
        
        // Register built-in commands
        registry.register(Arc::new(GetVersionCommand));
        registry.register(Arc::new(GetStateCommand));
        registry.register(Arc::new(TestProgressCommand));
        registry.register(Arc::new(LoadModelFileCommand));
        registry.register(Arc::new(LoadModelStringCommand));
        registry.register(Arc::new(RunSimulationCommand));
        registry.register(Arc::new(RunOptimisationCommand));
        registry.register(Arc::new(GetOptimisableParamsCommand));
        registry.register(Arc::new(GetResultCommand));
        registry.register(Arc::new(SaveResultsCommand));
        registry.register(Arc::new(EchoCommand));
        
        registry
    }
    
    pub fn register(&mut self, command: Arc<dyn Command>) {
        self.commands.insert(command.name().to_string(), command);
    }
    
    pub fn get_command(&self, name: &str) -> Option<Arc<dyn Command>> {
        self.commands.get(name).cloned()
    }
    
    pub fn get_all_specs(&self) -> Vec<CommandSpec> {
        self.commands.values().map(|cmd| cmd.get_spec()).collect()
    }
    
    pub fn list_commands(&self) -> Vec<&str> {
        self.commands.keys().map(|s| s.as_str()).collect()
    }
}

// Built-in commands

pub struct GetVersionCommand;

impl Command for GetVersionCommand {
    fn name(&self) -> &str {
        "get_version"
    }
    
    fn description(&self) -> &str {
        "Get kalix version information"
    }
    
    fn parameters(&self) -> Vec<ParameterSpec> {
        vec![]
    }
    
    fn interruptible(&self) -> bool {
        false
    }
    
    fn execute(
        &self,
        _session: &mut Session,
        _params: serde_json::Value,
        _progress_sender: Box<dyn Fn(ProgressInfo) + Send + Sync>,
    ) -> Result<serde_json::Value, CommandError> {
        Ok(serde_json::json!({
            // KALIX_VERSION comes from the VERSION file via build.rs — the same
            // source the CLI's --version banner uses.
            "version": env!("KALIX_VERSION"),
            "features": ["stdio", "modeling", "optimisation"]
        }))
    }
}

pub struct GetStateCommand;

impl Command for GetStateCommand {
    fn name(&self) -> &str {
        "get_state"
    }
    
    fn description(&self) -> &str {
        "Get current kalix state information"
    }
    
    fn parameters(&self) -> Vec<ParameterSpec> {
        vec![]
    }
    
    fn interruptible(&self) -> bool {
        false
    }
    
    fn execute(
        &self,
        session: &mut Session,
        _params: serde_json::Value,
        _progress_sender: Box<dyn Fn(ProgressInfo) + Send + Sync>,
    ) -> Result<serde_json::Value, CommandError> {
        let state_info = session.get_state_info();
        Ok(serde_json::to_value(state_info).unwrap())
    }
}

pub struct TestProgressCommand;

impl Command for TestProgressCommand {
    fn name(&self) -> &str {
        "test_progress"
    }
    
    fn description(&self) -> &str {
        "Test command that demonstrates progress reporting and interruption"
    }
    
    fn parameters(&self) -> Vec<ParameterSpec> {
        vec![
            ParameterSpec {
                name: "duration_seconds".to_string(),
                param_type: "integer".to_string(),
                required: false,
                default: Some(serde_json::json!(10)),
            }
        ]
    }
    
    fn interruptible(&self) -> bool {
        true
    }
    
    fn execute(
        &self,
        session: &mut Session,
        params: serde_json::Value,
        progress_sender: Box<dyn Fn(ProgressInfo) + Send + Sync>,
    ) -> Result<serde_json::Value, CommandError> {
        let duration = params.get("duration_seconds")
            .and_then(|v| v.as_i64())
            .unwrap_or(10) as u64;
        
        let total_steps = 100;
        let step_duration = std::time::Duration::from_millis(duration * 1000 / total_steps);
        
        for i in 0..=total_steps {
            // Check for interrupt
            if session.check_interrupt() {
                return Err(CommandError::Interrupted);
            }
            
            // Send progress update
            let progress = ProgressInfo {
                percent_complete: i as f64,
                current_step: format!("Step {} of {}", i, total_steps),
                estimated_remaining: if i < total_steps {
                    let remaining_steps = total_steps - i;
                    let remaining_seconds = remaining_steps * step_duration.as_millis() as u64 / 1000;
                    Some(format!("00:{:02}:{:02}", remaining_seconds / 60, remaining_seconds % 60))
                } else {
                    None
                },
                data: None,
                current: None,
                total: None,
                task_type: None,
            };
            
            progress_sender(progress);
            
            if i < total_steps {
                std::thread::sleep(step_duration);
            }
        }
        
        Ok(serde_json::json!({
            "completed": true,
            "total_steps": total_steps,
            "duration_seconds": duration
        }))
    }
}

pub struct LoadModelFileCommand;

impl Command for LoadModelFileCommand {
    fn name(&self) -> &str {
        "load_model_file"
    }
    
    fn description(&self) -> &str {
        "Load a hydrological model from a file path"
    }
    
    fn parameters(&self) -> Vec<ParameterSpec> {
        vec![
            ParameterSpec {
                name: "model_path".to_string(),
                param_type: "string".to_string(),
                required: true,
                default: None,
            }
        ]
    }
    
    fn interruptible(&self) -> bool {
        false
    }
    
    fn execute(
        &self,
        session: &mut Session,
        params: serde_json::Value,
        _progress_sender: Box<dyn Fn(ProgressInfo) + Send + Sync>,
    ) -> Result<serde_json::Value, CommandError> {
        // Extract parameters
        let model_path = params.get("model_path")
            .and_then(|v| v.as_str())
            .ok_or_else(|| CommandError::InvalidParameters("model_path is required".to_string()))?;

        // Load the model, and check its shape and references now rather than
        // when it is run, so a bad reference is reported as soon as it is sent.
        let mut model = IniModelIO::read_model_file(model_path)
            .map_err(|e| CommandError::ExecutionError(format!("Failed to load model: {}", e)))?;
        model.validate_model_structure()
            .map_err(|e| CommandError::ExecutionError(format!("Failed to validate model: {}", e)))?;

        // Store the model in the session
        session.set_model(model);
        
        let model_info = session.get_model()
            .map(|m| serde_json::json!({
                "nodes_count": m.nodes.len(),
                "inputs_count": m.input_columns().count(),
                "outputs_count": m.outputs.len()
            }))
            .unwrap_or(serde_json::json!({}));
        
        Ok(serde_json::json!({
            "success": true,
            "model_path": model_path,
            "model_info": model_info
        }))
    }
}

pub struct LoadModelStringCommand;

impl Command for LoadModelStringCommand {
    fn name(&self) -> &str {
        "load_model_string"
    }
    
    fn description(&self) -> &str {
        "Load a hydrological model from an INI string"
    }
    
    fn parameters(&self) -> Vec<ParameterSpec> {
        vec![
            ParameterSpec {
                name: "model_ini".to_string(),
                param_type: "string".to_string(),
                required: true,
                default: None,
            }
        ]
    }
    
    fn interruptible(&self) -> bool {
        false
    }
    
    fn execute(
        &self,
        session: &mut Session,
        params: serde_json::Value,
        _progress_sender: Box<dyn Fn(ProgressInfo) + Send + Sync>,
    ) -> Result<serde_json::Value, CommandError> {
        // Extract parameters
        let model_ini = params.get("model_ini")
            .and_then(|v| v.as_str())
            .ok_or_else(|| CommandError::InvalidParameters("model_ini is required".to_string()))?;

        // Load the model from string, and check its shape and references now
        // rather than when it is run, so a bad reference is reported as soon as
        // it is sent.
        let mut model = IniModelIO::read_model_string(model_ini)
            .map_err(|e| CommandError::ExecutionError(format!("Failed to parse model: {}", e)))?;
        model.validate_model_structure()
            .map_err(|e| CommandError::ExecutionError(format!("Failed to validate model: {}", e)))?;

        // Store the model in the session
        session.set_model(model);
        
        let model_info = session.get_model()
            .map(|m| serde_json::json!({
                "nodes_count": m.nodes.len(),
                "inputs_count": m.input_columns().count(),
                "outputs_count": m.outputs.len()
            }))
            .unwrap_or(serde_json::json!({}));
        
        Ok(serde_json::json!({
            "success": true,
            "ini_length": model_ini.len(),
            "model_info": model_info
        }))
    }
}

pub struct EchoCommand;

impl Command for EchoCommand {
    fn name(&self) -> &str {
        "echo"
    }

    fn description(&self) -> &str {
        "Echo back the provided string"
    }

    fn parameters(&self) -> Vec<ParameterSpec> {
        vec![
            ParameterSpec {
                name: "string".to_string(),
                param_type: "string".to_string(),
                required: true,
                default: None,
            },
        ]
    }

    fn interruptible(&self) -> bool {
        false
    }

    fn execute(
        &self,
        _session: &mut Session,
        params: serde_json::Value,
        _progress_sender: Box<dyn Fn(ProgressInfo) + Send + Sync>,
    ) -> Result<serde_json::Value, CommandError> {
        // Extract parameters
        let string = params.get("string")
            .and_then(|v| v.as_str())
            .ok_or_else(|| CommandError::InvalidParameters("string is required".to_string()))?;

        // Return the echoed string
        Ok(serde_json::json!({
            "echoed": string
        }))
    }
}

pub struct GetResultCommand;

impl Command for GetResultCommand {
    fn name(&self) -> &str {
        "get_result"
    }

    fn description(&self) -> &str {
        "Retrieve timeseries result data from the model"
    }

    fn parameters(&self) -> Vec<ParameterSpec> {
        vec![
            ParameterSpec {
                name: "series_name".to_string(),
                param_type: "string".to_string(),
                required: true,
                default: None,
            },
            ParameterSpec {
                name: "format".to_string(),
                param_type: "string".to_string(),
                required: true,
                default: Some(serde_json::Value::String("csv".to_string())),
            },
        ]
    }

    fn interruptible(&self) -> bool {
        false
    }

    fn execute(
        &self,
        session: &mut Session,
        params: serde_json::Value,
        _progress_sender: Box<dyn Fn(ProgressInfo) + Send + Sync>,
    ) -> Result<serde_json::Value, CommandError> {
        // Extract parameters
        let series_name = params.get("series_name")
            .and_then(|v| v.as_str())
            .ok_or_else(|| CommandError::InvalidParameters("series_name is required".to_string()))?;

        let requested_format = params.get("format")
            .and_then(|v| v.as_str())
            .unwrap_or("pixie");

        // Get model and check if it exists
        let model = session.get_model()
            .ok_or(CommandError::ModelNotLoaded)?;

        // Find the series in the data cache
        let series_idx = model.data_cache.get_existing_series_idx(series_name)
            .ok_or_else(|| CommandError::ResultNotFound(format!("Timeseries '{}' not found in model results", series_name)))?;

        let timeseries = model.data_cache.series(series_idx);
        let start_timestamp = tid::utils::u64_to_iso_datetime_string(timeseries.start_timestamp);

        let metadata = serde_json::json!({
            "start_timestamp": start_timestamp,
            "timestep_seconds": timeseries.step_size,
            "total_points": timeseries.values.len(),
            "units": "unknown" // TODO: Add units to timeseries struct
        });

        match requested_format {
            "csv" => {
                let mut csv_data = String::new();
                csv_data.push_str(&format!("{},{}", start_timestamp, timeseries.step_size));
                for value in &timeseries.values {
                    csv_data.push_str(&format!(",{}", value));
                }
                Ok(serde_json::json!({
                    "series_name": series_name,
                    "format": "csv",
                    "metadata": metadata,
                    "data": csv_data
                }))
            }
            "pixie" => {
                let codec = pixie::Codec::DEFAULT;
                Ok(serde_json::json!({
                    "series_name": series_name,
                    "format": "pixie",
                    "codec": codec.name(),
                    "metadata": metadata,
                    "data": pixie_payload(timeseries, codec)
                }))
            }
            other => Err(CommandError::InvalidParameters(
                format!("Unsupported format '{}'; expected 'pixie' or 'csv'", other)
            )),
        }
    }
}

pub struct RunSimulationCommand;

impl Command for RunSimulationCommand {
    fn name(&self) -> &str {
        "run_simulation"
    }
    
    fn description(&self) -> &str {
        "Execute model simulation with loaded model and data"
    }
    
    fn parameters(&self) -> Vec<ParameterSpec> {
        vec![] // No parameters for now
    }
    
    fn interruptible(&self) -> bool {
        true // This is a long-running operation
    }
    
    fn execute(
        &self,
        session: &mut Session,
        _params: serde_json::Value,
        progress_sender: Box<dyn Fn(ProgressInfo) + Send + Sync>,
    ) -> Result<serde_json::Value, CommandError> {
        use std::time::Instant;
        use std::sync::Arc;
        use std::sync::atomic::{AtomicU64, Ordering};
        
        // Get interrupt flag before getting mutable model reference
        let interrupt_flag = Arc::clone(&session.interrupt_flag);

        // Check if model is loaded
        let model = session.get_model_mut()
            .ok_or(CommandError::ModelNotLoaded)?;

        // Check if model has input data
        // if model.input_sources.is_empty() {
        //     return Err(CommandError::DataNotLoaded);
        // }

        // Try to configure the model simulation period
        match model.configure() {
            Ok(_) => (),
            Err(e) => {
                return Err(CommandError::ExecutionError(format!("Configuration failed: {}", e)));
            }
        }
        
        // Get simulation info for result
        let start_timestamp = model.configuration.sim_start_timestamp;
        let end_timestamp = model.configuration.sim_end_timestamp;
        let stepsize = model.configuration.sim_stepsize;
        let total_timesteps = ((end_timestamp - start_timestamp) / stepsize) + 1;
        
        // Track progress timing for rate limiting (max 1 update per 200ms, 1 per percentage)
        let last_progress_time = Arc::new(std::sync::Mutex::new(Instant::now()));
        let last_progress_percent = Arc::new(AtomicU64::new(0));
        
        // Create progress callback for the model
        let progress_sender_clone = Arc::new(progress_sender);
        let progress_callback = {
            let last_time = Arc::clone(&last_progress_time);
            let last_percent = Arc::clone(&last_progress_percent);
            let sender = Arc::clone(&progress_sender_clone);
            
            Box::new(move |current_step: u64, total_steps: u64| {
                // Calculate percentage (0% to 100% range for simulation)
                let sim_progress = (current_step as f64 / total_steps as f64) * 100.0;
                let overall_progress = sim_progress;
                let overall_percent = overall_progress as u64;
                
                // Check rate limiting conditions
                let now = Instant::now();
                let should_update = {
                    let mut last_time_guard = last_time.lock().unwrap();
                    let time_elapsed = now.duration_since(*last_time_guard).as_millis() >= 200;
                    let percent_changed = overall_percent > last_percent.load(Ordering::Relaxed);
                    
                    if time_elapsed && percent_changed {
                        *last_time_guard = now;
                        last_percent.store(overall_percent, Ordering::Relaxed);
                        true
                    } else {
                        false
                    }
                };
                
                if should_update {
                    sender(ProgressInfo {
                        percent_complete: overall_progress,
                        current_step: format!("Running simulation - Processing timestep {} of {}", current_step + 1, total_steps),
                        estimated_remaining: None,
                        data: None,
                        current: None,
                        total: None,
                        task_type: None,
                    });
                }
            })
        };
        
        // Send initial progress message
        let progress_sender_clone = Arc::clone(&progress_sender_clone);
        progress_sender_clone(ProgressInfo {
            percent_complete: 0.0,
            current_step: format!("Running simulation - Processing timestep 1 of {}", total_timesteps),
            estimated_remaining: None,
            data: None,
            current: None,
            total: None,
            task_type: None,
        });

        // Simulation phase - 20% to 90%
        let simulation_start = Instant::now();

        // Run the simulation with interrupt checking
        let completed = model.run_with_interrupt(
            move || interrupt_flag.load(Ordering::Relaxed),
            Some(progress_callback)
        ).map_err(|e| CommandError::ExecutionError(format!("Simulation failed: {}", e)))?;
        
        let simulation_duration = simulation_start.elapsed();
        
        if !completed {
            // Simulation was interrupted
            return Err(CommandError::Interrupted);
        }

        // Send final progress message for 100% completion
        progress_sender_clone(ProgressInfo {
            percent_complete: 100.0,
            current_step: format!("Running simulation - Processing timestep {} of {}", total_timesteps, total_timesteps),
            estimated_remaining: None,
            data: None,
            current: None,
            total: None,
            task_type: None,
        });

        // Collect output information
        let outputs_generated: Vec<String> = model.outputs.clone();
        
        // Store simulation metadata in session results
        let simulation_metadata = serde_json::json!({
            "timestamp": chrono::Utc::now(),
            "duration_seconds": simulation_duration.as_secs(),
            "timesteps": total_timesteps,
            "outputs": outputs_generated.clone(),
        });
        session.store_result("last_simulation".to_string(), simulation_metadata);
        
        Ok(serde_json::json!({
            "simulation_completed": true,
            "timesteps_processed": total_timesteps,
            "outputs_generated": outputs_generated,
            "simulation_period": format!("{} to {}",
                crate::tid::utils::u64_to_date_string_for_step_size(start_timestamp, stepsize),
                crate::tid::utils::u64_to_date_string_for_step_size(end_timestamp, stepsize)
            ),
            "execution_time_seconds": simulation_duration.as_secs(),
            "available_results": ["timeseries_data", "summary_statistics"]
        }))
    }
}

pub struct RunOptimisationCommand;

impl Command for RunOptimisationCommand {
    fn name(&self) -> &str {
        "run_optimisation"
    }

    fn description(&self) -> &str {
        "Run parameter optimisation with specified configuration"
    }

    fn parameters(&self) -> Vec<ParameterSpec> {
        vec![
            ParameterSpec {
                name: "config".to_string(),
                param_type: "string".to_string(),
                required: true,
                default: None,
            },
            ParameterSpec {
                name: "model_ini".to_string(),
                param_type: "string".to_string(),
                required: false,
                default: None,
            }
        ]
    }

    fn interruptible(&self) -> bool {
        true
    }

    fn execute(
        &self,
        session: &mut Session,
        params: serde_json::Value,
        progress_sender: Box<dyn Fn(ProgressInfo) + Send + Sync>,
    ) -> Result<serde_json::Value, CommandError> {
        use crate::numerical::opt::{
            OptimisationConfig, OptimisationProblem,
            Optimizer, OptimizationProgress, create_optimizer_with_callback
        };
        use crate::io::optimisation_config_io::load_observed_for_term;
        use crate::numerical::opt::optimisation::ComparisonPair;
        use crate::functions::parse_function;

        // Extract config string parameter
        let config_str = params.get("config")
            .and_then(|v| v.as_str())
            .ok_or_else(|| CommandError::InvalidParameters("config is required".to_string()))?;

        // Parse optimisation configuration from INI format
        let config = OptimisationConfig::from_ini(config_str)
            .map_err(|e| CommandError::InvalidParameters(format!("Failed to parse optimisation config: {}", e)))?;
        // The protocol has no warning message; the IDE shows stderr lines as session status.
        for warning in &config.warnings {
            eprintln!("Warning: {}", warning);
        }

        // Load model with priority: inline model_ini > config model_file > session model
        // A model read here is checked as the load commands check theirs, so a bad
        // name or reference is refused before the observed data is read.
        let validated = |mut model: crate::model::Model| -> Result<crate::model::Model, CommandError> {
            model.validate_model_structure()
                .map_err(|e| CommandError::ExecutionError(format!("Failed to validate model: {}", e)))?;
            Ok(model)
        };
        let model = if let Some(model_ini) = params.get("model_ini").and_then(|v| v.as_str()) {
            // Priority 1: Use inline model parameter
            validated(IniModelIO::read_model_string(model_ini)
                .map_err(|e| CommandError::ExecutionError(format!("Failed to parse inline model: {}", e)))?)?
        } else if let Some(model_file) = &config.model_file {
            // Priority 2: Use model_file from config
            validated(IniModelIO::read_model_file(model_file)
                .map_err(|e| CommandError::ExecutionError(format!("Failed to load model from '{}': {}", model_file, e)))?)?
        } else if let Some(session_model) = session.get_model() {
            // Priority 3: Use session's loaded model, validated when it was loaded
            session_model.clone()
        } else {
            return Err(CommandError::ModelNotLoaded);
        };

        // Build comparison pairs from terms (load each observed series)
        let mut comparisons: Vec<ComparisonPair> = Vec::with_capacity(config.terms.len());
        for term in &config.terms {
            let observed = load_observed_for_term(&term.observed_file, &term.observed_series)
                .map_err(|e| CommandError::ExecutionError(
                    format!("Failed to load observed data for term '{}': {}", term.name, e)
                ))?;
            comparisons.push(ComparisonPair {
                name: term.name.clone(),
                observed: observed.timeseries,
                simulated_series_name: term.simulated_series.clone(),
                statistic: term.statistic.clone(),
            });
        }

        // Parse the composite objective expression once
        let expression = parse_function(&config.objective_expression)
            .map_err(|e| CommandError::ExecutionError(
                format!("Failed to parse objective_expression '{}': {}", config.objective_expression, e)
            ))?;

        let mut problem = OptimisationProblem::new(
            model,
            config.parameter_config.clone(),
            comparisons,
            expression,
        );

        // Fail on a bad parameter address before any candidate runs
        problem.resolve().map_err(CommandError::ExecutionError)?;

        // Get interrupt flag
        let interrupt_flag = std::sync::Arc::clone(&session.interrupt_flag);

        // Create progress callback that sends STDIO progress messages
        let termination_evals = config.termination_evaluations;
        let progress_callback = Box::new(move |progress: &OptimizationProgress| {
            // Check for interrupt
            if interrupt_flag.load(std::sync::atomic::Ordering::Relaxed) {
                return;
            }

            // Build diversity sample: [best, ...up to 10 random samples from population]
            let mut data_values = vec![progress.best_objective];

            if let Some(ref pop_objectives) = progress.population_objectives {
                use rand::seq::SliceRandom;

                // Find index of best objective to exclude it from sampling
                let best_idx = pop_objectives.iter()
                    .enumerate()
                    .min_by(|(_, a), (_, b)| a.total_cmp(b))
                    .map(|(idx, _)| idx);

                // Create indices excluding the best
                let mut available_indices: Vec<usize> = (0..pop_objectives.len())
                    .filter(|&i| Some(i) != best_idx)
                    .collect();

                // Sample up to 10 random indices (without replacement)
                let sample_size = 10.min(available_indices.len());
                available_indices.shuffle(&mut rand::thread_rng());

                // Collect sampled values and sort them (low to high, best to worst)
                let mut sampled: Vec<f64> = available_indices.iter()
                    .take(sample_size)
                    .map(|&i| pop_objectives[i])
                    .collect();
                sampled.sort_by(|a, b| a.total_cmp(b));

                data_values.extend(sampled);
            }

            progress_sender(ProgressInfo {
                percent_complete: (progress.n_evaluations as f64 / termination_evals as f64) * 100.0,
                current_step: format!("{} evaluations, best objective = {:.6}",
                    progress.n_evaluations, progress.best_objective),
                estimated_remaining: None,
                data: Some(data_values),
                current: Some(progress.n_evaluations as i64),
                total: Some(termination_evals as i64),
                task_type: Some("opt".to_string()),
            });
        });

        // Create optimizer with progress callback configured, and wire in the
        // session's interrupt flag so a stop request aborts the run between
        // generations (returning the best solution found so far).
        let mut optimiser: Box<dyn Optimizer> = create_optimizer_with_callback(&config, Some(progress_callback))
            .map_err(|e| CommandError::ExecutionError(e.to_string()))?;
        optimiser.set_interrupt_flag(std::sync::Arc::clone(&session.interrupt_flag));

        // Run optimisation (callback already configured in optimizer)
        let result = optimiser.optimize(&mut problem, None);

        // A stop request (stp) makes the optimiser break between generations and
        // return the best solution found so far. That best-so-far is real, valuable
        // work - deliver it as a normal result (flagged "interrupted": true) instead
        // of discarding it behind CommandError::Interrupted. The frontend therefore
        // receives res + rdy(0) for a stopped optimisation, with the full best
        // parameters and optimised model.
        let interrupted = session.check_interrupt();

        // Get physical parameter values
        let params_physical = problem.config.evaluate(&result.best_params);

        // Apply best parameters to the model to get the optimized model
        problem.set_params(&result.best_params)
            .map_err(|e| CommandError::ExecutionError(format!("Failed to apply best parameters: {}", e)))?;
        let params_from_ratios = problem.params_from_ratios();

        // Serialize the optimized model to INI string
        let optimised_model_ini = IniModelIO::model_to_string(&problem.model);

        // Build result JSON
        let mut result_json = serde_json::json!({
            "best_objective": result.best_objective,
            "evaluations": result.n_evaluations,
            "params_normalized": result.best_params,
            "params_physical": params_physical.into_iter().collect::<std::collections::HashMap<_, _>>(),
            "params_from_ratios": params_from_ratios.into_iter().collect::<std::collections::HashMap<_, _>>(),
            "optimised_model_ini": optimised_model_ini,
            "success": result.success,
            "interrupted": interrupted,
            "message": result.message
        });

        // Add algorithm-specific data (e.g., generations for DE)
        if let Some(obj) = result_json.as_object_mut() {
            for (key, value) in result.algorithm_data {
                obj.insert(key, value);
            }
        }

        Ok(result_json)
    }
}

pub struct GetOptimisableParamsCommand;

impl Command for GetOptimisableParamsCommand {
    fn name(&self) -> &str {
        "get_optimisable_params"
    }

    fn description(&self) -> &str {
        "Get list of all optimisable parameters from the loaded model"
    }

    fn parameters(&self) -> Vec<ParameterSpec> {
        vec![] // No parameters required
    }

    fn interruptible(&self) -> bool {
        false
    }

    fn execute(
        &self,
        session: &mut Session,
        _params: serde_json::Value,
        _progress_sender: Box<dyn Fn(ProgressInfo) + Send + Sync>,
    ) -> Result<serde_json::Value, CommandError> {
        use crate::numerical::opt::OptimisableComponent;

        // Get model and check if it exists
        let model = session.get_model()
            .ok_or(CommandError::ModelNotLoaded)?;

        // Collect optimisable parameters from all components
        let mut params = Vec::new();

        // Add constants (already prefixed with "const.")
        for constant_name in model.data_cache.list_params() {
            params.push(constant_name);
        }

        // Add node parameters (prefixed with "node."), in file order, each node as named
        for node in &model.nodes {
            if let Some(optimisable) = node.optimisable() {
                for param in optimisable.list_params() {
                    params.push(format!("node.{}.{}", node.get_name(), param));
                }
            }
        }

        Ok(serde_json::json!({
            "parameters": params
        }))
    }
}

pub struct SaveResultsCommand;

impl Command for SaveResultsCommand {
    fn name(&self) -> &str {
        "save_results"
    }

    fn description(&self) -> &str {
        "Save timeseries result data to file"
    }

    fn parameters(&self) -> Vec<ParameterSpec> {
        vec![
            ParameterSpec {
                name: "path".to_string(),
                param_type: "string".to_string(),
                required: false,
                default: None,
            },
            ParameterSpec {
                name: "format".to_string(),
                param_type: "string".to_string(),
                required: false,
                default: Some(serde_json::Value::String("csv".to_string())),
            },
        ]
    }

    fn interruptible(&self) -> bool {
        false
    }

    fn execute(
        &self,
        session: &mut Session,
        params: serde_json::Value,
        _progress_sender: Box<dyn Fn(ProgressInfo) + Send + Sync>,
    ) -> Result<serde_json::Value, CommandError> {
        use std::path::Path;

        // Extract parameters
        let format = params.get("format")
            .and_then(|v| v.as_str())
            .unwrap_or("csv");

        if !["csv", "csv.zip", "csv.gz", "pixie"].contains(&format) {
            return Err(CommandError::InvalidParameters(
                format!("Unsupported format '{}'; expected 'csv', 'csv.zip', 'csv.gz' or 'pixie'", format)));
        }

        // Get model and check if it exists
        let model = session.get_model()
            .ok_or(CommandError::ModelNotLoaded)?;

        // Check if we have any outputs to save
        if model.outputs.is_empty() {
            return Err(CommandError::ExecutionError("No simulation results available to save. Run simulation first.".to_string()));
        }

        // Determine file path
        let file_path = if let Some(path) = params.get("path").and_then(|v| v.as_str()) {
            path.to_string()
        } else {
            // Generate default filename based on current timestamp
            let timestamp = chrono::Utc::now().format("%Y%m%d_%H%M%S");
            let ext = match format {
                "pixie" => "pxy",
                "csv.zip" => "csv.zip",
                "csv.gz" => "csv.gz",
                _ => "csv",
            };
            format!("simulation_results_{}.{}", timestamp, ext)
        };

        // A name that cannot be written is refused whatever the format asked for
        // (ADR-0021 §6), as `kalix simulate -o` refuses it.
        crate::model::Model::check_output_name(&file_path).map_err(CommandError::InvalidParameters)?;

        // The name decides the format (ADR-0021 §1). A path named .pxy is
        // written as Pixie whatever format was asked for, so a file's bytes
        // never disagree with its name.
        let format = if pixie::is_pixie_path(&file_path) { "pixie" } else { format };

        // Collect the output series that are valid to export. Outputs that no component
        // populated (e.g. an invalid recorder) have a mismatched length and are omitted
        // rather than failing the whole export — see Model::collect_output_series.
        let timeseries_refs = model.collect_output_series();

        if timeseries_refs.is_empty() {
            return Err(CommandError::ExecutionError("No timeseries data found for output series".to_string()));
        }

        let series_count = timeseries_refs.len();
        let total_timesteps = timeseries_refs.first().map_or(0, |ts| ts.values.len());

        // Write the file in the requested format. The path reported back is the
        // file actually written.
        let written_path = match format {
            "csv" | "csv.zip" | "csv.gz" => {
                // The extension is the single source of truth for the format:
                // the format param picks the DEFAULT filename above, but the
                // path's own extension decides the bytes — a .csv.zip or
                // .csv.gz name is never plaintext, and a .csv name is never
                // compressed. write_ts keys the compression (and the zip
                // entry name) off the real path.
                csv_io::write_ts(&file_path, timeseries_refs)
                    .map_err(|e| CommandError::IoError(format!("Failed to write CSV file: {}", String::from(e))))?;
                file_path.clone()
            }
            "pixie" => {
                // A Pixie file is named .pxy, so a path without it gains it.
                let path = if pixie::is_pixie_path(&file_path) {
                    file_path.clone()
                } else {
                    format!("{}{}", file_path, pixie::EXTENSION)
                };
                pixie::write_file(&path, &timeseries_refs, pixie::Codec::DEFAULT)
                    .map_err(|e| CommandError::IoError(format!("Failed to write Pixie file '{}': {}", path, e)))?;
                path
            }
            _ => unreachable!("format already validated to be csv, csv.zip, csv.gz or pixie"),
        };

        // Get the absolute path for the response
        let absolute_path = Path::new(&written_path)
            .canonicalize()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or(written_path.clone());

        // Build response
        Ok(serde_json::json!({
            "path": absolute_path,
            "format": format,
            "n_series": series_count,
            "len": total_timesteps
        }))
    }
}

/// Encodes a result series as the `get_result` pixie payload: its values as one
/// block of the given Pixie codec (`docs/pixie-format.md`), base64-encoded.
///
/// The block holds values only. The reply's metadata carries the start, the
/// timestep and the number of values, which is the count the decoder needs. An
/// empty series has no block, and its payload is the empty string.
fn pixie_payload(timeseries: &crate::timeseries::Timeseries, codec: pixie::Codec) -> String {
    use base64::{Engine, engine::general_purpose::STANDARD};

    let mut block = Vec::new();
    if !timeseries.values.is_empty() {
        codec.encode(&timeseries.values, &mut block);
    }
    STANDARD.encode(&block)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The payload is one block of the named codec, decoded with the count
    /// that the reply's metadata carries.
    #[test]
    fn get_result_pixie_payload_is_one_block_of_values() {
        use crate::timeseries::Timeseries;
        use base64::{Engine, engine::general_purpose::STANDARD};

        let mut ts = Timeseries::new_daily();
        ts.values = vec![0.0, 1.5, 1.5, f64::NAN, -2.25];
        for codec in pixie::Codec::ALL {
            let block = STANDARD.decode(pixie_payload(&ts, codec)).unwrap();
            let mut values = Vec::new();
            codec.decode(&block, ts.values.len(), &mut values).unwrap();
            let same = values.iter().zip(&ts.values).all(|(a, b)| a.to_bits() == b.to_bits());
            assert!(same && values.len() == 5, "{}", codec.name());
        }
        assert_eq!(pixie_payload(&Timeseries::new_daily(), pixie::Codec::DEFAULT), "");
    }

    /// A session holding the hourly example model, run.
    fn session_with_a_run() -> Session {
        let mut model = IniModelIO::read_model_file("./src/tests/example_models/hourly_test/hourly.ini")
            .expect("load the example model");
        model.configure().expect("configure");
        model.run().expect("run");
        let mut session = Session::new();
        session.set_model(model);
        session
    }

    /// The reply carries everything a client needs to rebuild the series: the
    /// codec's name, and the start, timestep and count that place the values
    /// in time. The IDE decodes from these fields alone.
    #[test]
    fn get_result_names_its_codec_and_carries_the_time_axis() {
        use base64::{Engine, engine::general_purpose::STANDARD};

        let mut session = session_with_a_run();
        let (name, expected) = {
            let model = session.get_model().unwrap();
            let name = model.outputs[0].clone();
            let index = model.data_cache.get_existing_series_idx(&name).unwrap();
            (name, model.data_cache.series(index).clone())
        };
        assert!(expected.values.len() > 1, "the example run has values");

        let reply = GetResultCommand
            .execute(&mut session, serde_json::json!({"series_name": name, "format": "pixie"}), Box::new(|_| {}))
            .expect("get_result");

        assert_eq!(reply["format"], "pixie");
        let codec = pixie::Codec::from_name(reply["codec"].as_str().unwrap()).expect("a known codec name");
        assert_eq!(codec, pixie::Codec::DEFAULT);
        let metadata = &reply["metadata"];
        assert_eq!(metadata["total_points"], expected.values.len());
        assert_eq!(metadata["timestep_seconds"], 3600);
        assert_eq!(metadata["start_timestamp"], "2020-01-01T00:00:00.000Z");

        let block = STANDARD.decode(reply["data"].as_str().unwrap()).unwrap();
        let mut values = Vec::new();
        codec.decode(&block, expected.values.len(), &mut values).unwrap();
        assert_eq!(values, expected.values);
    }

    /// The form of `start_timestamp` that clients parse, for a date before 1970.
    #[test]
    fn get_result_start_timestamp_is_utc_with_milliseconds_and_a_z() {
        let start = crate::tid::utils::wrap_to_u64(-2_556_057_600); // 1889-01-01
        assert_eq!(tid::utils::u64_to_iso_datetime_string(start), "1889-01-01T00:00:00.000Z");
    }

    #[test]
    fn save_results_writes_pixie_as_pxy_and_refuses_the_old_pair() {
        let mut session = session_with_a_run();
        let dir = std::env::temp_dir().join(format!("kalix_save_results_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let save = |session: &mut Session, name: &str, format: &str| {
            SaveResultsCommand.execute(
                session,
                serde_json::json!({"path": dir.join(name).display().to_string(), "format": format}),
                Box::new(|_| {}),
            )
        };

        // A path without the extension gains it, and the reply reports the file written.
        let reply = save(&mut session, "bare", "pixie").expect("save as pixie");
        assert!(reply["path"].as_str().unwrap().ends_with("bare.pxy"), "{reply}");
        let series = pixie::read_all_series(&dir.join("bare.pxy").display().to_string()).unwrap();
        assert_eq!(series.len(), reply["n_series"].as_u64().unwrap() as usize);

        let reply = save(&mut session, "named.pxy", "pixie").expect("save as pixie");
        assert!(reply["path"].as_str().unwrap().ends_with("named.pxy"), "{reply}");
        assert!(!dir.join("named.pxy.pxy").exists());

        // The name decides: a .pxy path is Pixie even when CSV was asked for.
        let reply = save(&mut session, "by_name.pxy", "csv").expect("save to a .pxy name");
        assert_eq!(reply["format"], "pixie");
        assert!(pixie::PixieFile::open(&dir.join("by_name.pxy").display().to_string()).is_ok());

        // The old pair's names are refused under either format, and nothing is written.
        for (name, format) in [("old.pxt", "pixie"), ("old.pxb", "pixie"), ("old.pxt", "csv")] {
            let error = match save(&mut session, name, format) {
                Err(CommandError::InvalidParameters(message)) => message,
                other => panic!("expected a refusal for {name} as {format}, got {:?}", other.map(|_| ())),
            };
            assert!(error.contains("no longer writes"), "{error}");
        }
        let written: Vec<String> = std::fs::read_dir(&dir).unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().to_string()).collect();
        assert_eq!(written.len(), 3, "{written:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_command_registry() {
        let registry = CommandRegistry::new();
        let commands = registry.list_commands();

        assert!(commands.contains(&"get_version"));
        assert!(commands.contains(&"get_state"));
        assert!(commands.contains(&"test_progress"));
        assert!(commands.contains(&"load_model_file"));
        assert!(commands.contains(&"load_model_string"));
        assert!(commands.contains(&"run_simulation"));
        assert!(commands.contains(&"run_optimisation"));
        assert!(commands.contains(&"get_optimisable_params"));
        assert!(commands.contains(&"get_result"));
        assert!(commands.contains(&"save_results"));
        assert!(commands.contains(&"echo"));
    }

    #[test]
    fn test_get_version_command() {
        let cmd = GetVersionCommand;
        let mut session = Session::new();
        
        let result = cmd.execute(
            &mut session,
            serde_json::json!({}),
            Box::new(|_| {}),
        ).unwrap();
        
        assert_eq!(result["version"], env!("KALIX_VERSION"));
    }

    /// The session checks a model's shape and references when it loads it, as the
    /// Python package does, so the IDE hears of a bad reference before it runs.
    #[test]
    fn load_model_string_refuses_a_bad_reference_at_load() {
        let cmd = LoadModelStringCommand;
        let mut session = Session::new();
        let ini = "[kalix]\nstart = 2020-01-01\nend = 2020-01-10\n\n[node.src]\nloc = 0, 0\ntype = inflow\n\
                   inflow = node.nosuch.dsflow[-1, 0.0]\nds_1 = sink\n\n[node.sink]\nloc = 0, 20\ntype = blackhole\n";
        let err = cmd.execute(&mut session, serde_json::json!({"model_ini": ini}), Box::new(|_| {}))
            .err().expect("a bad reference is refused at load");
        let text = format!("{:?}", err);
        assert!(text.contains("Unknown node 'nosuch'"), "{}", text);
        assert!(session.get_model().is_none(), "nothing is kept from a refused load");
    }
}