use crate::io::error::KalixIoError;
use crate::io::{oldpixie, pixie};
use crate::timeseries::Timeseries;
use crate::misc::misc_functions::{is_valid_bare_name, sanitize_name};
use std::path::Path;

/// How an input source declares itself in `[data]` — the source's identity,
/// independent of where its values come from (file vs in memory). Every variant
/// carries at least one name, so a source can *always* be rendered back to an
/// `[data]` line — there is no nameless state to guard against at render time.
#[derive(Clone, PartialEq, Eq)]
pub enum SourceOrigin {
    /// A bare alias declaration (`observed_flows =`), no file behind it.
    Alias(String),
    /// A file path with an optional alias (`climate = climate.csv`).
    File { path: String, alias: Option<String> },
}

impl SourceOrigin {
    /// The origin a `[data]` line declares, from its key and its value. The
    /// value is empty for a bare line. This is the inverse of
    /// [`ini_entry`](Self::ini_entry). A line takes one of three forms:
    ///
    /// 1. Direct file path: `./path/to/file.csv` (value empty, key is the path)
    /// 2. Aliased file path: `alias = ./path/to/file.csv`
    /// 3. Alias declaration: `alias =` (value empty, key is a bare name)
    ///
    /// Forms 1 and 3 both have an empty value, and are told apart by the key
    /// alone, never by what is on disk: a key that can be a name (a letter,
    /// then letters, digits and underscores, in any case) is a declaration,
    /// and anything else is a file path. A file with such a name is listed as
    /// `./name`. An alias is kept in lower case.
    pub fn from_data_line(key: &str, value: &str) -> Self {
        if !value.is_empty() {
            SourceOrigin::File { path: value.to_string(), alias: Some(key.to_ascii_lowercase()) }
        } else if is_valid_bare_name(key) {
            SourceOrigin::Alias(key.to_ascii_lowercase())
        } else {
            SourceOrigin::File { path: key.to_string(), alias: None }
        }
    }

    /// The user-provided alias, if any.
    pub fn alias(&self) -> Option<&str> {
        match self {
            SourceOrigin::Alias(a) => Some(a.as_str()),
            SourceOrigin::File { alias, .. } => alias.as_deref(),
        }
    }

    /// The `[data]` `key = value` pair that re-declares this source. Total by
    /// construction — every origin has a name, so there is no nameless case.
    pub fn ini_entry(&self) -> (String, String) {
        match self {
            SourceOrigin::Alias(a) => (a.clone(), String::new()),
            SourceOrigin::File { path, alias: Some(a) } => (a.clone(), path.clone()),
            SourceOrigin::File { path, alias: None } => (path.clone(), String::new()),
        }
    }
}

/// One pre-run input *source*, as declared in `[data]`. A single source can
/// expand to several data columns — each a `TimeseriesInput` — so the columns
/// live inside the source rather than being flattened into the model.
///
/// `FileDefinition` and `InMemoryDefinition` share the same `SourceOrigin` (how
/// the source is named) but are kept as distinct variants deliberately: where
/// the values come from is semantically meaningful and the two may diverge
/// later (e.g. reload-on-run behaviour, provenance).
#[derive(Clone)]
pub enum TimeseriesInputDefinition {
    /// Declared alias with no backing data yet. Rejected at configure time.
    Declaration { alias: String },
    /// Backed by a file on disk; `columns` are the loaded per-column inputs.
    FileDefinition {
        origin: SourceOrigin,
        columns: Vec<TimeseriesInput>,
    },
    /// Data supplied in memory; c.f. model_input_swap.rs.
    InMemoryDefinition {
        origin: SourceOrigin,
        columns: Vec<TimeseriesInput>,
    },
}

impl TimeseriesInputDefinition {
    /// The data columns of this source. Empty for a bare `Declaration`.
    pub fn columns(&self) -> &[TimeseriesInput] {
        match self {
            TimeseriesInputDefinition::Declaration { .. } => &[],
            TimeseriesInputDefinition::FileDefinition { columns, .. } => columns,
            TimeseriesInputDefinition::InMemoryDefinition { columns, .. } => columns,
        }
    }

