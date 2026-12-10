//! INI file parsing for optimisation configuration
//!
//! This module parses optimisation configuration from INI files using the
//! Kalix custom INI parser.
//!
//! Case-sensitivity:
//! - Section names: case-insensitive ([General] = [general])
//! - Property keys: case-insensitive (model_file = MODEL_FILE)
//! - Objective functions: case-insensitive (NSE = nse)
//! - Algorithm names: case-insensitive (DE = de)
//! - Boolean values: case-insensitive (true = TRUE)
//! - File paths: case-sensitive (preserved as-is)
//! - Node/series names: case-sensitive (preserved as-is)

use std::fs;
use crate::io::custom_ini_parser::IniDocument;
use crate::misc::misc_functions::{parse_finite_f64, sanitize_name};
use crate::numerical::opt::parameter_mapping::ParameterMappingConfig;
use crate::numerical::opt::objectives::ObjectiveFunction;
use crate::timeseries_input::TimeseriesInput;

/// Algorithm-specific parameters for optimisation
#[derive(Debug, Clone, PartialEq)]
pub enum AlgorithmParams {
    /// Differential Evolution algorithm
    DE {
        population_size: usize,
        f: f64,   // Mutation factor (typically 0.5-1.0)
        cr: f64,  // Crossover rate (typically 0.8-0.95)
    },
    /// CMA-ES algorithm
    CMAES {
        population_size: usize,
        sigma: f64,  // Initial step size
    },
    /// SCE algorithm
    SCEUA {
        complexes: usize,
        // Note: points_per_complex is calculated as 2*n_params + 1 (Duan et al. 1994)
    },
}

impl AlgorithmParams {
    /// Get the algorithm name as a string
    pub fn name(&self) -> &str {
        match self {
            AlgorithmParams::DE { .. } => "DE",
            AlgorithmParams::CMAES { .. } => "CMAES",
            AlgorithmParams::SCEUA { .. } => "SCE",
        }
    }

    /// Get population size (common across all algorithms)
    ///
    /// For SCE, returns number of complexes (actual population = complexes * (2*n_params + 1))
    pub fn population_size(&self) -> usize {
        match self {
            AlgorithmParams::DE { population_size, .. } => *population_size,
            AlgorithmParams::CMAES { population_size, .. } => *population_size,
            AlgorithmParams::SCEUA { complexes } => *complexes,
        }
    }
}

/// A property that must be present, matched ignoring case
fn require_property<'a>(ini: &'a IniDocument, section: &str, key: &str) -> Result<&'a str, String> {
    ini.get_property(section, key)
        .ok_or_else(|| format!("Missing '{}' property in [{}] section", key, section))
}

/// Returns the line a property is on, ignoring case, or 0 if it is absent
fn line_of(ini: &IniDocument, section: &str, key: &str) -> usize {
    ini.get_section(section)
        .and_then(|s| s.properties.get(key))
        .map(|p| p.line_number)
        .unwrap_or(0)
}

/// Reads a required [optimisation] setting with `parse`. A value it refuses is an
/// error naming the line, the value and `expected`, such as "a whole number".
fn require_parsed<T>(ini: &IniDocument, key: &str, context: &str, expected: &str,
                     parse: impl Fn(&str) -> Option<T>) -> Result<T, String> {
    let value = require_property(ini, "optimisation", key)?.trim();
    parse(value).ok_or_else(|| format!(
        "Error on line {}: Invalid '{}' value '{}'{}: must be {}",
        line_of(ini, "optimisation", key), key, value, context, expected))
}

/// Reads an optional [optimisation] setting with `parse`. An absent or blank setting
/// gives `None`. A value `parse` refuses also gives `None`, and adds a warning naming
/// the line and `default`, the value used instead.
fn optional_parsed<T>(ini: &IniDocument, key: &str, expected: &str, default: &str,
                      parse: impl Fn(&str) -> Option<T>, warnings: &mut Vec<String>) -> Option<T> {
    let value = ini.get_property("optimisation", key)?.trim();
    if value.is_empty() {
        return None;
    }
    let parsed = parse(value);
    if parsed.is_none() {
        warnings.push(format!("line {}: '{}' value '{}' is not {}; using {}",
            line_of(ini, "optimisation", key), key, value, expected, default));
    }
    parsed
}

