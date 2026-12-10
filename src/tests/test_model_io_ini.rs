use crate::io::ini_model_io::IniModelIO;
use crate::misc::configuration::SaveMethod;
use crate::model::Model;
use crate::nodes::Node;
use crate::tests::test_helpers::print_text_diff;

#[test]
fn test_model_1_io_ini_read() {

    //Read the model
    let model_filename = "./src/tests/example_models/1/first_model.ini";
    println!("model_file = {}", model_filename);
    let mut m= match  IniModelIO::read_model_file(model_filename) {
        Ok(v) => {
            println!("Model read okay from file.");
            println!("number of input columns = {}", v.input_columns().count());
            v.print_inputs();
            println!("inputs[0]:");
            if let Some(col) = v.input_columns().next() {
                col.print();
            }

            v
        },
        Err(s) => {
            panic!("Model not read due to error: {}", s);
        }
    };

    m.configure().expect("Configuration error");
    println!("Config: {:?}", m.configuration);

    m.run().expect("Simulation error");
    println!("Done!");

    //Check the number of nodes
    assert_eq!(m.nodes.len(), 1);

    //Outputs
    for output_name in &m.outputs {
        let idx = m.data_cache.get_existing_series_idx(output_name).unwrap();
        let ts = m.data_cache.series(idx).clone();
        println!("output: {}, idx: {}, len:{}", output_name, idx, ts.len());
    }

    // Writing outputs
    let output_filename = "./src/tests/example_models/1/outputs.csv";
    let _output_write_result = m.write_outputs(output_filename);

    // Printing data cache
    println!(" ");
    println!("Printing the data cache");
    m.data_cache.print();
    println!(" ");
    for temp in m.data_cache.all_series() {
         temp.print();
    }
}

#[test]
fn test_model_2_io_ini_read() {
    let mut m = IniModelIO::read_model_file("./src/tests/example_models/2/model.ini").unwrap();
    m.configure().expect("Configuration error");
    m.run().expect("Simulation error");

    //Check the number of nodes
    assert_eq!(m.nodes.len(), 1);

    //Check the results
    let ds_idx = m.data_cache.get_series_idx("node.my_inflow_node.dsflow", false).unwrap();
    let ans = m.data_cache.series(ds_idx);
    assert_eq!(ans.len(), 6);
    assert_eq!(ans.sum(), 38.1);
    println!("Start timestamp: {}", ans.start_timestamp);

    //Write the results
    m.write_outputs("./src/tests/example_models/2/output.csv").expect("Csv write failed");
}

#[test]
fn test_model_3_io_ini_read() {

    //Read the model
    let model_filename = "./src/tests/example_models/3/model_3.ini";
    println!("model_file = {}", model_filename);
    let mut m= match  IniModelIO::read_model_file(model_filename) {
        Ok(v) => {
            println!("Model read okay from file.");
            println!("number of input columns = {}", v.input_columns().count());
            v.print_inputs();
            println!("inputs[0]:");
            if let Some(col) = v.input_columns().next() {
                col.print();
            }
            v
        },
        Err(s) => {
            panic!("Model not read due to error: {}", s);
        }
    };

    m.configure().expect("Configuration error");
    println!("Config: {:?}", m.configuration);

    m.run().expect("Simulation error");
    println!("Done!");

    //Check the number of nodes
    assert_eq!(m.nodes.len(), 2);

    //Outputs
    for output_name in &m.outputs {
        let idx = m.data_cache.get_existing_series_idx(output_name).unwrap();
        let ts = m.data_cache.series(idx).clone();
        println!("output: {}, idx: {}, len:{}", output_name, idx, ts.len());
    }

    //
    let output_filename = "./src/tests/example_models/3/outputs.csv";
    let _ = m.write_outputs(output_filename);
}



#[test]
fn test_model_3_minimal_version() {

    fn run_model(model_filename: &str, output_filename: &str) -> Result<(), String> {
        let mut m = IniModelIO::read_model_file(model_filename).map_err(|e| e.to_string())?;
        m.configure()?;
        m.run()?;
        m.write_outputs(output_filename)?;
        Ok(())
    }

    let r = run_model("./src/tests/example_models/3/model_3.ini",
                      "./src/tests/example_models/3/outputs.csv");
    assert!(r.is_ok());
}



