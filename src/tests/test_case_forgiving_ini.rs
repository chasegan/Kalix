//! Section headers and keys are matched ignoring case, and keep the spelling
//! they were written with.

use crate::io::ini_model_io::IniModelIO;
use crate::io::model_patch::{patch_merge, patch_replace};
use crate::io::model_query::{get_property, list_sections};
use crate::io::optimisation_config_io::OptimisationConfig;
use crate::misc::configuration::SaveMethod;
use crate::numerical::opt::{ObjectiveFunction, Optimisable, OptimisationProblem, ParameterMappingConfig};
use crate::numerical::opt::objectives::RmseObjective;
use crate::model::Model;
use crate::timeseries::Timeseries;
use crate::timeseries_input::TimeseriesInputDefinition;

fn mixed_case_model(version: &str) -> String {
    format!(
"[Kalix]
Version = {version}
Start = 2020-01-01
End = 2020-01-05

[Acc.pools]
Accounts = name, size, initial,
           a1, 100, 20,

[Var.v]
Phase = flow
x = 2

[NODE.Src]
LOC = 0, 0  # origin
Type = inflow
Inflow = var.v.x
DS_1 = sink

[node.sink]
loc = 0, 10
type = blackhole

[Outputs]
node.src.dsflow
")
}

fn load(ini: &str) -> Model {
    IniModelIO::read_model_string(ini).expect("model should load")
}

fn saved(ini: &str, save_method: SaveMethod) -> String {
    let mut model = load(ini);
    model.configuration.save_method = save_method;
    IniModelIO::model_to_string(&model)
}

#[test]
fn mixed_case_headers_and_keys_load_and_run() {
    let mut model = load(&mixed_case_model(env!("KALIX_VERSION")));
    model.configure().unwrap();
    model.run().unwrap();
    let series = model.get_output_series(Some(vec!["node.src.dsflow".to_string()]), false).unwrap();
    assert_eq!(series[0].values, vec![2.0; 5]);
}

#[test]
fn a_capitalised_version_key_is_checked() {
    let err = IniModelIO::read_model_string(&mixed_case_model("9.9.9")).err().unwrap().to_string();
    assert!(err.contains("model specifies version = 9.9.9"), "{}", err);
}

#[test]
fn standard_save_of_an_unchanged_model_is_verbatim() {
    let ini = mixed_case_model(env!("KALIX_VERSION"));
    assert_eq!(saved(&ini, SaveMethod::Standard), ini);
}

#[test]
fn canonical_save_lowercases_vocabulary_in_place() {
    let text = saved(&mixed_case_model(env!("KALIX_VERSION")), SaveMethod::Canonical);
    assert!(text.starts_with(&format!("[kalix]\nversion = {}\nstart = ", env!("KALIX_VERSION"))), "{}", text);
    assert!(text.contains("[acc.pools]\naccounts = ") && text.contains("[var.v]\nphase = flow\n"), "{}", text);
    assert!(text.contains("[node.src]\nloc = 0, 0  # origin\ntype = inflow\n"), "{}", text);
    assert!(!text.contains("Version"), "{}", text);
}

#[test]
fn canonical_save_lowercases_kalix_without_dates() {
    let ini = format!("[Kalix]\nVersion = {}\n\n[node.a]\nloc = 0, 0\ntype = blackhole\n", env!("KALIX_VERSION"));
    let text = saved(&ini, SaveMethod::Canonical);
    assert!(text.starts_with(&format!("[kalix]\nversion = {}\n", env!("KALIX_VERSION"))), "{}", text);
}

#[test]
fn canonical_save_keeps_a_kalix_section_with_no_keys() {
    let text = saved("# Bulloo model
[Kalix]

[node.a]
loc = 0, 0
type = blackhole
", SaveMethod::Canonical);
    assert!(text.starts_with("# Bulloo model
[kalix]
"), "{}", text);
}

#[test]
fn patch_merge_respells_only_what_it_sets() {
    let model = load(&mixed_case_model(env!("KALIX_VERSION")));
    let patched = patch_merge(&model, "[node.src]\ninflow = 3\n").unwrap();
    let text = IniModelIO::model_to_string(&patched);
    assert!(text.contains("[node.src]\nLOC = 0, 0  # origin\nType = inflow\ninflow = 3\nDS_1 = sink\n"), "{}", text);
    assert!(text.starts_with("[Kalix]\nVersion = "), "{}", text);
    assert!(text.contains("[Var.v]\nPhase = flow\n"), "{}", text);
}

#[test]
fn standard_save_respells_only_a_changed_section() {
    let ini = format!("[Kalix]\nVersion = {}\n\n[Const]  # tuning\nk = 1\n\n[node.a]\nLOC = 0, 0\ntype = blackhole\n", env!("KALIX_VERSION"));
    let mut model = load(&ini);
    model.data_cache.constants.set_value("k", 5.0);
    model.configuration.save_method = SaveMethod::Standard;
    let text = IniModelIO::model_to_string(&model);
    assert_eq!(text, format!("[Kalix]\nVersion = {}\n\n[const]  # tuning\nk = 5\n\n[node.a]\nLOC = 0, 0\ntype = blackhole\n", env!("KALIX_VERSION")));
}

#[test]
fn query_and_patch_match_ignoring_case() {
    let model = load(&mixed_case_model(env!("KALIX_VERSION")));
    assert_eq!(get_property(&model, "node.SRC", "inflow").as_deref(), Some("var.v.x"));

    let merged = patch_merge(&model, "[node.src]\nINFLOW = 3\n").unwrap();
    assert_eq!(get_property(&merged, "node.src", "inflow").as_deref(), Some("3"));
    assert!(list_sections(&merged).contains(&"node.src".to_string()));

    let replaced = patch_replace(&model, "[NODE.SINK]\nloc = 0, 10\ntype = blackhole\n").unwrap();
    let sections = list_sections(&replaced);
    assert!(sections.contains(&"NODE.SINK".to_string()), "{:?}", sections);
    assert_eq!(sections.iter().filter(|s| s.eq_ignore_ascii_case("node.sink")).count(), 1);
}

#[test]
fn optimisation_terms_differing_only_in_case_are_refused() {
    let config = "[general]\nmodel_file = m.ini\n\n[term.A]\nsimulated = node.a.dsflow\n\n[term.a]\nsimulated = node.b.dsflow\n";
    let err = OptimisationConfig::from_ini(config).err().unwrap();
    assert!(err.contains("section names are not case sensitive"), "{}", err);
}

#[test]
fn an_unknown_kalix_key_is_refused() {
    let err = IniModelIO::read_model_string("[kalix]\nstrat = 2020-01-01\n\n[node.a]\nloc = 0, 0\ntype = blackhole\n")
        .err().unwrap().to_string();
    assert!(err.contains("Error on line 2: Unexpected property 'strat' in section '[kalix]' (it takes start, end and version)"), "{}", err);
}

#[test]
fn a_bare_line_under_kalix_is_refused() {
    let err = IniModelIO::read_model_string("[Kalix]\n; a note\nstart = 2020-01-01\n\n[node.a]\nloc = 0, 0\ntype = blackhole\n")
        .err().unwrap().to_string();
    assert!(err.contains("Error on line 2: Unexpected property '; a note' in section '[Kalix]'"), "{}", err);
}

#[test]
fn spaces_inside_section_brackets_are_ignored() {
    let ini = "[ kalix ]\nstart = 2020-01-01\nend = 2020-01-03\n\n[ node.a ]\nloc = 0, 0\ntype = inflow\ninflow = 1\nds_1 = sink\n\n[node.sink]\nloc = 0, 10\ntype = blackhole\n\n[ outputs ]\nnode.a.dsflow\n";
    let mut model = load(ini);
    model.configure().unwrap();
    model.run().unwrap();
    let series = model.get_output_series(Some(vec!["node.a.dsflow".to_string()]), false).unwrap();
    assert_eq!(series[0].values, vec![1.0; 3]);
    assert_eq!(saved(ini, SaveMethod::Standard), ini);
    assert!(saved(ini, SaveMethod::Canonical).contains("\n[node.a]\n"));
    assert_eq!(get_property(&model, "node.a", "inflow").as_deref(), Some("1"));
}

fn this_model(inflow: &str, var_def: &str) -> String {
    format!("[kalix]\nstart = 2020-01-01\nend = 2020-01-03\n\n[var.v]\nx = {var_def}\n\n[node.src]\nloc = 0, 0\ntype = inflow\ninflow = {inflow}\nds_1 = sink\n\n[node.sink]\nloc = 0, 10\ntype = blackhole\n\n[outputs]\nnode.src.dsflow\nvar.v.x\n")
}

#[test]
fn this_is_read_in_any_case() {
    for (inflow, var_def) in [("1 + This.dsflow[-1, 0]", "THIS[-1, 0] + 1"), ("1 + this.DSFLOW[-1, 0]", "This [-1, 0] + 1")] {
        let mut model = load(&this_model(inflow, var_def));
        model.configure().unwrap();
        model.run().unwrap();
        let series = model.get_output_series(None, false).unwrap();
        assert_eq!(series[0].values, vec![1.0, 2.0, 3.0], "{inflow}");
        assert_eq!(series[1].values, vec![1.0, 2.0, 3.0], "{var_def}");
    }
}

#[test]
fn this_after_a_dot_is_part_of_a_name() {
    // `this` after a `.` is a name segment, not the node itself
    let mut model = load(&this_model("node.this.dsflow", "1"));
    let err = model.configure().err().unwrap();
    assert!(!err.contains("node.node.src"), "{}", err);
    assert!(err.contains("node.this.dsflow") || err.contains("'this'"), "{}", err);
}

#[test]
fn a_data_output_is_checked_in_any_case() {
    for entry in ["data.flow_csv.by_name.typo", "Data.flow_csv.by_name.typo"] {
        let ini = format!("[kalix]\nstart = 2020-01-01\nend = 2020-01-03\n\n[node.a]\nloc = 0, 0\ntype = blackhole\n\n[outputs]\n{entry}\n");
        let mut model = load(&ini);
        let err = model.configure().err().unwrap_or_default();
        assert!(err.contains("was not found in any input file"), "{entry}: {err}");
    }
}

fn model_with_files(files: &[(&str, &str)], data: &str, inflow: &str) -> Result<Model, String> {
    let dir = std::env::temp_dir().join("kalix_tests").join(uuid::Uuid::new_v4().to_string());
    for (name, text) in files {
        let path = dir.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    let ini = format!("[kalix]\nstart = 2020-01-01\nend = 2020-01-02\n\n[data]\n{data}\n\n[node.a]\nloc = 0, 0\ntype = inflow\ninflow = {inflow}\nds_1 = sink\n\n[node.sink]\nloc = 0, 10\ntype = blackhole\n");
    let mut model = IniModelIO::read_model_string_with_working_directory(&ini, Some(dir)).map_err(|e| e.to_string())?;
    model.configure()?;
    Ok(model)
}

const CSV: &str = "Date,Flow,FLOW,Rain\n2020-01-01,1,2,3\n2020-01-02,1,2,3\n";

#[test]
fn a_reference_to_colliding_columns_is_ambiguous() {
    let err = model_with_files(&[("f.csv", CSV)], "./f.csv", "data.f_csv.by_name.flow").err().unwrap();
    assert!(err.starts_with("Data reference 'data.f_csv.by_name.flow' is ambiguous: it matches column 'Flow' in '"), "{}", err);
    assert!(err.contains("f.csv' and column 'FLOW' in '"), "{}", err);
    // Columns that collide but are never read are no error, and by_index still picks one
    model_with_files(&[("f.csv", CSV)], "./f.csv", "data.f_csv.by_name.rain + data.f_csv.by_index.2").unwrap();
}

#[test]
fn a_file_listed_twice_is_not_ambiguous() {
    let csv = "Date,x
2020-01-01,1
2020-01-02,1
";
    model_with_files(&[("f.csv", csv)], "rain = ./f.csv
evap = ./f.csv", "data.f_csv.by_name.x + data.f_csv.by_index.1").unwrap();
}

#[test]
fn a_reference_to_colliding_files_is_ambiguous() {
    let files = [("a/Flow.csv", "Date,x\n2020-01-01,1\n2020-01-02,1\n"), ("b/flow.CSV", "Date,x\n2020-01-01,2\n2020-01-02,2\n")];
    let err = model_with_files(&files, "./a/Flow.csv\n./b/flow.CSV", "data.flow_csv.by_name.x").err().unwrap();
    assert!(err.contains("is ambiguous"), "{}", err);
}

const DEFINITIONS: &str = "[kalix]
start = 2020-01-01
end = 2020-01-03

[const]
const.Rate = 2

[fn]
Twice(X) = X * 2

[table.Scale]
values = 0, 0,
         10, 20

[acc.Pools]
accounts = name, size, initial,
           MP_A, 100, 50,

[ras.Top_Up]
targets = acc.pools
trigger = every_step
action = credit(1)

[var.Calc]
Doubled = fn.TWICE(const.RATE)

[node.Src]
loc = 0, 0
type = inflow
inflow = var.calc.doubled + table.SCALE(5) + ras.TOP_UP.fired
ds_1 = User

[node.User]
loc = 0, 5
type = unregulated_user
demand = 1
accounts = mp_a
ds_1 = sink

[node.sink]
loc = 0, 10
type = blackhole

[outputs]
node.src.dsflow
acc.MP_A.closing_balance
";

#[test]
fn definition_names_in_any_case_load_and_match() {
    let mut model = load(DEFINITIONS);
    model.configure().unwrap();
    model.run().unwrap();
    let series = model.get_output_series(None, false).unwrap();
    assert_eq!(series[0].values, vec![15.0; 3]);
    assert_eq!(series[1].values, vec![50.0, 50.0, 50.0]);
}

#[test]
fn canonical_save_writes_a_data_alias_lowercase() {
    let text = saved(&format!("[kalix]\nversion = {}\n\n[data]\nMy_Flow\n", env!("KALIX_VERSION")), SaveMethod::Canonical);
    assert!(text.contains("[data]\nmy_flow\n"), "{}", text);
}

#[test]
fn canonical_save_writes_names_lowercase() {
    let text = saved(DEFINITIONS, SaveMethod::Canonical);
    // Names and expressions are written lowercase; [outputs] entries keep the text as typed
    for expected in ["const.rate = 2", "twice(x) = x * 2", "[table.scale]", "[acc.pools]", "mp_a, 100, 50,",
                     "[ras.top_up]", "[var.calc]\ndoubled = fn.twice(const.rate)\n", "[node.user]", "accounts = mp_a\n",
                     "ds_1 = user\n", "inflow = var.calc.doubled + table.scale(5) + ras.top_up.fired\n",

    // Names are stored lowercase; expressions, [fn] bodies and [outputs] keep the text as typed
    for expected in ["const.rate = 2", "twice(x) = X * 2", "[table.scale]", "[acc.pools]", "mp_a, 100, 50,",
                     "[ras.top_up]", "[var.calc]\ndoubled = ", "[node.user]", "accounts = mp_a\n", "ds_1 = user\n",
                     "acc.MP_A.closing_balance"] {
        assert!(text.contains(expected), "missing {expected:?} in:\n{text}");
    }
    let reloaded = load(&text);
    assert_eq!(saved(&text, SaveMethod::Canonical), text, "{}", reloaded.nodes.len());
}

#[test]
fn an_optimiser_target_in_any_case_sets_the_model_constant() {
    let mapping = ParameterMappingConfig::from_strings(vec!["CONST.RATE = lin_range(g(1), 0.0, 10.0)"]).unwrap();
    let mut problem = OptimisationProblem::single_comparison(load(DEFINITIONS), mapping,
        Timeseries::new_daily(), "node.src.dsflow".to_string(),
        ObjectiveFunction::RMSE(RmseObjective::new()));
    problem.set_params(&[0.5]).unwrap();
    problem.model.configure().unwrap();
    problem.model.run().unwrap();
    // const.Rate = 5: 5 * 2 + table 10 + RAS fired 1
    assert_eq!(problem.model.get_output_series(None, false).unwrap()[0].values, vec![21.0; 3]);
}

#[test]
fn definitions_differing_only_in_case_are_refused() {
    let refused = |from: &str, to: &str, message: &str| {
        let twice = DEFINITIONS.replace(from, to);
        assert_ne!(twice, DEFINITIONS, "{from}");
        let err = IniModelIO::read_model_string(&twice).err().unwrap_or_else(|| panic!("should be refused: {to}")).to_string();
        assert!(err.contains(message), "{to}: {err}");
    };
    refused("MP_A, 100, 50,", "MP_A, 100, 50,\n           mp_a, 10, 5,", "Tried to create account 'mp_a' more than once");
    refused("const.Rate = 2", "const.Rate = 2\nconst.RATE = 3", "Duplicate key 'const.RATE'");
    refused("Twice(X) = X * 2", "Twice(X) = X * 2\ntwice(y) = y", "twice");
    refused("Twice(X) = X * 2", "Twice(X, x) = X * 2", "duplicate parameter 'x'");
    refused("[table.Scale]", "[table.SCALE]\nvalues = 0, 0\n\n[table.Scale]", "section names are not case sensitive");
    refused("[var.Calc]", "[var.CALC]\nphase = flow\ny = 1\n\n[var.Calc]", "section names are not case sensitive");
    refused("Doubled = fn.TWICE(const.RATE)", "Doubled = fn.TWICE(const.RATE)\ndoubled = 1", "keys are not case sensitive");
    refused("[node.User]", "[node.USER]\nloc = 0, 1\ntype = blackhole\n\n[node.User]", "section names are not case sensitive");
}

#[test]
fn a_bare_data_name_is_a_file_if_one_exists_and_a_declaration_otherwise() {
    let csv = "Date,x\n2020-01-01,4\n2020-01-02,4\n";
    let model = model_with_files(&[("Rain", csv)], "Rain", "data.rain.by_name.x").unwrap();
    assert_eq!(model.input_sources.len(), 1);
    let err = model_with_files(&[], "Rain", "data.rain.by_name.x").err().unwrap();
    assert!(err.contains("declared but not supplied"), "{}", err);
}

#[test]
fn a_bare_data_name_is_looked_for_in_the_process_folder_when_the_model_has_none() {
    // As any relative path is, so the IDE (which runs the engine in the model's folder) reads it
    struct Removed(String);
    impl Drop for Removed {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }
    let name = format!("kalix_decl_{}", uuid::Uuid::new_v4().simple());
    // Removed however the test ends, so no file is left in the process folder
    let _file = Removed(name.clone());
    std::fs::write(&name, "Date,x
2020-01-01,4
2020-01-02,4
").unwrap();
    let ini = format!("[kalix]

[data]
{name}

[node.a]
loc = 0, 0
type = blackhole
");
    let model = IniModelIO::read_model_string(&ini);
    assert!(matches!(model.unwrap().input_sources[0], TimeseriesInputDefinition::FileDefinition { .. }));
}

#[test]
fn a_node_reference_in_an_expression_resolves_in_any_case_and_saves_lowercase() {
    let ini = "[kalix]\nstart = 2020-01-01\nend = 2020-01-02\n\n\
[node.Up]\nloc = 0, 0\ntype = inflow\ninflow = 2\nds_1 = Down\n\n\
[node.Down]\nloc = 0, 5\ntype = inflow\ninflow = node.UP.dsflow * 2\nds_1 = sink\n\n\
[node.sink]\nloc = 0, 10\ntype = blackhole\n\n[outputs]\nnode.down.dsflow\n";
    let mut model = load(ini);
    model.configure().unwrap();
    model.run().unwrap();
    assert_eq!(model.get_output_series(None, false).unwrap()[0].values, vec![6.0; 2]);
    let text = saved(ini, SaveMethod::Canonical);
    assert!(text.contains("[node.down]\n") && text.contains("inflow = node.up.dsflow * 2\n"), "{}", text);
}

#[test]
fn a_capitalised_fn_name_collides_with_its_builtin() {
    let err = IniModelIO::read_model_string("[kalix]\n\n[fn]\nMEAN(x) = x\n").err().unwrap().to_string();
    assert!(err.contains("'MEAN'") && err.contains("collides"), "{}", err);
}

#[test]
fn a_data_path_keeps_its_case_when_read_and_saved() {
    let csv = "Date,x\n2020-01-01,4\n2020-01-02,4\n";
    // On a case-sensitive file system the file is found only if the path is used as written
    let mut model = model_with_files(&[("Flows/Rain.csv", csv)], "rain = ./Flows/Rain.csv", "data.rain.by_name.x").unwrap();
    model.configuration.save_method = SaveMethod::Canonical;
    let text = IniModelIO::model_to_string(&model);
    assert!(text.contains("rain = ./Flows/Rain.csv\n"), "{}", text);
}

#[test]
fn canonical_save_keeps_fn_definitions_in_place_with_their_comments() {
    let ini = "[kalix]\n\n[fn]\n# adds two\nsum2(a,b) = a + b  # sum\nG( X ) = 2 * X  # doubles\n# halves\nhalf(x) = x / 2  # h\n";
    let text = saved(ini, SaveMethod::Canonical);
    assert!(text.contains("[fn]\n# adds two\nsum2(a,b) = a + b  # sum\ng( x ) = 2 * x  # doubles\n# halves\nhalf(x) = x / 2  # h\n"), "{}", text);
    assert_eq!(saved(&text, SaveMethod::Canonical), text);
}

#[test]
fn a_constant_or_table_name_starts_with_a_letter() {
    for (section, message) in [("[const]\nconst._a = 1", "Invalid constant name 'const._a'"),
                               ("[const]\nconst.1a = 1", "Invalid constant name 'const.1a'"),
                               ("[const]\n_a = 1", "Invalid constant name '_a'"),
                               ("[table.]\nvalues = 0, 0, 1, 1", "Invalid table name ''")] {
        let err = IniModelIO::read_model_string(&format!("[kalix]\n\n{section}\n")).err()
            .unwrap_or_else(|| panic!("should be refused: {section}")).to_string();
        assert!(err.contains(message), "{section}: {err}");
    }
    load("[kalix]\n\n[const]\nConst.A.b1 = 1\nk = 2\n");
}

#[test]
fn a_repeated_data_entry_in_another_case_names_both_spellings() {
    let err = IniModelIO::read_model_string("[kalix]\n\n[data]\nRain.csv\nrain.csv\n").err().unwrap().to_string();
    assert!(err.contains("Duplicate entry 'rain.csv' at line 5 in [data] (also listed as 'Rain.csv' on line 4; entries are compared ignoring case)"), "{}", err);
}

#[test]
fn spaces_inside_section_brackets_are_not_part_of_the_name() {
    let ini = mixed_case_model(env!("KALIX_VERSION")).replace("[NODE.Src]", "[  NODE.Src ]");
    let model = load(&ini);
    assert!(list_sections(&model).contains(&"NODE.Src".to_string()), "{:?}", list_sections(&model));
    // An unchanged header is written as it was; a patch writes its own spelling, unpadded
    assert_eq!(saved(&ini, SaveMethod::Standard), ini);
    let patched = patch_merge(&load(&ini), "[ node.SRC  ]\ninflow = 9\n").unwrap();
    let text = IniModelIO::model_to_string(&patched);
    assert!(text.contains("\n[node.SRC]\n"), "{}", text);
    let replaced = patch_replace(&load(&ini), "[ node.SRC  ]\nloc = 0, 0\ntype = inflow\ninflow = 9\nds_1 = sink\n").unwrap();
    let text = IniModelIO::model_to_string(&replaced);
    assert!(text.contains("\n[node.SRC]\n"), "{}", text);
    // Padding alone does not make a second header
    let err = IniModelIO::read_model_string("[kalix]\n\n[node.a]\nloc = 0, 0\ntype = blackhole\n\n[ node.a ]\n").err().unwrap().to_string();
    assert!(err.contains("Duplicate section header at line 7: [node.a] (also defined on line 3)"), "{}", err);
}

#[test]
fn a_file_listed_under_two_spellings_is_not_ambiguous() {
    let dir = std::env::temp_dir().join("kalix_tests").join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("f.csv"), "Date,x\n2020-01-01,1\n2020-01-02,1\n").unwrap();
    let absolute = dir.join("f.csv").to_str().unwrap().replace('\\', "/");
    let ini = format!("[kalix]\nstart = 2020-01-01\nend = 2020-01-02\n\n[data]\nrain = ./f.csv\nevap = {absolute}\n\n\
        [node.a]\nloc = 0, 0\ntype = inflow\ninflow = data.f_csv.by_name.x\nds_1 = sink\n\n[node.sink]\nloc = 0, 10\ntype = blackhole\n");
    let mut model = IniModelIO::read_model_string_with_working_directory(&ini, Some(dir.clone())).unwrap();
    model.configure().unwrap();
    // Where file names ignore case, another spelling of the name is the same file too
    if cfg!(windows) {
        let ini = ini.replace(&format!("evap = {absolute}"), "evap = ./F.CSV");
        let mut model = IniModelIO::read_model_string_with_working_directory(&ini, Some(dir)).unwrap();
        model.configure().unwrap();
    }
}

#[test]
fn a_by_index_reference_to_colliding_files_is_ambiguous() {
    let files = [("a/Flow.csv", "Date,x\n2020-01-01,1\n2020-01-02,1\n"), ("b/flow.CSV", "Date,x\n2020-01-01,2\n2020-01-02,2\n")];
    let err = model_with_files(&files, "./a/Flow.csv\n./b/flow.CSV", "data.flow_csv.by_index.1").err().unwrap();
    assert!(err.contains("is ambiguous"), "{}", err);
}

#[test]
fn a_lowercase_t_in_kalix_dates_loads() {
    let ini = "[kalix]\nstart = 2020-01-01t00:00:00\nend = 2020-01-03t00:00:00\n\n[node.a]\nloc = 0, 0\ntype = inflow\ninflow = 1\nds_1 = sink\n\n[node.sink]\nloc = 0, 10\ntype = blackhole\n\n[outputs]\nnode.a.dsflow\n";
    let mut model = load(ini);
    model.configure().unwrap();
    model.run().unwrap();
    assert_eq!(model.get_output_series(None, false).unwrap()[0].values, vec![1.0; 3]);
}

#[test]
fn optimisation_config_headers_ignore_spaces_and_pair_each_target_with_its_range() {
    let config = |term: &str, parameters: &str| format!("[ optimisation ]\nobjective_expression = Fit\ntermination_evaluations = 10\nalgorithm = DE\npopulation_size = 10\n\n[{term}]\nsimulated = node.a.dsflow\nobserved_file = obs.csv\nobserved_series = flow\nstatistic = rmse\n\n\
        [ Parameters ]\n{parameters}");
    let parsed = OptimisationConfig::from_ini(&config("term. Fit", "Const.K = lin_range(g(1), -4.5, 4.5)\nconst.x = lin_range(g(2), 2.9, 3.1)\n")).unwrap();
    assert_eq!(parsed.terms[0].name, "Fit");
    assert_eq!(parsed.parameter_config.evaluate(&[0.0, 0.0]), vec![("Const.K".to_string(), -4.5), ("const.x".to_string(), 2.9)]);
    // A look-alike letter (the Kelvin sign) cannot make a second name for one constant or term
    let err = OptimisationConfig::from_ini(&config("term.Fit", "const.\u{212A} = lin_range(g(1), 0, 1)\nconst.k = lin_range(g(2), 0, 1)\n")).err().unwrap();
    assert!(err.contains("must be written in ASCII"), "{}", err);
    let err = OptimisationConfig::from_ini(&config("term.\u{212A}", "const.k = lin_range(g(1), 0, 1)\n")).err().unwrap();
    assert!(err.contains("must be written in ASCII"), "{}", err);
}

#[test]
fn an_optimiser_node_target_in_any_case_sets_the_node() {
    let ini = "[kalix]\nstart = 2020-01-01\nend = 2020-01-03\n\n[node.Catch]\ntype = gr4j\nloc = 0, 0\narea = 100\nrain = 0\nevap = 0\nparams = 350, 0, 90, 1.7\nds_1 = sink\n\n[node.sink]\nloc = 0, 10\ntype = blackhole\n";
    let mapping = ParameterMappingConfig::from_strings(vec!["NODE.catch.X1 = lin_range(g(1), 100, 1100)"]).unwrap();
    let mut problem = OptimisationProblem::single_comparison(load(ini), mapping,
        Timeseries::new_daily(), "node.catch.dsflow".to_string(),
        ObjectiveFunction::RMSE(RmseObjective::new()));
    problem.set_params(&[0.4]).unwrap();
    problem.model.configuration.save_method = SaveMethod::Canonical;
    let text = IniModelIO::model_to_string(&problem.model);
    assert!(text.contains("params = 500, 0, 90, 1.7"), "{}", text);
}