    /// How this source declares itself in `[data]`. Two sources with the same
    /// origin are the same `[data]` line, wherever their values come from.
    pub fn origin(&self) -> SourceOrigin {
        match self {
            TimeseriesInputDefinition::Declaration { alias } => SourceOrigin::Alias(alias.clone()),
            TimeseriesInputDefinition::FileDefinition { origin, .. } => origin.clone(),
            TimeseriesInputDefinition::InMemoryDefinition { origin, .. } => origin.clone(),
        }
    }

    /// The user-provided alias for this source, if any.
    pub fn alias(&self) -> Option<&str> {
        match self {
            TimeseriesInputDefinition::Declaration { alias } => Some(alias.as_str()),
            TimeseriesInputDefinition::FileDefinition { origin, .. } => origin.alias(),
            TimeseriesInputDefinition::InMemoryDefinition { origin, .. } => origin.alias(),
        }
    }

    /// The `[data]` `key = value` pair that re-declares this source. The
    /// single place the source->INI mapping is defined, so serialization stays
    /// in lock-step with parsing.
    pub fn ini_entry(&self) -> (String, String) {
        match self {
            TimeseriesInputDefinition::Declaration { alias } => (alias.clone(), String::new()),
            // Both definitions delegate to their origin — an in-memory source
            // still declares the file it stands in for, keeping the INI the
            // complete manifest.
            TimeseriesInputDefinition::FileDefinition { origin, .. } => origin.ini_entry(),
            TimeseriesInputDefinition::InMemoryDefinition { origin, .. } => origin.ini_entry(),
        }
    }

    /// Rejects a source with a series that has no rows, or no timestep (step 0:
    /// one CSV row, or a Pixie index giving 0).
    pub fn check_has_timestep(&self) -> Result<(), String> {
        let (name, columns) = match self {
            TimeseriesInputDefinition::Declaration { .. } => return Ok(()),
            TimeseriesInputDefinition::FileDefinition { origin: SourceOrigin::File { path, alias: Some(alias) }, columns } =>
                (format!("'{}' ({})", alias, path), columns),
            TimeseriesInputDefinition::FileDefinition { origin, columns } =>
                (format!("'{}'", origin.ini_entry().0), columns),
            TimeseriesInputDefinition::InMemoryDefinition { origin, columns } =>
                (format!("'{}' (supplied in memory)", origin.ini_entry().0), columns),
        };
        // Name the series only when some of the source's series pass (Pixie series are independent).
        let reject = |bad: &dyn Fn(&Timeseries) -> bool, what: &str| match columns.iter().find(|c| bad(&c.timeseries)) {
            None => Ok(()),
            Some(_) if columns.iter().all(|c| bad(&c.timeseries)) => Err(format!("Input {} {}", name, what)),
            Some(c) => Err(format!("Series '{}' of input {} {}", c.col_name, name, what)),
        };
        reject(&|ts| ts.len() == 0, "has no data")?;
        reject(&|ts| ts.len() == 1 && ts.step_size == 0,
               "has only one row; at least two are needed to infer the timestep")?;
        reject(&|ts| ts.step_size == 0, "has a timestep of 0")
    }
}


#[derive(Clone)]
#[derive(Default)]
pub struct TimeseriesInput {
    pub source_path: String,        //Probably a file path, e.g. "./0_data/flow_data.csv"
    pub source_name: String,        //Unique name for the source. Safe name can be based on the file name, e.g. "flow_data"
    pub alias: Option<String>,      //Optional user-provided alias for this source, e.g. "climate"
    pub col_index: usize,           //The index of the series in the data source (most have that concept)
    pub col_name: String,           //The name identifying the series within the source. "#1" or "GS123456_flow". Convert to safe names when matching cols.
    pub full_colindex_path: String, //This is the full name of the series within the model, using the index, e.g. "data.flow_data.#1"
    pub full_colname_path: String,  //This is the full name of the series within the model, using the column name, e.g. "data.flow_data.GS123456_flow"
    pub alias_colindex_path: Option<String>, //Alias-based reference using index, e.g. "data.climate.by_index.1"
    pub alias_colname_path: Option<String>,  //Alias-based reference using column name, e.g. "data.climate.by_name.rainfall"
    pub timeseries: Timeseries,     //The data
    pub reload_on_run: bool,        //Whether we want to reload the data for this series into the data_cache between runs
}