#[test]
fn test_model_4() {

    fn run_model(model_filename: &str, output_filename: &str) -> Result<Model, String> {
        let mut m = IniModelIO::read_model_file(model_filename).map_err(|e| e.to_string())?;
        m.configure()?;
        m.run()?;
        m.write_outputs(output_filename)?;
        Ok(m)
    }

    let result_model = run_model("./src/tests/example_models/4/linked_model.ini",
                      "./src/tests/example_models/4/outputs.csv");

    match result_model {
        Err(s) => {
            println!("Model not read due to error: {}", s);
            assert!(false);
        },
        Ok(model) => {

            // println!("Execution order: {:?}", model.execution_order);
            // for i in 0..model.execution_order.len() {
            //     let node_idx = model.execution_order[i];
            //     println!("Execution order[{}]: {:?} {}", i, node_idx, model.nodes[node_idx].get_name());
            // }

            let sim_len = model.configuration.sim_nsteps;

            let node3_dsflow = model.data_cache.series(model.data_cache.get_existing_series_idx("node.node3.dsflow").unwrap()).clone();
            //println!("node3_dsflow: {}", node3_dsflow.mean());

            assert!((node3_dsflow.mean() - 300.0).abs() < 1e-12);
            assert_eq!(sim_len, 62);
        }
    };
}

#[test]
fn test_model_with_every_node_type_save() {

    // Load the model
    let model_filename = "./src/tests/example_models/6/model_with_every_node_type.ini";
    println!("Loading model from: {}", model_filename);
    let mut m = IniModelIO::read_model_file(model_filename)
        .expect("Failed to load model");

    println!("Model loaded successfully");
    println!("Number of nodes: {}", m.nodes.len());

    // Configure the model
    m.configure().expect("Failed to configure model");
    println!("Model configured successfully");

    // Run the model
    m.run().expect("Failed to run model");
    println!("Model ran successfully");

    // Save the model to a new file
    let output_filename = "./src/tests/example_models/6/model_with_every_node_type_saved.ini";
    let ini_string = IniModelIO::model_to_string(&m);

    std::fs::write(output_filename, ini_string)
        .expect("Failed to write model file");

    println!("Model saved to: {}", output_filename);
}

#[test]
fn test_routing_nlm_does_not_emit_pwl() {
    // A routing node defined with NLM (k, m) must serialise to `nlm` only — never
    // a stray `pwl`, since the two are mutually exclusive. We mutate the node so
    // its section re-canonicalises through the public save path (an unchanged node
    // would just be preserved verbatim).
    let ini = "[kalix]\n\
               \n\
               [node.r]\n\
               type = routing\n\
               loc = 29, 765\n\
               lag = 1\n\
               nlm = 2.0, 0.8\n\
               ds_1 = bh\n\
               \n\
               [node.bh]\n\
               type = blackhole\n\
               loc = 1, 2\n";

    let mut model = IniModelIO::read_model_string(ini).expect("model should parse");

    // Force the routing section to re-render canonically.
    for node in &mut model.nodes {
        if let crate::nodes::NodeEnum::RoutingNode(n) = node {
            n.set_lag(2);
        }
    }

    let out = IniModelIO::model_to_string(&model);
    assert!(out.contains("nlm = 2, 0.8"), "expected canonical nlm line, got:\n{}", out);
    assert!(!out.contains("pwl"), "must not emit a pwl line for an NLM node, got:\n{}", out);
}

