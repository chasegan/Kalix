//! A patch keeps every input it does not name, and `reload_data` reads the
//! files again (ADR-0040).

use crate::io::ini_model_io::IniModelIO;
use crate::io::model_input_swap::{reload_data, set_input, InMemoryColumn};
use crate::io::model_patch::{patch_delete, patch_merge, patch_replace};
use crate::model::Model;
use crate::tid::utils::wrap_to_u64;
use crate::timeseries_input::TimeseriesInputDefinition;
use std::path::PathBuf;

const DAY: u64 = 86_400;

/// A folder of this test's own, holding two data files it may rewrite.
struct Files(PathBuf);

impl Files {
    fn new(test_name: &str) -> Self {
        let dir = std::env::temp_dir().join("kalix_patch_keeps_inputs").join(test_name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let files = Files(dir);
        files.write("rain.csv", "flow", 1.0);
        files.write("other.csv", "flow", 100.0);
        files
    }

    /// Five days from 2000-01-01, every value `value`, in one column.
    fn write(&self, name: &str, column: &str, value: f64) {
        let rows: String = (1..=5).map(|day| format!("2000-01-0{day},{value}\n")).collect();
        std::fs::write(self.0.join(name), format!("Date,{column}\n{rows}")).unwrap();
    }

    /// A model with one input per `[data]` line, each read by its own node.
    fn model(&self, data_lines: &[&str], references: &[&str]) -> Model {
        let nodes: String = references.iter().enumerate().map(|(i, reference)| format!(
            "[node.n{i}]\ntype = inflow\nloc = {i}, 0\ninflow = {reference}\n\n")).collect();
        let outputs: String = (0..references.len()).map(|i| format!("node.n{i}.dsflow\n")).collect();
        let text = format!(
            "[kalix]\nstart = 2000-01-01\nend = 2000-01-05\n\n[const]\nk = 1\n\n[data]\n{}\n\n{nodes}[outputs]\n{outputs}",
            data_lines.join("\n"));
        IniModelIO::read_model_string_with_working_directory(&text, Some(self.0.clone())).unwrap()
    }
}

/// The first value each input holds, in `[data]` order. `None` for an alias
/// declared with no data.
fn held(model: &Model) -> Vec<Option<f64>> {
    model.input_sources.iter()
        .map(|source| source.columns().first().map(|column| column.timeseries.values[0]))
        .collect()
}

fn supply(model: &mut Model, alias: &str, value: f64) {
    let column = InMemoryColumn { name: "flow".to_string(), values: vec![value; 5] };
    set_input(model, alias, wrap_to_u64(946_684_800), DAY, vec![column]).unwrap();
}

/// The sum of each output over the run.
fn run(model: &Model) -> Vec<f64> {
    let mut model = model.clone_for_new_model();
    model.configure().unwrap();
    model.run().unwrap();
    model.outputs.clone().iter().map(|name| {
        let idx = model.data_cache.get_existing_series_idx(name).unwrap();
        model.data_cache.series(idx).values.iter().sum()
    }).collect()
}

const UNRELATED: &str = "[const]\nk = 2\n";

#[test]
fn a_patch_that_leaves_data_alone_does_not_read_the_files_again() {
    let files = Files::new("leaves_data_alone");
    let model = files.model(&["./rain.csv", "other = ./other.csv"],
        &["data.rain_csv.by_name.flow", "data.other.by_name.flow"]);
    assert_eq!(held(&model), [Some(1.0), Some(100.0)]);

    // Both files change on disk. The patched model still holds what was read.
    files.write("rain.csv", "flow", 2.0);
    files.write("other.csv", "flow", 200.0);
    let patched = patch_merge(&model, UNRELATED).unwrap();
    assert_eq!(held(&patched), [Some(1.0), Some(100.0)]);
    assert_eq!(run(&patched), [5.0, 500.0]);
}

#[test]
fn a_patch_reads_the_inputs_it_names_and_keeps_the_rest() {
    let files = Files::new("names_one_line");
    let model = files.model(&["./rain.csv", "other = ./other.csv"],
        &["data.rain_csv.by_name.flow", "data.other.by_name.flow"]);
    files.write("rain.csv", "flow", 2.0);
    files.write("third.csv", "flow", 300.0);

    // `other` is named, with a different file. rain.csv is not named.
    let patched = patch_merge(&model, "[data]\nother = ./third.csv\n").unwrap();
    assert_eq!(held(&patched), [Some(1.0), Some(300.0)]);

    // Naming a line reads its file, though the line says nothing new.
    files.write("third.csv", "flow", 301.0);
    let again = patch_merge(&patched, "[data]\nOther = ./third.csv\n").unwrap();
    assert_eq!(held(&again), [Some(1.0), Some(301.0)]);

    // So does naming a line with no alias.
    let unaliased = patch_merge(&again, "[data]\n./rain.csv\n").unwrap();
    assert_eq!(held(&unaliased), [Some(2.0), Some(301.0)]);

    // A line the patch adds is read.
    let added = patch_merge(&patched, "[data]\nextra = ./other.csv\n").unwrap();
    assert_eq!(held(&added), [Some(1.0), Some(300.0), Some(100.0)]);
}

/// The section is found however its header is written.
#[test]
fn a_data_header_in_any_case_names_its_lines() {
    let files = Files::new("header_in_any_case");
    let model = files.model(&["rain = ./rain.csv"], &["data.rain.by_name.flow"]);
    for header in ["[DATA]", "[ Data ]", "[data]  # the inputs"] {
        files.write("rain.csv", "flow", 2.0);
        let patched = patch_merge(&model, &format!("{header}\nrain = ./rain.csv\n")).unwrap();
        assert_eq!(held(&patched), [Some(2.0)], "{header}");
        files.write("rain.csv", "flow", 1.0);
    }
}

/// A patch that takes away a line a node still refers to is refused, and the
/// model keeps its inputs.
#[test]
fn a_patch_that_removes_the_data_a_node_needs_is_refused() {
    let files = Files::new("removes_needed_data");
    let mut model = files.model(&["rain = ./rain.csv"], &["data.rain.by_name.flow"]);
    supply(&mut model, "rain", 7.0);
    let refused = |result: Result<Model, crate::io::model_patch::PatchError>| match result {
        Ok(_) => panic!("the patch was accepted"),
        Err(e) => e.to_string(),
    };
    for error in [
        refused(patch_delete(&model, "[data]\n", false)),
        refused(patch_replace(&model, "[data]\nother = ./other.csv\n")),
    ] {
        assert!(error.contains("data.rain.by_name.flow") && error.contains("not found"), "{error}");
    }
    assert_eq!(held(&model), [Some(7.0)]);
}

/// Replacing the section names every line in it.
#[test]
fn replacing_the_data_section_reads_every_file_it_lists() {
    let files = Files::new("replaces_the_section");
    let model = files.model(&["./rain.csv", "other = ./other.csv"],
        &["data.rain_csv.by_name.flow", "data.other.by_name.flow"]);
    files.write("rain.csv", "flow", 2.0);
    files.write("other.csv", "flow", 200.0);

    let patched = patch_replace(&model, "[data]\n./rain.csv\nother = ./other.csv\n").unwrap();
    assert_eq!(held(&patched), [Some(2.0), Some(200.0)]);
}

/// The defect this rule fixes: data supplied over an aliased file was
/// replaced by the file's on the next patch, with no error.
#[test]
fn a_patch_keeps_data_supplied_over_a_file() {
    let files = Files::new("supplied_over_a_file");
    let mut model = files.model(&["rain = ./rain.csv"], &["data.rain.by_name.flow"]);
    supply(&mut model, "rain", 7.0);
    assert_eq!(held(&model), [Some(7.0)]);

    let patched = patch_merge(&model, UNRELATED).unwrap();
    assert_eq!(held(&patched), [Some(7.0)]);
    assert!(matches!(patched.input_sources[0], TimeseriesInputDefinition::InMemoryDefinition { .. }));
    assert_eq!(run(&patched), [35.0]);
    // The text still names the file the data stands in for.
    assert!(IniModelIO::model_to_string(&patched).contains("rain = ./rain.csv"));

    // Naming the line goes back to the file: the one it names, or another.
    let back = patch_merge(&patched, "[data]\nrain = ./rain.csv\n").unwrap();
    assert_eq!(held(&back), [Some(1.0)]);
    assert!(matches!(back.input_sources[0], TimeseriesInputDefinition::FileDefinition { .. }));
    let repointed = patch_merge(&patched, "[data]\nrain = ./other.csv\n").unwrap();
    assert_eq!(held(&repointed), [Some(100.0)]);
}

#[test]
fn a_patch_keeps_data_supplied_for_a_bare_alias_and_keeps_an_unfilled_one() {
    let files = Files::new("bare_aliases");
    let mut model = files.model(&["filled =", "unfilled ="], &["data.filled.by_name.flow"]);
    supply(&mut model, "filled", 9.0);

    let patched = patch_merge(&model, UNRELATED).unwrap();
    assert_eq!(held(&patched), [Some(9.0), None]);
    assert!(matches!(patched.input_sources[1], TimeseriesInputDefinition::Declaration { .. }));

    // Naming the bare alias declares it afresh, with no data.
    let named = patch_merge(&patched, "[data]\nfilled =\n").unwrap();
    assert_eq!(held(&named), [None, None]);
}

#[test]
fn a_patched_model_runs_as_the_patched_text_read_afresh() {
    let files = Files::new("runs_as_read_afresh");
    let model = files.model(&["./rain.csv", "other = ./other.csv"],
        &["const.k * data.rain_csv.by_name.flow", "data.other.by_name.flow"]);
    let patched = patch_merge(&model, UNRELATED).unwrap();
    let text = IniModelIO::model_to_string(&patched);
    let afresh = IniModelIO::read_model_string_with_working_directory(&text, Some(files.0.clone())).unwrap();
    assert_eq!(run(&patched), run(&afresh));
    assert_eq!(run(&patched), [10.0, 500.0]);
}

#[test]
fn a_refused_patch_leaves_the_model_and_its_inputs() {
    let files = Files::new("refused_patch");
    let mut model = files.model(&["rain = ./rain.csv"], &["data.rain.by_name.flow"]);
    supply(&mut model, "rain", 7.0);
    assert!(patch_merge(&model, "[data]\nrain = ./no_such_file.csv\n").is_err());
    assert!(patch_merge(&model, "[node.n0]\ninflow = data.rain.by_name.no_such_column\n").is_err());
    assert_eq!(held(&model), [Some(7.0)]);
}

#[test]
fn reload_data_reads_the_files_again_and_leaves_supplied_data() {
    let files = Files::new("reload");
    let mut model = files.model(&["./rain.csv", "other = ./other.csv", "bare ="],
        &["data.rain_csv.by_name.flow", "data.other.by_name.flow", "data.bare.by_name.flow"]);
    supply(&mut model, "other", 7.0);
    supply(&mut model, "bare", 9.0);
    files.write("rain.csv", "flow", 2.0);
    files.write("other.csv", "flow", 200.0);

    // Nothing is read until asked.
    assert_eq!(held(&model), [Some(1.0), Some(7.0), Some(9.0)]);
    let reloaded = reload_data(&model).unwrap();
    assert_eq!(held(&reloaded), [Some(2.0), Some(7.0), Some(9.0)]);
    assert_eq!(run(&reloaded), [10.0, 35.0, 45.0]);
    // The model it was made from is as it was.
    assert_eq!(held(&model), [Some(1.0), Some(7.0), Some(9.0)]);
}

#[test]
fn reload_data_keeps_what_a_patch_changed() {
    let files = Files::new("reload_after_patch");
    let model = files.model(&["./rain.csv"], &["const.k * data.rain_csv.by_name.flow"]);
    let patched = patch_merge(&model, UNRELATED).unwrap();
    files.write("rain.csv", "flow", 2.0);
    let reloaded = reload_data(&patched).unwrap();
    assert_eq!(run(&reloaded), [20.0]);
}

#[test]
fn reload_data_is_refused_when_a_file_is_gone_or_has_lost_a_series() {
    let files = Files::new("reload_refused");
    let model = files.model(&["./rain.csv"], &["data.rain_csv.by_name.flow"]);

    files.write("rain.csv", "renamed", 2.0);
    let error = reload_data(&model).err().expect("a file without the series is refused");
    assert!(error.to_string().contains("flow"), "{error}");

    std::fs::remove_file(files.0.join("rain.csv")).unwrap();
    assert!(reload_data(&model).is_err());
    assert_eq!(held(&model), [Some(1.0)]);
}

/// A reloaded model is rebuilt, so it holds nothing from an earlier run. The
/// file here becomes shorter, and the model has no end date of its own.
#[test]
fn reload_data_after_a_run_holds_no_results_from_that_run() {
    let files = Files::new("reload_after_a_run");
    let text = "[kalix]\n\n[data]\n./rain.csv\n\n[node.n0]\ntype = inflow\nloc = 0, 0\n\
                inflow = data.rain_csv.by_name.flow\n\n[outputs]\nnode.n0.dsflow\n";
    let mut model = IniModelIO::read_model_string_with_working_directory(text, Some(files.0.clone())).unwrap();
    model.configure().unwrap();
    model.run().unwrap();
    let recorded = |model: &Model| {
        let idx = model.data_cache.get_existing_series_idx("node.n0.dsflow").unwrap();
        model.data_cache.series(idx).values.clone()
    };
    assert_eq!(recorded(&model), [1.0; 5]);

    // Three days now, where there were five.
    std::fs::write(files.0.join("rain.csv"), "Date,flow\n2000-01-01,2\n2000-01-02,2\n2000-01-03,2\n").unwrap();
    let mut reloaded = reload_data(&model).unwrap();
    assert!(!reloaded.configured);
    reloaded.configure().unwrap();
    reloaded.run().unwrap();
    assert_eq!(recorded(&reloaded), [2.0; 3]);
}

#[test]
fn reload_data_is_refused_for_a_model_with_no_text() {
    assert!(reload_data(&Model::new()).is_err());
}