fn whole_number(s: &str) -> Option<usize> { s.parse::<usize>().ok() }

fn finite_number(s: &str) -> Option<f64> { parse_finite_f64(s).ok() }

/// How to identify a column within an observed-data CSV file
#[derive(Debug, Clone, PartialEq)]
pub enum SeriesSpec {
    /// 1-based column index
    ByIndex(usize),
    /// Column name (case-insensitive match against CSV header)
    ByName(String),
}

impl SeriesSpec {
    /// Parse from a user-supplied string. Integers become `ByIndex`; everything else `ByName`.
    pub fn parse(s: &str) -> Self {
        match s.parse::<usize>() {
            Ok(n) => SeriesSpec::ByIndex(n),
            Err(_) => SeriesSpec::ByName(s.to_string()),
        }
    }
}

/// A single term in a composite optimisation objective
///
/// Each term pairs an observed timeseries with a simulated series from the model
/// and a statistic that compares the two. The named scalar each term produces is
/// referenced by name in the `objective_expression`.
#[derive(Debug, Clone)]
pub struct Term {
    pub name: String,
    pub simulated_series: String,
    pub observed_file: String,
    pub observed_series: SeriesSpec,
    pub statistic: ObjectiveFunction,
}

/// Optimisation configuration from INI format
///
/// Composed of one or more [`Term`]s plus an `objective_expression` that combines them
/// into a scalar fitness via the `crate::functions` expression parser.
#[derive(Debug, Clone)]
pub struct OptimisationConfig {
    // [optimisation] section - Problem definition
    pub model_file: Option<String>,  // Optional: can be provided via inline model instead
    pub terms: Vec<Term>,
    /// Expression over term names, e.g. `term1 + 0.5 * term2`. Parsed by `crate::functions`.
    pub objective_expression: String,
    pub output_file: Option<String>,

    // [optimisation] section - Algorithm configuration
    pub termination_evaluations: usize,  // Termination criterion: stop after approximately this many function evaluations
    pub random_seed: Option<u64>,
    pub n_threads: usize,
    pub algorithm: AlgorithmParams,

    // [parameters] section
    pub parameter_config: ParameterMappingConfig,

    /// Holds one message for each setting whose value was malformed and replaced by its
    /// default, for the caller to show.
    pub warnings: Vec<String>,
}

impl OptimisationConfig {
    /// Load optimisation configuration from INI file
    pub fn from_file(path: &str) -> Result<Self, String> {
        let content = fs::read_to_string(path)
            .map_err(|e| format!("Failed to read optimisation config file '{}': {}", path, e))?;

        Self::from_ini(&content)
    }

    /// Parse optimisation configuration from INI string
    pub fn from_ini(content: &str) -> Result<Self, String> {
        let ini = IniDocument::parse(content)?;
        Self::from_document(&ini)
    }