/// Reach losses (#229): `evap` and `dimensions` survive a re-rendered save and
/// reload to the same values; a routing node without them emits neither.
#[test]
fn test_routing_reach_losses_round_trip() {
    let ini = "[kalix]\n\
               \n\
               [node.r]\n\
               type = routing\n\
               loc = 0, 40\n\
               x = 1\n\
               nlm = 2.0, 0.8\n\
               evap = 2 + 1.5\n\
               dimensions = flow, dead_volume, area,\n    0, 0, 0,\n    0, 130, 0.2,\n    100, 130, 0.25,\n    1e8, 130, 0.25,\n\
               ds_1 = p\n\
               \n\
               [node.p]\n\
               type = routing\n\
               loc = 0, 80\n\
               lag = 1\n\
               ds_1 = bh\n\
               \n\
               [node.bh]\n\
               type = blackhole\n\
               loc = 1, 2\n";

    fn reach_losses(model: &crate::model::Model, name: &str) -> (String, Vec<f64>) {
        for node in &model.nodes {
            if let crate::nodes::NodeEnum::RoutingNodeReachLosses(n) = node {
                if n.name == name {
                    return (n.evap_mm_input.to_string(), n.dimensions.get_values_as_vec());
                }
            }
        }
        panic!("no routing node '{}'", name);
    }

    let mut model = IniModelIO::read_model_string(ini).expect("model should parse");
    let before = reach_losses(&model, "r");

    // Force both routing sections to re-render canonically.
    for node in &mut model.nodes {
        match node {
            crate::nodes::NodeEnum::RoutingNode(n) => n.set_lag(n.get_lag() + 1),
            crate::nodes::NodeEnum::RoutingNodeReachLosses(n) => n.set_lag(n.get_lag() + 1),
            _ => {}
        }
    }

    let out = IniModelIO::model_to_string(&model);
    let reloaded = IniModelIO::read_model_string(&out).expect("saved model should reload");
    assert_eq!(reach_losses(&reloaded, "r"), before, "saved:\n{}", out);
    assert_eq!(before.1, vec![0.0, 0.0, 0.0, 0.0, 130.0, 0.2, 100.0, 130.0, 0.25, 1e8, 130.0, 0.25]);

    let p_section = out.split("[node.p]").nth(1).and_then(|s| s.split("\n[").next()).expect("node.p section");
    assert!(!p_section.contains("evap") && !p_section.contains("dimensions"),
            "a node without reach losses must emit neither, got:\n{}", p_section);
}

#[test]
fn test_baseline_canonical_captured_at_load() {
    // Phase 1 of the formatting-preserving saver: loading a model must capture a
    // canonical render of the model as-loaded, holding canonical (writer-formatted)
    // values rather than the raw source text. e.g. "30.000" -> "30".
    let ini = "[kalix]\n\
               \n\
               [node.g]\n\
               type = gr4j\n\
               loc = 10, 20\n\
               area = 30.000\n\
               params = 350.0, 0.0, 90.0, 1.7\n\
               ds_1 = bh\n\
               \n\
               [node.bh]\n\
               type = blackhole\n\
               loc = 1, 2\n";

    let model = IniModelIO::read_model_string(ini).expect("model should parse");

    let baseline = model.baseline_canonical.as_ref()
        .expect("baseline canonical should be captured at load");
    assert_eq!(baseline.get_property("node.g", "area"), Some("30"));
    assert_eq!(baseline.get_property("node.g", "params"), Some("350, 0, 90, 1.7"));
    assert_eq!(baseline.get_property("node.g", "loc"), Some("10, 20"));
}

#[test]
fn test_save_noop_is_byte_identical() {
    // Phase 2: loading then saving with NO change must reproduce the source
    // byte-for-byte, including original number formatting, spacing, comments,
    // continuations and the awkward node types.
    // `include_str!` captures the file with the checkout's line endings (CRLF on
    // Windows via core.autocrlf, LF elsewhere). The serializer emits LF by design
    // (the parser strips `\r` via `str::lines()`), so normalise the expected side
    // to compare content/formatting rather than checkout EOL style.
    let original = include_str!(
        "../../regression_tests/simulations/5_model_with_every_node/model_with_every_node_type.ini"
    ).replace("\r\n", "\n");
    // Load via read_model_file so the working directory is the model's folder and
    // the relative input CSVs resolve (they sit alongside the model).
    let path = concat!(env!("CARGO_MANIFEST_DIR"),
        "/regression_tests/simulations/5_model_with_every_node/model_with_every_node_type.ini");
    let model = IniModelIO::read_model_file(path).expect("model should parse");

    let saved = IniModelIO::model_to_string(&model);

    print_text_diff(&original, &saved);

    assert_eq!(original, saved, "a no-op save must be byte-identical to the source (line endings normalised)");
}

