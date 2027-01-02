//! The `[kalix]` start and end are written the same before and after a run.
//!
//! A timestamp is written as a bare date only when it is midnight (ADR-0012
//! §2). Which form is written depends on the value alone, and not on the
//! timestep, which a model does not know until it is configured.

use crate::io::ini_model_io::IniModelIO;
use crate::io::ini_model_io_versions::ini_doc_model_io_0_0_1::render_canonical_0_0_1;
use crate::model::Model;
use std::path::PathBuf;

// Daily data at midnight and at 9am on 1-5 Jan 2020, and hourly data on 1 Jan 2020.
const DIR: &str = "./src/tests/example_models/9";

/// A one-inflow model on `data_file`, with `start` and `end` lines as given.
fn source(data_file: &str, start: &str, end: &str) -> String {
    let alias = data_file.replace('.', "_");
    format!("\
[kalix]
{start}
{end}

[data]
./{data_file}

[node.in]
type = inflow
loc = 0, 0
inflow = data.{alias}.by_name.flow
ds_1 = bh

[node.bh]
type = blackhole
loc = 0, 100
")
}

fn load(text: &str) -> Model {
    IniModelIO::read_model_string_with_working_directory(text, Some(PathBuf::from(DIR))).unwrap()
}

/// The start and end as a canonical save writes them.
fn canonical_dates(model: &Model) -> (String, String) {
    let doc = render_canonical_0_0_1(model);
    (doc.get_property("kalix", "start").unwrap().to_string(),
     doc.get_property("kalix", "end").unwrap().to_string())
}

/// (data file, start line, end line, canonical start, canonical end)
const CASES: &[(&str, &str, &str, &str, &str)] = &[
    // Daily at midnight, written as bare dates.
    ("inflow_midnight.csv", "start = 2020-01-02", "end = 2020-01-04",
        "2020-01-02", "2020-01-04"),
    // Daily at midnight, written with the time, and laid out by hand.
    ("inflow_midnight.csv", "Start   =   2020-01-02T00:00:00   # the start", "END = 2020-01-04T00:00:00",
        "2020-01-02", "2020-01-04"),
    // Daily at 9am.
    ("inflow_9am.csv", "start = 2020-01-02T09:00:00", "end = 2020-01-04T09:00:00",
        "2020-01-02T09:00:00", "2020-01-04T09:00:00"),
    // Hourly, starting at midnight, written either way.
    ("inflow_hourly.csv", "start = 2020-01-01T00:00:00", "end = 2020-01-01T05:00:00",
        "2020-01-01", "2020-01-01T05:00:00"),
    ("inflow_hourly.csv", "start = 2020-01-01", "end = 2020-01-01T05:00:00",
        "2020-01-01", "2020-01-01T05:00:00"),
];

#[test]
fn the_text_is_the_same_before_and_after_a_run() {
    for &(data_file, start, end, _, _) in CASES {
        let text = source(data_file, start, end);
        let mut model = load(&text);
        assert_eq!(IniModelIO::model_to_string(&model), text, "at load: {start}");

        model.configure().unwrap();
        model.run().unwrap();
        assert_eq!(IniModelIO::model_to_string(&model), text, "after a run: {start}");
    }
}

#[test]
fn a_canonical_save_writes_a_bare_date_only_at_midnight_run_or_not() {
    for &(data_file, start, end, canonical_start, canonical_end) in CASES {
        let mut model = load(&source(data_file, start, end));
        let expected = (canonical_start.to_string(), canonical_end.to_string());
        assert_eq!(canonical_dates(&model), expected, "at load: {start}");

        model.configure().unwrap();
        model.run().unwrap();
        assert_eq!(canonical_dates(&model), expected, "after a run: {start}");
    }
}

#[test]
fn a_canonical_save_reloads_to_the_same_period() {
    for &(data_file, start, end, _, _) in CASES {
        let model = load(&source(data_file, start, end));
        let (canonical_start, canonical_end) = canonical_dates(&model);
        let reloaded = load(&source(data_file,
            &format!("start = {canonical_start}"), &format!("end = {canonical_end}")));
        assert_eq!(reloaded.configuration.specified_sim_start_timestamp,
            model.configuration.specified_sim_start_timestamp, "{start}");
        assert_eq!(reloaded.configuration.specified_sim_end_timestamp,
            model.configuration.specified_sim_end_timestamp, "{end}");
    }
}