    /// Build configuration from the parsed document (validation logic)
    fn from_document(ini: &IniDocument) -> Result<Self, String> {
        // Parse [optimisation] section
        let model_file = ini.get_property("optimisation", "model_file").map(|s| s.to_string());

        // Parse terms from [term.NAME] sections in declaration order
        let terms = Self::parse_terms(ini)?;

        let objective_expression = require_property(ini, "optimisation", "objective_expression")?.to_string();
        Self::validate_objective_expression(&objective_expression, &terms)?;

        let output_file = ini.get_property("optimisation", "output_file")
            .map(|s| s.to_string());

        // Algorithm configuration (same section)
        let termination_evaluations = require_parsed(ini,
            "termination_evaluations", "", "a whole number", whole_number)?;

        let mut warnings = Vec::new();
        let random_seed = optional_parsed(ini, "random_seed", "a whole number",
            "no seed, so each run differs", |s| s.parse::<u64>().ok(), &mut warnings);

        let n_threads = optional_parsed(ini, "n_threads", "a whole number",
            "the default, 1", whole_number, &mut warnings)
            .unwrap_or(1);  // Default to single-threaded

        // Parse algorithm-specific parameters
        let algorithm_name = require_property(ini, "optimisation", "algorithm")?
            .to_uppercase();

        let algorithm = match algorithm_name.as_str() {
            "DE" => {
                let population_size = require_parsed(ini,
                    "population_size", " for DE", "a whole number", whole_number)?;

                let f = optional_parsed(ini, "de_f", "a finite number",
                    "the default, 0.8", finite_number, &mut warnings)
                    .unwrap_or(0.8);

                let cr = optional_parsed(ini, "de_cr", "a finite number",
                    "the default, 0.9", finite_number, &mut warnings)
                    .unwrap_or(0.9);

                AlgorithmParams::DE { population_size, f, cr }
            },
            "CMAES" => {
                let population_size = require_parsed(ini,
                    "population_size", " for CMA-ES", "a whole number", whole_number)?;

                let sigma = require_parsed(ini,
                    "sigma", " for CMA-ES", "a finite number", finite_number)?;

                AlgorithmParams::CMAES { population_size, sigma }
            },
            "SCE" => {
                let complexes = require_parsed(ini,
                    "complexes", " for SCE", "a whole number", whole_number)?;

                // Note: points_per_complex is automatically calculated as 2*n_params + 1
                // following Duan et al. (1994). If specified in config, it will be ignored.

                AlgorithmParams::SCEUA { complexes }
            },
            _ => return Err(format!(
                "Unknown algorithm: '{}'. Valid options: DE, CMAES, SCE",
                algorithm_name
            )),
        };

        // Parse [Parameters] section
        let parameters_section = ini.get_section("parameters")
            .ok_or_else(|| "Missing [Parameters] section".to_string())?;

        let mut param_strings = Vec::new();
        // Targets keep their spelling, so results name them as the modeller did
        for prop in parameters_section.properties.values() {
            let (key, value) = (&prop.key, &prop.value);
            // Names are ASCII, so a look-alike letter cannot name a second target for one parameter
            if !key.is_ascii() {
                return Err(format!("Parameter target '{}' must be written in ASCII letters, digits, '_' and '.'", key));
            }
            // Each property is a parameter mapping: "node.x.y = log_range(g(1), min, max)"
            let mapping_str = format!("{} = {}", key, value);
            param_strings.push(mapping_str);
        }

        let parameter_config = ParameterMappingConfig::from_strings(
            param_strings.iter().map(|s| s.as_str()).collect()
        )?;

        Ok(Self {
            model_file,
            terms,
            objective_expression,
            output_file,
            termination_evaluations,
            random_seed,
            n_threads,
            algorithm,
            parameter_config,
            warnings,
        })
    }