#[test]
fn test_save_localises_single_param_change() {
    // Changing one node's params should re-render only that node's section; every
    // other section stays byte-identical to the source.
    let original = "[kalix]\n\
                    \n\
                    [node.g]\n\
                    type = gr4j\n\
                    loc = 10.00, 20.00\n\
                    area = 30.000\n\
                    params = 350.0, 0.0, 90.0, 1.7\n\
                    ds_1 = bh\n\
                    \n\
                    [node.bh]\n\
                    type = blackhole\n\
                    loc = 1.00, 2.00\n";

    let mut model = IniModelIO::read_model_string(original).expect("model should parse");

    // Mutate one GR4J parameter directly on the node (as the optimiser would).
    for node in &mut model.nodes {
        if let crate::nodes::NodeEnum::Gr4jNode(n) = node {
            n.gr4j_model.x1 = 400.0;
        }
    }

    let saved = IniModelIO::model_to_string(&model);

    // The changed node re-renders canonically (new value, canonical formatting)...
    assert!(saved.contains("params = 400, 0, 90, 1.7"), "changed params, got:\n{}", saved);
    // ...but the untouched blackhole section is preserved verbatim, including its
    // original "1.00, 2.00" formatting (would be "1, 2" if re-canonicalised).
    assert!(saved.contains("loc = 1.00, 2.00"), "untouched node preserved, got:\n{}", saved);
}

#[test]
fn test_changed_storage_keeps_target_level_and_order_through() {
    // target_level and order_through must be emitted by the writer. Previously they
    // were dropped, so a *changed* storage node (which re-renders canonically)
    // would silently lose them. We change initial_volume to force re-rendering.
    let ini = "[kalix]\n\
               \n\
               [node.s]\n\
               type = storage\n\
               loc = 5, 6\n\
               target_level = 5\n\
               order_through = true\n\
               initial_volume = 100\n\
               dimensions = 0, 0, 0, 0,\n\
               \x20            1, 1000, 3, 0\n\
               ds_1 = bh\n\
               \n\
               [node.bh]\n\
               type = blackhole\n\
               loc = 1, 2\n";

    let mut model = IniModelIO::read_model_string(ini).expect("model should parse");

    // Force the storage section to re-render canonically.
    for node in &mut model.nodes {
        if let crate::nodes::NodeEnum::StorageNode(n) = node {
            n.vol_initial = 200.0;
        }
    }

    let saved = IniModelIO::model_to_string(&model);

    assert!(saved.contains("initial_volume = 200"), "expected changed initial_volume, got:\n{}", saved);
    assert!(saved.contains("target_level"), "changed storage must keep target_level, got:\n{}", saved);
    assert!(saved.contains("order_through = true"), "changed storage must keep order_through, got:\n{}", saved);
}

#[test]
fn test_changed_storage_keeps_target_volume_and_forecast_volume_adjustment() {
    let ini = "[kalix]\n\
               \n\
               [node.s]\n\
               type = storage\n\
               loc = 5, 6\n\
               target_volume = 800\n\
               forecast_volume_adjustment = -25\n\
               initial_volume = 100\n\
               dimensions = 0, 0, 0, 0,\n\
               \x20            1, 1000, 3, 0\n\
               ds_1 = bh\n\
               \n\
               [node.bh]\n\
               type = blackhole\n\
               loc = 1, 2\n";

    let mut model = IniModelIO::read_model_string(ini).expect("model should parse");

    // Force the storage section to re-render canonically.
    for node in &mut model.nodes {
        if let crate::nodes::NodeEnum::StorageNode(n) = node {
            n.vol_initial = 200.0;
        }
    }

    let saved = IniModelIO::model_to_string(&model);

    assert!(saved.contains("initial_volume = 200"), "expected changed initial_volume, got:\n{}", saved);
    assert!(saved.contains("target_volume = 800"), "changed storage must keep target_volume, got:\n{}", saved);
    assert!(saved.contains("forecast_volume_adjustment = -25"), "changed storage must keep forecast_volume_adjustment, got:\n{}", saved);
    assert!(!saved.contains("target_level"), "no target_level was given, got:\n{}", saved);
}

#[test]
fn test_changed_unregulated_user_keeps_account() {
    // The account references must be re-emitted (reconstructed from the account
    // manager via the node's registered indices — the lesson of ec0e803, carried
    // to the [acc.*]/accounts= grammar). A changed user node previously dropped
    // the linkage. We add annual_cap to force the section to re-render.
    let ini = "[kalix]\n\
               \n\
               [acc.general]\n\
               accounts = name, size,\n\
               \x20          myacc, 1000,\n\
               \x20          otheracc, 50,\n\
               \n\
               [node.u]\n\
               type = unregulated_user\n\
               loc = 5, 6\n\
               demand = 10\n\
               accounts = myacc, otheracc\n\
               ds_1 = bh\n\
               \n\
               [node.bh]\n\
               type = blackhole\n\
               loc = 1, 2\n";

    let mut model = IniModelIO::read_model_string(ini).expect("model should parse");

    // Force the user section to re-render canonically.
    for node in &mut model.nodes {
        if let crate::nodes::NodeEnum::UnregulatedUserNode(n) = node {
            n.annual_cap = Some(500.0);
            n.annual_cap_reset_month = 6;
        }
    }

    let saved = IniModelIO::model_to_string(&model);

    assert!(saved.contains("annual_cap"), "expected changed section, got:\n{}", saved);
    assert!(saved.contains("accounts = myacc, otheracc"),
            "changed unregulated_user must keep its ordered account references, got:\n{}", saved);
}