impl TimeseriesInput {
    pub fn new() -> TimeseriesInput {
        TimeseriesInput {
            ..Default::default()
        }
    }

    /// Reads the raw series out of an input file, dispatching on extension:
    /// `.pxy` is a Pixie file, anything else is CSV (a `.csv.zip` or
    /// `.csv.gz` is decompressed transparently inside `read_ts`).
    ///
    /// The dispatch lives here rather than at the `[data]` reader because every
    /// input path in the engine — `[data]`, and the optimiser's `observed_file`
    /// — funnels through `load`, so one dispatch covers them all.
    ///
    /// The old Pixie pair (`.pxt` and `.pxb`) is refused by name, with the
    /// conversion to run. Read as CSV it would fail on its first row instead.
    fn read_source(file_path: &str) -> Result<Vec<Timeseries>, KalixIoError> {
        if pixie::is_pixie_path(file_path) {
            let file = pixie::PixieFile::open(file_path)?;
            // A reader shows what such a file holds. A model is not run on it,
            // because data that stops early would go unnoticed.
            if file.incomplete_bytes() > 0 {
                return Err(KalixIoError::Parse(format!(
                    "'{file_path}' ends inside a record, so the write that made it did not finish. \
                     Its last {} bytes are part of that record. \
                     kalix list shows what it holds, and kalix convert writes that to a whole file",
                    file.incomplete_bytes()
                )));
            }
            return file.read_all().map_err(KalixIoError::from);
        }
        if oldpixie::is_old_pixie_path(file_path) {
            return Err(KalixIoError::Parse(oldpixie::read_refusal(file_path)));
        }
        crate::io::csv_io::read_ts(file_path)
    }

    /// Loads the timeseries data file. A successful result contains a vector
    /// of TimeseriesInput structs (not just Timeseries).
    ///
    /// # Arguments
    /// * `file_path` - Path to the data file to load: a CSV or a Pixie file
    /// * `alias` - Optional user-provided alias for this file (e.g., "climate" instead of "climate_data_2020_csv")
    pub fn load(file_path: &str, alias: Option<&str>) -> Result<Vec<TimeseriesInput>, KalixIoError> {
        let vts = Self::read_source(file_path)
            .map_err(|e| e.with_context(&format!("Error reading {}: ", file_path)))?;

        // The source name is the sanitized file name, Pixie included.
        let source_name = sanitize_name(
            Path::new(file_path)
                .file_name()
                .and_then(|n| n.to_str())
                .ok_or_else(|| {
                    KalixIoError::Io(format!("Input path has no file name: {}", file_path))
                })?,
        );

        let mut vinputts: Vec<TimeseriesInput> = vec![];

        // Create an object for each and add it
        for i in 0..vts.len() {
            let mut inputts = TimeseriesInput::new();
            let col_name = vts[i].name.clone();
            let col_index = i + 1;
            inputts.source_path = file_path.to_string();

            // Sanitize the column name
            let col_name_sanitized = sanitize_name(&col_name);

            inputts.source_name = source_name.clone();
            inputts.col_index = col_index;
            inputts.col_name = col_name.clone();

            inputts.full_colname_path = format!("data.{}.by_name.{}", source_name, col_name_sanitized);
            inputts.full_colindex_path = format!("data.{}.by_index.{}", source_name, col_index);

            if let Some(alias_str) = alias {
                let alias_sanitized = sanitize_name(alias_str);
                inputts.alias = Some(alias_sanitized.clone());
                inputts.alias_colname_path = Some(format!("data.{}.by_name.{}", alias_sanitized, col_name_sanitized));
                inputts.alias_colindex_path = Some(format!("data.{}.by_index.{}", alias_sanitized, col_index));
            }

            inputts.timeseries = vts[i].clone();
            inputts.reload_on_run = false;
            vinputts.push(inputts);
        }
        Ok(vinputts)
    }


    /// Returns the length of the contained timeseries.
    pub fn len(&self) -> usize {
        self.timeseries.len()
    }

    /// Prints the name (full_colname_path) and length of the contained timeseries
    /// to stdout.
    pub fn print(&self) {
        println!("{}: {}", self.full_colname_path, self.len());
    }
}