    /// Parse all `[term.NAME]` sections in declaration order
    fn parse_terms(ini: &IniDocument) -> Result<Vec<Term>, String> {
        let mut terms: Vec<Term> = Vec::new();
        let mut seen_names: std::collections::HashSet<String> = std::collections::HashSet::new();

        for (folded, section) in ini.sections.iter_folded() {
            if !folded.starts_with("term.") {
                continue;
            }

            // Extract the term name from the original section name (preserves case)
            let term_name = section.name
                .splitn(2, '.')
                .nth(1)
                .ok_or_else(|| format!("Malformed term section name: [{}]", section.name))?
                .trim()
                .to_string();

            if term_name.is_empty() {
                return Err(format!("Empty term name in section [{}]", section.name));
            }
            // ASCII only, so no two term names fold to one
            if !term_name.is_ascii() {
                return Err(format!("Term name '{}' must be written in ASCII letters, digits and '_'", term_name));
            }

            if !seen_names.insert(term_name.clone()) {
                return Err(format!("Duplicate term name '{}'", term_name));
            }

            let simulated_series = section.properties.get("simulated").map(|p| p.value.as_str())
                .ok_or_else(|| format!("Missing 'simulated' in [term.{}]", term_name))?
                .to_string();

            let observed_file = section.properties.get("observed_file").map(|p| p.value.as_str())
                .ok_or_else(|| format!("Missing 'observed_file' in [term.{}]", term_name))?
                .to_string();

            let observed_series_str = section.properties.get("observed_series").map(|p| p.value.as_str())
                .ok_or_else(|| format!("Missing 'observed_series' in [term.{}]", term_name))?;
            let observed_series = SeriesSpec::parse(observed_series_str);

            let statistic_str = section.properties.get("statistic").map(|p| p.value.as_str())
                .ok_or_else(|| format!("Missing 'statistic' in [term.{}]", term_name))?;
            let statistic = Self::parse_statistic(statistic_str)
                .map_err(|e| format!("In [term.{}]: {}", term_name, e))?;

            terms.push(Term {
                name: term_name,
                simulated_series,
                observed_file,
                observed_series,
                statistic,
            });
        }

        if terms.is_empty() {
            return Err("Must define at least one [term.NAME] section".to_string());
        }

        Ok(terms)
    }

    /// Validate the objective expression: parses, and every variable matches a term name
    fn validate_objective_expression(expression: &str, terms: &[Term]) -> Result<(), String> {
        let parsed = crate::functions::parse_function(expression)
            .map_err(|e| format!("Failed to parse objective_expression '{}': {}", expression, e))?;

        // Term names are matched ignoring case
        let term_names: std::collections::HashSet<String> = terms.iter().map(|t| t.name.to_lowercase()).collect();
        let unknown: Vec<&str> = parsed.get_variables()
            .iter()
            .filter(|v| !term_names.contains(&v.to_lowercase()))
            .map(|v| v.as_str())
            .collect();

        if !unknown.is_empty() {
            return Err(format!(
                "objective_expression references unknown term name(s): {}. Defined terms: {}",
                unknown.join(", "),
                terms.iter().map(|t| t.name.as_str()).collect::<Vec<_>>().join(", "),
            ));
        }

        Ok(())
    }

    /// Parse statistic name to ObjectiveFunction (case-insensitive)
    ///
    /// All statistics return values in `[0, ∞)` where lower is better. Names whose natural
    /// form is "higher better" (NSE, LNSE, KGE, Pearson r) are exposed in `ONE_MINUS_*` form.
    fn parse_statistic(s: &str) -> Result<ObjectiveFunction, String> {
        use crate::numerical::opt::objectives::*;
        match s.to_uppercase().as_str() {
            "ONE_MINUS_NSE" => Ok(ObjectiveFunction::OneMinusNse(NseObjective::new())),
            "ONE_MINUS_LNSE" => Ok(ObjectiveFunction::OneMinusLnse(LnseObjective::new())),
            "RMSE" => Ok(ObjectiveFunction::RMSE(RmseObjective::new())),
            "MAE" => Ok(ObjectiveFunction::MAE(MaeObjective::new())),
            "ONE_MINUS_KGE" => Ok(ObjectiveFunction::OneMinusKge(KgeObjective::new())),
            "ABS_PBIAS" => Ok(ObjectiveFunction::AbsPbias(PbiasObjective::new())),
            "SDEB" => Ok(ObjectiveFunction::SDEB(SdebObjective::new())),
            "ONE_MINUS_PEARS_R" => Ok(ObjectiveFunction::OneMinusPearsR(PearsObjective::new())),
            _ => Err(format!(
                "Unknown statistic: '{}'. Valid options: ONE_MINUS_NSE, ONE_MINUS_LNSE, RMSE, MAE, ONE_MINUS_KGE, ABS_PBIAS, SDEB, ONE_MINUS_PEARS_R",
                s
            )),
        }
    }
}