/// Issue #266: a `pwl` table with a header row (which KalixIDE's table editor
/// writes) must load, and load to the same routing table as the bare numbers.
#[test]
fn test_routing_pwl_accepts_header_row() {
    fn routing_table(ini: &str) -> Vec<f64> {
        let model = IniModelIO::read_model_string(ini).expect("model loads");
        match &model.nodes[0] {
            crate::nodes::NodeEnum::RoutingNode(n) => n.get_routing_table_as_vec(),
            other => panic!("expected a routing node, got {:?}", other.get_name()),
        }
    }
    let bare = "[node.r]\ntype = routing\nloc = 0, 40\nlag = 1\npwl = 0, 2,\n      100, 2,\n      200, 2,\n      1000, 2,\n";
    let headed = "[node.r]\ntype = routing\nloc = 0, 40\nlag = 1\npwl = Flow [ML], Travel Time [steps], \n      0        , 2, \n      100      , 2, \n      200      , 2, \n      1000     , 2,\n";

    assert_eq!(routing_table(bare), vec![0.0, 2.0, 100.0, 2.0, 200.0, 2.0, 1000.0, 2.0]);
    assert_eq!(routing_table(headed), routing_table(bare));
}

/// A bad cell in a node table is a parse error naming the cell, not a panic
/// (Table::from_csv_string used to `expect` on the number parse).
#[test]
fn test_node_table_bad_cell_is_an_error_not_a_panic() {
    let pwl = "[node.r]\ntype = routing\nloc = 0, 40\npwl = 0, 2,\n      1oo, 2,\n";
    let err = IniModelIO::read_model_string(pwl).err().expect("must be an error");
    let msg = format!("{:?}", err);
    assert!(msg.contains("line 4") && msg.contains("'1oo'") && msg.contains("cell 3"), "{msg}");

    let dims = "[node.s]\ntype = storage\nloc = 0, 0\ndimensions = Level, Volume, Area, Spill,\n             0, 0, 0, x,\n";
    let err = IniModelIO::read_model_string(dims).err().expect("must be an error");
    let msg = format!("{:?}", err);
    assert!(msg.contains("'x'") && msg.contains("cell 8"), "{msg}");
}

/// A node table of only a comma is an error, not a panic.
#[test]
fn test_node_table_of_only_a_comma_is_an_error_not_a_panic() {
    for ini in ["[node.r]\ntype = routing\nloc = 0, 40\npwl = ,\n",
                "[node.s]\ntype = storage\nloc = 0, 0\ndimensions = ,\n",
                "[node.l]\ntype = loss\nloc = 0, 0\ntable = ,\n"] {
        let err = IniModelIO::read_model_string(ini).err().expect("must be an error");
        assert!(format!("{:?}", err).contains("Empty item 1"), "{ini}: {err:?}");
    }
}

#[test]
fn test_save_keeps_time_of_day_on_start_and_end() {
    // A 9am start/end on a daily model must survive save and reload, not
    // collapse to a date that reloads at midnight (off the data grid).
    let ini = "[kalix]\n\
               start = 2020-01-02\n\
               end = 2020-01-05\n\
               \n\
               [node.bh]\n\
               type = blackhole\n\
               loc = 1, 2\n";
    let mut model = IniModelIO::read_model_string(ini).expect("model should parse");
    let start = crate::tid::utils::date_string_to_u64_flexible("2020-01-02T09:00:00").unwrap().0;
    let end = crate::tid::utils::date_string_to_u64_flexible("2020-01-05T09:00:00").unwrap().0;
    model.configuration.sim_stepsize = 86400;
    model.configuration.specified_sim_start_timestamp = Some(start);
    model.configuration.specified_sim_end_timestamp = Some(end);

    let out = IniModelIO::model_to_string(&model);
    let reloaded = IniModelIO::read_model_string(&out).expect("saved model should reload");
    assert_eq!(reloaded.configuration.specified_sim_start_timestamp, Some(start), "saved:\n{}", out);
    assert_eq!(reloaded.configuration.specified_sim_end_timestamp, Some(end), "saved:\n{}", out);
}

