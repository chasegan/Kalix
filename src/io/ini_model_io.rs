use crate::timeseries_input::TimeseriesInputDefinition;
use crate::model::Model;
use crate::io::custom_ini_parser::IniDocument;
use crate::io::error::KalixIoError;
use crate::io::ini_model_io_versions::ini_doc_model_io_0_0_1::{ini_doc_to_model_0_0_1, model_to_ini_doc_0_0_1};

/// Namespace for INI model I/O. Carries no state -- every method is a pure
/// function grouped here for discoverability (`IniModelIO::read_model_file(...)`).
pub struct IniModelIO;

impl IniModelIO {
    /// Parses a hydrological model from a file.
    ///
    /// This function takes an INI-formatted file containing a complete model definition
    /// and converts it into a Model object. The format must follow the Kalix model
    /// specification.
    ///
    /// # Arguments
    ///
    /// * `path` - A string slice containing the path to the model file.
    ///
    /// # Returns
    ///
    /// * `Ok(Model)` - Successfully parsed and validated model ready for simulation
    /// * `Err(String)` - Error message describing parsing failure, validation error, or
    ///   unsupported format version.
    pub fn read_model_file(path: &str) -> Result<Model, KalixIoError> {
        // Read file content
        let content = std::fs::read_to_string(path)
            .map_err(|e| KalixIoError::Io(format!("Failed to read file '{}': {}", path, e)))?;

        // Convert to absolute path and extract the directory containing the model file
        let abs_path = std::path::Path::new(path)
            .canonicalize()
            .unwrap_or_else(|_| {
                // If canonicalize fails, try to make it absolute manually
                let path_obj = std::path::Path::new(path);
                if path_obj.is_absolute() {
                    path_obj.to_path_buf()
                } else {
                    std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from(".")).join(path)
                }
            });