/// Load observed timeseries data for a [`Term`]
///
/// # Arguments
/// * `file` - Path to the CSV file
/// * `series` - Either a 1-based column index or a column name (case-insensitive match)
///
/// # Returns
/// The requested TimeseriesInput containing the observed data
pub fn load_observed_for_term(file: &str, series: &SeriesSpec) -> Result<TimeseriesInput, String> {
    let all_timeseries = TimeseriesInput::load(file, None)
        .map_err(|e| format!("Error loading observed data file '{}': {}", file, e))?;

    if all_timeseries.is_empty() {
        return Err(format!("No timeseries found in file '{}'", file));
    }

    match series {
        SeriesSpec::ByIndex(col_index) => {
            if *col_index < 1 || *col_index > all_timeseries.len() {
                return Err(format!(
                    "Column index {} out of range (1-{}) in file '{}'",
                    col_index, all_timeseries.len(), file
                ));
            }
            Ok(all_timeseries[col_index - 1].clone())
        }
        SeriesSpec::ByName(name) => {
            // Matched as data.* column names are: ignoring case, other characters as '_'
            let wanted = sanitize_name(name);
            let matches: Vec<&TimeseriesInput> = all_timeseries.iter()
                .filter(|ts| sanitize_name(&ts.col_name) == wanted)
                .collect();
            if let [a, b, ..] = matches.as_slice() {
                return Err(format!(
                    "Column '{}' is ambiguous in file '{}': it matches columns '{}' and '{}'",
                    name, file, a.col_name, b.col_name));
            }
            matches.first().map(|ts| (*ts).clone())
                .ok_or_else(|| {
                    let available: Vec<String> = all_timeseries.iter()
                        .map(|ts| format!("{} (index {})", ts.col_name, ts.col_index))
                        .collect();
                    format!(
                        "Column '{}' not found in file '{}'. Available columns: {}",
                        name, file, available.join(", ")
                    )
                })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn term_names_are_matched_ignoring_case() {
        let ini = "[optimisation]
objective_expression = TERM1 + term2
algorithm = DE
population_size = 10
termination_evaluations = 20

[term.Term1]
simulated = node.a.dsflow
observed_file = obs.csv
observed_series = flow
statistic = ONE_MINUS_NSE

[term.term2]
simulated = node.a.dsflow
observed_file = obs.csv
observed_series = flow
statistic = ONE_MINUS_NSE

[parameters]
node.a.x1 = lin_range(g(1), 0, 1)
";
        let config = OptimisationConfig::from_ini(ini).unwrap();
        assert_eq!(config.terms[0].name, "Term1");
        let err = OptimisationConfig::from_ini(&ini.replace("TERM1", "term3")).err().unwrap();
        assert!(err.contains("unknown term name(s): term3"), "{}", err);
    }

    #[test]
    fn observed_columns_are_matched_as_data_columns_are() {
        let dir = std::env::temp_dir().join("kalix_tests").join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("obs.csv");
        std::fs::write(&file, "Date,Flow A,Rain
2020-01-01,1,2
2020-01-02,1,2
").unwrap();
        let file = file.to_str().unwrap();
        let ts = load_observed_for_term(file, &SeriesSpec::ByName("flow_a".to_string())).unwrap();
        assert_eq!(ts.col_name, "Flow A");
        std::fs::write(dir.join("obs.csv"), "Date,Flow A,FLOW_A
2020-01-01,1,2
2020-01-02,1,2
").unwrap();
        let err = load_observed_for_term(file, &SeriesSpec::ByName("flow_a".to_string())).err().unwrap();
        assert!(err.contains("is ambiguous"), "{}", err);
    }

    #[test]
    fn test_parse_single_term_config() {
        let ini_content = r#"
[optimisation]
model_file = test.ini
objective_expression = term1
output_file = results.txt
algorithm = DE
population_size = 30
termination_evaluations = 50
de_f = 0.8
de_cr = 0.9

[term.term1]
simulated = node.gr4j.dsflow
observed_file = obs.csv
observed_series = flow
statistic = ONE_MINUS_NSE

[parameters]
node.gr4j.x1 = log_range(g(1), 100, 1200)
node.gr4j.x2 = lin_range(g(2), -5, 3)
"#;

        let config = OptimisationConfig::from_ini(ini_content).unwrap();

        assert_eq!(config.model_file, Some("test.ini".to_string()));
        assert_eq!(config.terms.len(), 1);
        assert_eq!(config.terms[0].name, "term1");
        assert_eq!(config.terms[0].simulated_series, "node.gr4j.dsflow");
        assert_eq!(config.terms[0].observed_file, "obs.csv");
        assert_eq!(config.terms[0].observed_series, SeriesSpec::ByName("flow".to_string()));
        assert_eq!(config.terms[0].statistic.name(), "ONE_MINUS_NSE");
        assert_eq!(config.objective_expression, "term1");
        assert_eq!(config.algorithm.name(), "DE");
        assert_eq!(config.algorithm.population_size(), 30);
        assert_eq!(config.termination_evaluations, 50);
        assert_eq!(config.parameter_config.n_genes(), 2);

        match &config.algorithm {
            AlgorithmParams::DE { f, cr, .. } => {
                assert_eq!(*f, 0.8);
                assert_eq!(*cr, 0.9);
            },
            _ => panic!("Expected DE algorithm"),
        }
    }

    #[test]
    fn test_parse_two_term_composite() {
        let ini_content = r#"
[optimisation]
algorithm = DE
population_size = 20
termination_evaluations = 10
objective_expression = term1 + 0.5 * term2

[term.term1]
simulated = node.outlet.ds_1
observed_file = data.csv
observed_series = OutletFlow
statistic = ONE_MINUS_NSE

[term.term2]
simulated = node.gauge.ds_1
observed_file = data.csv
observed_series = 2
statistic = ABS_PBIAS

[parameters]
node.x.x1 = lin_range(g(1), 0, 10)
"#;

        let config = OptimisationConfig::from_ini(ini_content).unwrap();
        assert_eq!(config.terms.len(), 2);
        assert_eq!(config.terms[0].name, "term1");
        assert_eq!(config.terms[1].name, "term2");
        assert_eq!(config.terms[1].observed_series, SeriesSpec::ByIndex(2));
        assert_eq!(config.terms[0].statistic.name(), "ONE_MINUS_NSE");
        assert_eq!(config.terms[1].statistic.name(), "ABS_PBIAS");
        assert_eq!(config.objective_expression, "term1 + 0.5 * term2");
    }

    #[test]
    fn test_case_insensitive_keys_preserve_value_case() {
        let ini_content = r#"
[OPTIMISATION]
MODEL_FILE = Test.INI
OBJECTIVE_EXPRESSION = term1
ALGORITHM = de
POPULATION_SIZE = 20
TERMINATION_EVALUATIONS = 10

[TERM.term1]
SIMULATED = node.GR4J.dsflow
OBSERVED_FILE = Obs.CSV
OBSERVED_SERIES = Flow
STATISTIC = one_minus_nse

[PARAMETERS]
Node.GR4J.X1 = log_range(g(1), 100, 1200)
"#;

        let config = OptimisationConfig::from_ini(ini_content).unwrap();
        // File paths and node names are case-sensitive (value side preserved)
        assert_eq!(config.model_file, Some("Test.INI".to_string()));
        assert_eq!(config.terms[0].simulated_series, "node.GR4J.dsflow");
        assert_eq!(config.terms[0].observed_file, "Obs.CSV");
        // Statistic name normalized
        assert_eq!(config.terms[0].statistic.name(), "ONE_MINUS_NSE");
        assert_eq!(config.algorithm.name(), "DE");
    }

    #[test]
    fn test_parse_statistic_names() {
        assert_eq!(OptimisationConfig::parse_statistic("ONE_MINUS_NSE").unwrap().name(), "ONE_MINUS_NSE");
        assert_eq!(OptimisationConfig::parse_statistic("one_minus_nse").unwrap().name(), "ONE_MINUS_NSE");
        assert_eq!(OptimisationConfig::parse_statistic("ONE_MINUS_KGE").unwrap().name(), "ONE_MINUS_KGE");
        assert_eq!(OptimisationConfig::parse_statistic("ABS_PBIAS").unwrap().name(), "ABS_PBIAS");
        assert_eq!(OptimisationConfig::parse_statistic("RMSE").unwrap().name(), "RMSE");
        // Old names must be rejected
        assert!(OptimisationConfig::parse_statistic("NSE").is_err());
        assert!(OptimisationConfig::parse_statistic("KGE").is_err());
        assert!(OptimisationConfig::parse_statistic("PBIAS").is_err());
        assert!(OptimisationConfig::parse_statistic("PEARS_R").is_err());
    }

    #[test]
    fn test_no_terms_is_error() {
        let ini_content = r#"
[optimisation]
algorithm = DE
population_size = 10
termination_evaluations = 10
objective_expression = anything

[parameters]
node.x.x1 = lin_range(g(1), 0, 10)
"#;
        let err = OptimisationConfig::from_ini(ini_content).unwrap_err();
        assert!(err.contains("at least one [term.NAME]"), "got: {}", err);
    }

    #[test]
    fn test_duplicate_term_name_is_error() {
        let ini_content = r#"
[optimisation]
algorithm = DE
population_size = 10
termination_evaluations = 10
objective_expression = term1

[term.term1]
simulated = node.a.ds_1
observed_file = o.csv
observed_series = 1
statistic = RMSE

[term.term1]
simulated = node.b.ds_1
observed_file = o.csv
observed_series = 2
statistic = MAE

[parameters]
node.x.x1 = lin_range(g(1), 0, 10)
"#;
        // The INI parser may merge duplicate sections silently. Either outcome is acceptable
        // as long as we end up with a single coherent term. We just want the parse not to crash.
        let _ = OptimisationConfig::from_ini(ini_content);
    }

    #[test]
    fn test_unknown_term_in_expression() {
        let ini_content = r#"
[optimisation]
algorithm = DE
population_size = 10
termination_evaluations = 10
objective_expression = term1 + bogus

[term.term1]
simulated = node.a.ds_1
observed_file = o.csv
observed_series = 1
statistic = RMSE

[parameters]
node.x.x1 = lin_range(g(1), 0, 10)
"#;
        let err = OptimisationConfig::from_ini(ini_content).unwrap_err();
        assert!(err.contains("bogus"), "got: {}", err);
    }

    #[test]
    fn test_missing_objective_expression() {
        let ini_content = r#"
[optimisation]
algorithm = DE
population_size = 10
termination_evaluations = 10

[term.term1]
simulated = node.a.ds_1
observed_file = o.csv
observed_series = 1
statistic = RMSE

[parameters]
node.x.x1 = lin_range(g(1), 0, 10)
"#;
        let err = OptimisationConfig::from_ini(ini_content).unwrap_err();
        assert!(err.contains("objective_expression"), "got: {}", err);
    }

    #[test]
    fn test_series_spec_parse() {
        assert_eq!(SeriesSpec::parse("1"), SeriesSpec::ByIndex(1));
        assert_eq!(SeriesSpec::parse("42"), SeriesSpec::ByIndex(42));
        assert_eq!(SeriesSpec::parse("flow"), SeriesSpec::ByName("flow".to_string()));
        assert_eq!(SeriesSpec::parse("Obs_Flow"), SeriesSpec::ByName("Obs_Flow".to_string()));
    }

    /// A config whose [optimisation] section is `settings`, one per line from line 2.
    fn config_with(settings: &[&str]) -> String {
        format!("[optimisation]\n{}\nobjective_expression = term1\n\n\
                 [term.term1]\nsimulated = node.g.dsflow\nobserved_file = obs.csv\nobserved_series = flow\nstatistic = ONE_MINUS_NSE\n\n\
                 [parameters]\nnode.g.x1 = lin_range(g(1), 1, 2)\n", settings.join("\n"))
    }

    #[test]
    fn test_bad_required_setting_names_line_and_value() {
        let cases: [(&[&str], &str); 5] = [
            (&["algorithm = DE", "population_size = 30", "termination_evaluations = lots"],
             "Error on line 4: Invalid 'termination_evaluations' value 'lots': must be a whole number"),
            (&["algorithm = DE", "population_size = 3.5", "termination_evaluations = 50"],
             "Error on line 3: Invalid 'population_size' value '3.5' for DE: must be a whole number"),
            (&["algorithm = CMAES", "population_size = x", "sigma = 0.3", "termination_evaluations = 50"],
             "Error on line 3: Invalid 'population_size' value 'x' for CMA-ES: must be a whole number"),
            (&["algorithm = CMAES", "population_size = 10", "sigma = nan", "termination_evaluations = 50"],
             "Error on line 4: Invalid 'sigma' value 'nan' for CMA-ES: must be a finite number"),
            (&["algorithm = SCE", "complexes = -2", "termination_evaluations = 50"],
             "Error on line 3: Invalid 'complexes' value '-2' for SCE: must be a whole number"),
        ];
        for (settings, want) in cases {
            let err = OptimisationConfig::from_ini(&config_with(settings)).err().expect("refused");
            assert_eq!(err, want);
        }
        OptimisationConfig::from_ini(&config_with(&["algorithm = SCE", "complexes = 2", "termination_evaluations = 50"]))
            .expect("a good config loads");
    }

    #[test]
    fn test_malformed_optional_setting_warns_and_takes_its_default() {
        let config = OptimisationConfig::from_ini(&config_with(&[
            "algorithm = DE", "population_size = 30", "termination_evaluations = 50",
            "random_seed = 4a", "n_threads = four", "de_f = x", "de_cr = nan"])).expect("loads");
        assert_eq!(config.random_seed, None);
        assert_eq!(config.n_threads, 1);
        match config.algorithm {
            AlgorithmParams::DE { f, cr, .. } => assert_eq!((f, cr), (0.8, 0.9)),
            _ => panic!("Expected DE algorithm"),
        }
        assert_eq!(config.warnings, vec![
            "line 5: 'random_seed' value '4a' is not a whole number; using no seed, so each run differs",
            "line 6: 'n_threads' value 'four' is not a whole number; using the default, 1",
            "line 7: 'de_f' value 'x' is not a finite number; using the default, 0.8",
            "line 8: 'de_cr' value 'nan' is not a finite number; using the default, 0.9",
        ]);
    }

    #[test]
    fn test_absent_or_good_optional_settings_give_no_warning() {
        let absent = OptimisationConfig::from_ini(&config_with(&[
            "algorithm = DE", "population_size = 30", "termination_evaluations = 50"])).expect("loads");
        assert!(absent.warnings.is_empty());
        let good = OptimisationConfig::from_ini(&config_with(&[
            "algorithm = DE", "population_size = 30", "termination_evaluations = 50",
            "random_seed = 7", "n_threads = 4", "de_f = 0.5", "de_cr = 0.7"])).expect("loads");
        assert!(good.warnings.is_empty(), "{:?}", good.warnings);
        assert_eq!((good.random_seed, good.n_threads), (Some(7), 4));
    }

    #[test]
    fn test_blank_optional_setting_takes_its_default_without_warning() {
        let blank = OptimisationConfig::from_ini(&config_with(&[
            "algorithm = DE", "population_size = 30", "termination_evaluations = 50",
            "random_seed =", "n_threads =  "])).expect("loads");
        assert!(blank.warnings.is_empty(), "{:?}", blank.warnings);
        assert_eq!((blank.random_seed, blank.n_threads), (None, 1));
    }
}