#[test]
fn test_boolean_properties_are_read_in_any_case() {
    // The reader takes what the modeller meant.
    for (written, expected) in [("true", true), ("True", true), ("TRUE", true),
                                ("false", false), ("False", false), ("FALSE", false)] {
        let ini = format!("[kalix]\n\
                           \n\
                           [node.s]\n\
                           type = storage\n\
                           loc = 5, 6\n\
                           order_through = {}\n\
                           dimensions = 0, 0, 0, 0,\n\
                           \x20            1, 1000, 3, 0\n\
                           ds_1 = bh\n\
                           \n\
                           [node.bh]\n\
                           type = blackhole\n\
                           loc = 1, 2\n", written);
        let model = IniModelIO::read_model_string(&ini)
            .unwrap_or_else(|e| panic!("order_through = {} should load, got: {}", written, e));
        let order_through = model.nodes.iter().find_map(|node| match node {
            crate::nodes::NodeEnum::StorageNode(n) => Some(n.order_through),
            _ => None,
        }).expect("model has a storage");
        assert_eq!(order_through, expected, "order_through = {}", written);
    }
    // demand_carryover shares the reader and alone takes a reset month after the boolean
    for (written, allowed, month) in [("TRUE, 7", true, Some(7)), ("True", true, None),
                                      ("tRuE,7", true, Some(7)), ("FALSE", false, None)] {
        let ini = format!("[kalix]\n\n[node.u]\ntype = unregulated_user\nloc = 1, 2\ndemand_carryover = {}\n", written);
        let model = IniModelIO::read_model_string(&ini)
            .unwrap_or_else(|e| panic!("demand_carryover = {} should load, got: {}", written, e));
        let read = model.nodes.iter().find_map(|node| match node {
            crate::nodes::NodeEnum::UnregulatedUserNode(n) => Some((n.demand_carryover_allowed, n.demand_carryover_reset_month)),
            _ => None,
        }).expect("model has an unregulated user");
        assert_eq!(read, (allowed, month), "demand_carryover = {}", written);
    }
    // Anything else is still refused
    let ini = "[kalix]\n\n[node.s]\ntype = storage\norder_through = yes\ndimensions = 0, 0, 0, 0, 1, 1000, 3, 0\n";
    assert!(IniModelIO::read_model_string(ini).is_err());
}

#[test]
fn test_extra_or_empty_list_parts_are_refused() {
    let load = |node: &str| IniModelIO::read_model_string(&format!("[kalix]\n\n{}\n\n[node.bh]\ntype = blackhole\nloc = 1, 2\n", node));
    let storage = |extra: &str| format!("[node.s]\ntype = storage\nloc = 5, 6\n{}\ndimensions = 0, 0, 0, 0,\n             1, 1000, 3, 0\nds_1 = bh", extra);
    let user = |carryover: &str| format!("[node.u]\ntype = unregulated_user\nloc = 1, 2\ndemand_carryover = {}", carryover);
    let routing = |nlm: &str| format!("[node.r]\ntype = routing\nloc = 1, 2\nnlm = {}", nlm);
    let confluence = |regulated: &str| format!("[node.c]\ntype = confluence\nloc = 1, 2\nregulated = {}", regulated);
    for ok in [storage("order_through = true"), storage("order_through = TRUE,"), user("true, 7"), user("true, 07"),
               user("true,"), user("false"), "[node.a]\ntype = blackhole\nloc = 1, 2,".to_string(), routing("1, 2,")] {
        assert!(load(&ok).is_ok(), "should load: {ok}: {:?}", load(&ok).err());
    }
    // Each refused for its own reason, not by whatever fails first
    for (bad, message) in [(storage("order_through = true, 3"), "Expected 'true' or 'false'"),
                           (user("true, 7, 1"), "at most a month"),
                           (user("false, 7"), "A reset month needs true"),
                           (storage("ds_01_outlet = 0, 10"), "ds_01_outlet"),
                           (storage("ds_01_force_release = 0"), "ds_01_force_release"),
                           (storage("ds_+1_force_release = 0"), "ds_+1_force_release"),
                           (routing("1, 2, 3"), "Expected two values, k and m.")] {
        let err = load(&bad).err().unwrap_or_else(|| panic!("should be refused: {bad}"));
        assert!(format!("{err:?}").contains(message), "{bad}: {err:?}");
    }
    // Refused for the empty part itself, not by a later count or name check.
    for empty in [user("true,,7"), "[node.a]\ntype = blackhole\nloc = 1, 2,,".to_string(),
                  "[node.a]\ntype = blackhole\nloc = 1,,2".to_string(), confluence("bh,, bh"),
                  storage("ds_1_outlet = ,"), routing(",")] {
        let err = load(&empty).err().unwrap_or_else(|| panic!("should be refused: {empty}"));
        assert!(format!("{err:?}").contains("Empty item"), "{empty}: {err:?}");
    }
}