        let model_dir = abs_path
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| std::path::PathBuf::from("."));

        // Parse the model with the working directory set BEFORE loading any data
        // This allows relative paths in the INI to be resolved correctly
        let model = Self::read_model_string_with_working_directory(content.as_str(), Some(model_dir))?;

        Ok(model)
    }

    /// Parses a hydrological model from a string.
    ///
    /// This function takes an INI-formatted string containing a complete model definition
    /// and converts it into a Model object. The format must follow the Kalix model
    /// specification.
    ///
    /// # Arguments
    ///
    /// * `ini_string` - A string slice containing the complete INI-formatted model definition
    ///
    /// # Returns
    ///
    /// * `Ok(Model)` - Successfully parsed and validated model ready for simulation
    /// * `Err(String)` - Error message describing parsing failure, validation error, or
    ///   unsupported format version.
    pub fn read_model_string(ini_string: &str) -> Result<Model, KalixIoError> {
        Self::read_model_string_with_working_directory(ini_string, None)
    }

    /// Parses a hydrological model from a string with a specified working directory.
    ///
    /// # Arguments
    ///
    /// * `ini_string` - A string slice containing the complete INI-formatted model definition
    /// * `working_directory` - Optional working directory for resolving relative paths
    ///
    /// # Returns
    ///
    /// * `Ok(Model)` - Successfully parsed and validated model ready for simulation
    /// * `Err(String)` - Error message describing parsing failure, validation error, or
    ///   unsupported format version.
    pub fn read_model_string_with_working_directory(ini_string: &str, working_directory: Option<std::path::PathBuf>) -> Result<Model, KalixIoError> {
        let ini_doc = IniDocument::parse(ini_string).map_err(KalixIoError::Parse)?;
        Self::ini_doc_to_model_with_working_directory(ini_doc, working_directory)
    }

    /// Rebuilds a loaded model from new text.
    ///
    /// The text is parsed in full and a new model is built from it, in
    /// `previous`'s working directory. `inputs` are the inputs the new model
    /// may take in place of reading their files: each is taken as it is when
    /// `ini_string` has its `[data]` line, and any other line is read from
    /// its file (ADR-0040 §1, §2). A patch passes the inputs of `previous` that it
    /// does not name. `reload_data` passes all of them, with the files read
    /// again.
    pub(crate) fn rebuild_model(
        previous: &Model,
        ini_string: &str,
        inputs: &[&TimeseriesInputDefinition],
    ) -> Result<Model, KalixIoError> {
        let ini_doc = IniDocument::parse(ini_string).map_err(KalixIoError::Parse)?;
        Self::ini_doc_to_model_offered_inputs(ini_doc, Some(previous.working_directory.clone()), inputs)
    }

    /// Converts an ini document to a hydrological model.
    ///
    /// # Arguments
    ///
    /// * `ini_doc` - A Result struct containing a Hashmap representing the ini string parsed
    /// into major sections (for the Ok variant) or a String representing the parsing error (for
    /// the Err variant).
    ///
    /// # Returns
    ///
    /// * `Ok(Model)` - Successfully parsed and validated model ready for simulation
    /// * `Err(String)` - Error message describing parsing failure, validation error, or
    ///   unsupported format version.
    pub fn ini_doc_to_model(ini_doc: IniDocument) -> Result<Model, KalixIoError> {
        Self::ini_doc_to_model_with_working_directory(ini_doc, None)
    }

    /// Converts an ini document to a hydrological model with a specified working directory.
    ///
    /// # Arguments
    ///
    /// * `ini_doc` - A Result struct containing a Hashmap representing the ini string parsed
    /// into major sections (for the Ok variant) or a String representing the parsing error (for
    /// the Err variant).
    /// * `working_directory` - Optional working directory for resolving relative paths
    ///
    /// # Returns
    ///
    /// * `Ok(Model)` - Successfully parsed and validated model ready for simulation
    /// * `Err(String)` - Error message describing parsing failure, validation error, or
    ///   unsupported format version.
    pub fn ini_doc_to_model_with_working_directory(ini_doc: IniDocument, working_directory: Option<std::path::PathBuf>) -> Result<Model, KalixIoError> {
        Self::ini_doc_to_model_offered_inputs(ini_doc, working_directory, &[])
    }

    /// Converts an ini document to a model that may take the inputs in
    /// `offered_inputs` in place of reading their files. See
    /// [`rebuild_model`](Self::rebuild_model).
    fn ini_doc_to_model_offered_inputs(
        ini_doc: IniDocument,
        working_directory: Option<std::path::PathBuf>,
        offered_inputs: &[&TimeseriesInputDefinition],
    ) -> Result<Model, KalixIoError> {

        // Read kalix software version and model ini version
        let software_version = env!("KALIX_VERSION");
        let ini_version = ini_doc.get_property("kalix", "version")
            .unwrap_or(&"no-version".to_string())
            .to_string();

        // Use appropriate interpreter for given ini format version
        if (ini_version == software_version) ||
            (ini_version == "no-version") {
            // Use main reader function
            ini_doc_to_model_0_0_1(ini_doc, working_directory, offered_inputs)
        } else {
            // Abort with error message
            Err(KalixIoError::Validate(format!("Wrong version! Kalix version = {}, but model specifies version = {}.", software_version, ini_version)))
        }
    }

    /// Convert a Model to an INI string
    pub fn model_to_string(model: &Model) -> String {
        // Get the ini doc
        let ini_doc = model_to_ini_doc_0_0_1(model);

        // Convert to string
        ini_doc.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model_ini() -> &'static str {
        "[kalix]\n\
         start = 2000-01-01T00:00:00\n\
         end = 2000-01-10T00:00:00\n\
         \n\
         [node.bh]\n\
         type = blackhole\n\
         loc = 1, 2\n"
    }

    #[test]
    fn read_model_string_missing_input_file_is_io_error() {
        let ini = format!(
            "[kalix]\n\
             start = 2000-01-01T00:00:00\n\
             end = 2000-01-10T00:00:00\n\
             \n\
             [data]\n\
             ./does_not_exist_{}.csv\n\
             \n\
             [node.bh]\n\
             type = blackhole\n\
             loc = 1, 2\n",
            "kalix_ini_model_io_test"
        );

        let result = IniModelIO::read_model_string(&ini);
        match result {
            Ok(_) => panic!("expected an error, got Ok"),
            Err(KalixIoError::Io(_)) => {}
            Err(other) => panic!("expected KalixIoError::Io, got {:?}", other),
        }
    }

    #[test]
    fn read_model_string_malformed_ini_is_parse_error() {
        let result = IniModelIO::read_model_string("not valid ini [[[");
        match result {
            Ok(_) => panic!("expected an error, got Ok"),
            Err(KalixIoError::Parse(_)) => {}
            Err(other) => panic!("expected KalixIoError::Parse, got {:?}", other),
        }
    }

    #[test]
    fn read_model_file_missing_path_is_io_error() {
        let result = IniModelIO::read_model_file("does_not_exist_kalix_ini_model_io_test.ini");
        match result {
            Ok(_) => panic!("expected an error, got Ok"),
            Err(KalixIoError::Io(_)) => {}
            Err(other) => panic!("expected KalixIoError::Io, got {:?}", other),
        }
    }

    #[test]
    fn read_model_string_valid_model_loads() {
        assert!(IniModelIO::read_model_string(model_ini()).is_ok());
    }

    /// Issue #142: a trailing comment on a node header must not swallow the node.
    #[test]
    fn read_model_string_accepts_comment_after_section_header() {
        let ini = model_ini().replace("[node.bh]", "[node.bh]  # the sink");
        let model = IniModelIO::read_model_string(&ini).expect("header comment is legal");
        assert_eq!(model.nodes.len(), 1);
        assert!(model.ini_document.as_ref().unwrap().has_section("node.bh"));
    }

    /// Inline comments on [outputs] list items are not part of the output name.
    #[test]
    fn read_model_string_strips_comment_from_outputs_item() {
        let ini = format!("{}\n[outputs]\nnode.bh.dsflow   # what leaves\n", model_ini());
        let model = IniModelIO::read_model_string(&ini).expect("outputs comment is legal");
        assert_eq!(model.outputs, vec!["node.bh.dsflow".to_string()]);
    }

    /// A result listed twice in [outputs] is recorded once, not refused.
    #[test]
    fn read_model_string_keeps_a_repeated_output_once() {
        let ini = format!("{}\n[outputs]\nnode.bh.dsflow\nnode.bh.usflow\nnode.bh.dsflow\n", model_ini());
        let model = IniModelIO::read_model_string(&ini).expect("a repeated output is not an error");
        assert_eq!(model.outputs, vec!["node.bh.dsflow".to_string(), "node.bh.usflow".to_string()]);
    }

    /// A standard save lists the result once and keeps the comments; removing the
    /// output removes it, the dropped repeat does not bring it back.
    #[test]
    fn standard_save_drops_a_repeated_output_line_and_keeps_its_comments() {
        let ini = format!("{}\n[outputs]\nnode.bh.dsflow\n# once more\nnode.bh.dsflow  # on purpose\nnode.bh.usflow\n", model_ini());
        let mut model = IniModelIO::read_model_string(&ini).expect("a repeated output is not an error");
        model.configuration.save_method = crate::misc::configuration::SaveMethod::Standard;
        assert_eq!(IniModelIO::model_to_string(&model),
            format!("{}\n[outputs]\nnode.bh.dsflow\n# once more\nnode.bh.usflow\n", model_ini()));

        model.outputs.retain(|o| o != "node.bh.dsflow");
        let saved = IniModelIO::model_to_string(&model);
        let reloaded = IniModelIO::read_model_string(&saved).expect("saved model reloads");
        assert_eq!(reloaded.outputs, vec!["node.bh.usflow".to_string()]);
    }

    /// Writes a three-day Pixie file to a unique temp dir and returns its path.
    fn write_pixie_fixture(test_name: &str) -> std::path::PathBuf {
        use crate::io::pixie;
        use crate::timeseries::Timeseries;

        let dir = std::env::temp_dir()
            .join("kalix_tests")
            .join(format!("{}_{}", test_name, uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();

        let mut ts = Timeseries::new_daily();
        ts.name = "value".to_string();
        ts.start_timestamp =
            crate::tid::utils::date_string_to_u64_flexible("2000-01-01").unwrap().0;
        ts.values = vec![1.0, 2.0, 3.0];

        let path = dir.join("climate.pxy");
        pixie::write_file(path.to_str().unwrap(), &[&ts], pixie::Codec::DEFAULT)
            .expect("write pixie fixture");
        path
    }

    fn model_with_data_line(data_line: &str) -> String {
        format!(
            "[kalix]\n\
             start = 2000-01-01\n\
             end = 2000-01-03\n\
             \n\
             [data]\n\
             {data_line}\n\
             \n\
             [node.a]\n\
             loc = 0, 0\n\
             type = inflow\n\
             inflow = data.climate_pxy.by_name.value\n\
             ds_1 = sink\n\
             \n\
             [node.sink]\n\
             loc = 1, 1\n\
             type = blackhole\n\
             \n\
             [outputs]\n\
             node.a.dsflow\n"
        )
    }

    /// A `[data]` entry names a Pixie file by its `.pxy`.
    #[test]
    fn read_model_string_accepts_pixie_input() {
        let path = write_pixie_fixture("ini_pixie_input");
        let ini = model_with_data_line(&path.display().to_string());

        let mut model = IniModelIO::read_model_string(&ini)
            .unwrap_or_else(|e| panic!("model with Pixie input failed to load: {}", e));
        model.configure().expect("configure");
        model.run().expect("run");

        let idx = model
            .data_cache
            .get_series_idx("node.a.dsflow", false)
            .expect("output series");
        assert_eq!(model.data_cache.series(idx).sum(), 6.0);

        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    /// An old Pixie pair in `[data]` is refused by name, whichever half is
    /// named, and the message gives the conversion. It is a `Parse` error, not
    /// `Io`: nothing is wrong with the filesystem.
    #[test]
    fn read_model_string_old_pixie_pair_is_parse_error() {
        for half in ["./data/climate.pxt", "./data/climate.pxb"] {
            match IniModelIO::read_model_string(&model_with_data_line(half)) {
                Ok(_) => panic!("expected an error, got Ok"),
                Err(KalixIoError::Parse(msg)) => assert!(
                    msg.contains("kalix convert") && msg.contains("climate.pxt") && msg.contains("climate.pxy"),
                    "error should give the conversion, got: {}",
                    msg
                ),
                Err(other) => panic!("expected KalixIoError::Parse, got {:?}", other),
            }
        }
    }

    /// A Pixie file that is not there is a filesystem problem, so it stays `Io`
    /// (an `OSError` at the PyO3 boundary). A file that is there but damaged is
    /// `Parse`.
    #[test]
    fn read_model_string_pixie_errors_keep_their_kind() {
        let path = write_pixie_fixture("ini_pixie_errors");
        let ini = model_with_data_line(&path.display().to_string());

        // A file that ends inside a record is not run on, though a reader shows what it holds.
        let whole = std::fs::read(&path).unwrap();
        std::fs::write(&path, &whole[..whole.len() - 1]).unwrap();
        match IniModelIO::read_model_string(&ini) {
            Err(KalixIoError::Parse(msg)) => {
                assert!(msg.contains("climate.pxy") && msg.contains("ends inside a record"), "{msg}")
            }
            other => panic!("expected KalixIoError::Parse, got {:?}", other.map(|_| ())),
        }

        // The last byte is in a block, so its checksum no longer matches.
        let mut bytes = whole;
        *bytes.last_mut().unwrap() ^= 0xFF;
        std::fs::write(&path, &bytes).unwrap();
        match IniModelIO::read_model_string(&ini) {
            Err(KalixIoError::Parse(msg)) => assert!(msg.contains("climate.pxy"), "{msg}"),
            other => panic!("expected KalixIoError::Parse, got {:?}", other.map(|_| ())),
        }

        std::fs::remove_file(&path).unwrap();
        match IniModelIO::read_model_string(&ini) {
            Err(KalixIoError::Io(msg)) => assert!(msg.contains("climate.pxy"), "{msg}"),
            other => panic!("expected KalixIoError::Io, got {:?}", other.map(|_| ())),
        }

        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }
}