#[test]
fn test_canonical_save_does_not_declare_an_undeclared_constant() {
    // A reference to a constant [const] never declares must keep failing after a save,
    // not come back declared as zero.
    let ini = "[kalix]\nstart = 2000-01-01\nend = 2000-01-03\n\n\
               [node.a]\ntype = inflow\nloc = 0, 0\ninflow = const.k\n\n\
               [const]\nconst.other = 2\n";
    let mut model = IniModelIO::read_model_string(ini).expect("model should parse");
    model.configuration.save_method = SaveMethod::Canonical;
    let saved = IniModelIO::model_to_string(&model);
    assert!(saved.contains("\nother = 2"), "declared constant is saved, bare:\n{}", saved);
    assert!(!saved.contains("k = 0"), "undeclared constant is not saved:\n{}", saved);
}

#[test]
fn test_bad_constant_value_names_the_constant() {
    let ini = "[kalix]\n\n[const]\nconst.k = lots\n";
    let err = IniModelIO::read_model_string(ini).err().expect("bad value is refused").to_string();
    assert!(err.contains("Value for constant 'const.k'") && err.contains("'lots' is not a number"), "{err}");
}

fn const_model(consts: &str) -> String {
    format!("[kalix]\nstart = 2000-01-01\nend = 2000-01-03\n\n\
             [node.a]\ntype = inflow\nloc = 0, 0\ninflow = const.k + const.m\n\n\
             [const]\n{consts}\n\n[outputs]\nnode.a.dsflow\n")
}

#[test]
fn test_bare_const_key_defines_the_prefixed_constant() {
    let mut model = IniModelIO::read_model_string(&const_model("k = 2\nconst.m = 3")).expect("model loads");
    assert_eq!(model.data_cache.constants.get_value_by_name("const.k"), Ok(2.0));
    model.configure().expect("configures");
    model.run().expect("runs");
    let idx = model.data_cache.get_existing_series_idx("node.a.dsflow").unwrap();
    assert_eq!(model.data_cache.series(idx).values, vec![5.0; 3]);
}

#[test]
fn test_const_defined_both_ways_is_refused() {
    let err = IniModelIO::read_model_string(&const_model("k = 2\nconst.k = 3\nconst.m = 1")).err()
        .expect("refused").to_string();
    assert!(err.contains("Constant 'const.k' is already defined on line"), "{err}");
}

#[test]
fn test_invalid_constant_name_is_reported_as_written() {
    let err = IniModelIO::read_model_string(&const_model("1k = 2\nconst.m = 3")).err()
        .expect("refused").to_string();
    assert!(err.contains("Invalid constant name '1k' (a letter first"), "{err}");
}

#[test]
fn test_saves_write_each_constant_key_bare() {
    let mut model = IniModelIO::read_model_string(&const_model("K = 2\nconst.m = 3")).expect("model loads");
    model.configuration.save_method = SaveMethod::Canonical;
    let canonical = IniModelIO::model_to_string(&model);
    assert!(canonical.contains("\n[const]\nk = 2\nm = 3\n"), "{canonical}");

    // An unchanged [const] section is kept as written on a standard save
    model.configuration.save_method = SaveMethod::Standard;
    let unchanged = IniModelIO::model_to_string(&model);
    assert!(unchanged.contains("\n[const]\nK = 2\nconst.m = 3\n"), "{unchanged}");

    // A changed one is re-rendered, every key bare
    model.data_cache.constants.set_value("const.k", 7.0);
    let changed = IniModelIO::model_to_string(&model);
    assert!(changed.contains("\n[const]\nk = 7\nm = 3\n"), "{changed}");
}
