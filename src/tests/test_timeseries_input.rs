use crate::timeseries_input::TimeseriesInput;
use flate2::write::GzEncoder;
use flate2::Compression;
use std::env;
use std::fs;
use std::io::Write;
use std::process;

#[test]
fn test_load() {
    let vts = match TimeseriesInput::load("./src/tests/example_models/1/rex_mpot.csv", None) {
        Ok(v) => v,
        Err(e) => panic!("{}", e),
    };

    //Print
    println!("vts[0].timeseries.len() = {}", vts[0].timeseries.len());
    println!("vts[0].len() = {}", vts[0].len());

    // Assert
    let sum = vts[0].timeseries.sum();
    assert!((sum - 251302.61119047567).abs() < 0.00001);
}


#[test]
fn test_load_2() {
    let vts = match TimeseriesInput::load("./src/tests/example_models/1/rex_rain.csv", None) {
        Ok(v) => v,
        Err(e) => panic!("{}", e),
    };

    //Print
    println!("vts[0].timeseries.len() = {}", vts[0].timeseries.len());
    println!("vts[0].len() = {}", vts[0].len());

    // Assert
    let sum = vts[0].timeseries.sum();
    println!("sum = {}", sum);
    assert!((sum - 310683.1999999939).abs() < 0.00001);
}

#[test]
fn test_name_sanitization() {
    // Load a CSV file
    let vts = match TimeseriesInput::load("./src/tests/example_models/1/rex_rain.csv", None) {
        Ok(v) => v,
        Err(e) => panic!("{}", e),
    };

    // Check that filename is sanitized (dots converted to underscores)
    // "rex_rain.csv" should become "rex_rain_csv"
    assert_eq!(vts[0].source_name, "rex_rain_csv");

    // Check that paths are constructed correctly with sanitization
    // The paths should only contain lowercase a-z, 0-9, underscores, and dots (as delimiters)
    assert!(vts[0].full_colname_path.chars().all(|c|
        c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '.'
    ));
    assert!(vts[0].full_colindex_path.chars().all(|c|
        c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '.'
    ));

    // Print for debugging
    println!("source_name: {}", vts[0].source_name);
    println!("full_colname_path: {}", vts[0].full_colname_path);
    println!("full_colindex_path: {}", vts[0].full_colindex_path);
}

#[test]
fn test_timeseries_input_with_alias() {
    // Load a file with an alias
    let inputs = TimeseriesInput::load("./src/tests/example_data/test.csv", Some("mydata"))
        .expect("Failed to load with alias");

    assert_eq!(inputs.len(), 1);
    let input = &inputs[0];

    // Check that alias is set
    assert_eq!(input.alias, Some("mydata".to_string()));

    // Check auto-generated paths still exist
    assert_eq!(input.full_colname_path, "data.test_csv.by_name.value");
    assert_eq!(input.full_colindex_path, "data.test_csv.by_index.1");

    // Check alias paths are generated
    assert_eq!(
        input.alias_colname_path,
        Some("data.mydata.by_name.value".to_string())
    );
    assert_eq!(
        input.alias_colindex_path,
        Some("data.mydata.by_index.1".to_string())
    );
}

// ---- Pixie input sources ----
//
// The fixture is built at run time by writing an existing CSV's series as a
// Pixie file, so the CSV and Pixie paths are fed the same data and any
// divergence is the reader's doing, not the fixture's.

/// Writes `src/tests/example_data/test.csv` out as `test.pxy` in a unique temp
/// directory and returns its path.
#[cfg(test)]
fn make_pixie_fixture(test_name: &str) -> std::path::PathBuf {
    use crate::io::{csv_io, pixie};

    let dir = env::temp_dir()
        .join("kalix_tests")
        .join(format!("{}_{}", test_name, uuid::Uuid::new_v4()));
    fs::create_dir_all(&dir).unwrap();

    let series = csv_io::read_ts("./src/tests/example_data/test.csv").expect("read source csv");
    let path = dir.join("test.pxy");
    let refs: Vec<&crate::timeseries::Timeseries> = series.iter().collect();
    pixie::write_file(path.to_str().unwrap(), &refs, pixie::Codec::DEFAULT)
        .expect("write pixie fixture");
    path
}

#[cfg(test)]
fn cleanup_fixture(path: &std::path::Path) {
    let _ = fs::remove_dir_all(path.parent().unwrap());
}

/// The source name of a Pixie file is its sanitized file name, as for a CSV.
#[test]
fn test_pixie_source_is_named_by_its_file() {
    let path = make_pixie_fixture("pixie_source_name");
    let inputs = TimeseriesInput::load(&path.display().to_string(), None).expect("load .pxy");

    assert_eq!(inputs[0].source_name, "test_pxy");
    assert_eq!(inputs[0].full_colname_path, "data.test_pxy.by_name.value");

    cleanup_fixture(&path);
}

/// The old Pixie pair is refused by name, whichever half is named, with the
/// conversion to run. Read as CSV it would fail on its first row instead.
#[test]
fn test_old_pixie_pair_is_refused_with_the_conversion() {
    for half in ["./data/rain.pxt", "./data/rain.pxb", "./data/RAIN.PXT"] {
        // TimeseriesInput isn't Debug, so unwrap the Result by hand.
        let msg = match TimeseriesInput::load(half, None) {
            Ok(_) => panic!("should refuse the old pair"),
            Err(e) => e.to_string(),
        };
        assert!(
            msg.contains("kalix convert") && msg.contains(".pxy"),
            "error should give the conversion, got: {}",
            msg
        );
    }
}

/// A Pixie source must read back what the equivalent CSV does: the same
/// column paths (bar the source name) and the same values.
#[test]
fn test_pixie_matches_csv_source() {
    let path = make_pixie_fixture("pixie_vs_csv");
    let from_pixie = TimeseriesInput::load(&path.display().to_string(), None).expect("load pixie");
    let from_csv =
        TimeseriesInput::load("./src/tests/example_data/test.csv", None).expect("load csv");

    assert_eq!(from_pixie.len(), from_csv.len());
    assert_eq!(from_pixie[0].col_name, from_csv[0].col_name);
    assert_eq!(from_pixie[0].full_colname_path, "data.test_pxy.by_name.value");
    assert_eq!(from_csv[0].full_colname_path, "data.test_csv.by_name.value");
    assert_eq!(
        from_pixie[0].timeseries.values,
        from_csv[0].timeseries.values
    );
    assert_eq!(
        from_pixie[0].timeseries.start_timestamp,
        from_csv[0].timeseries.start_timestamp
    );
    assert_eq!(
        from_pixie[0].timeseries.step_size,
        from_csv[0].timeseries.step_size
    );

    cleanup_fixture(&path);
}

/// Create a model and load data with an alias
#[test]
fn test_model_with_aliased_data() {
    use crate::model::Model;
    use crate::model_inputs::DynamicInput;
    use crate::nodes::inflow_node::InflowNode;
    use crate::nodes::NodeEnum;
    
    let mut m = Model::new();
    m.load_input_data("./src/tests/example_data/test.csv", Some("flow_data"))
        .expect("Failed to load input data with alias");

    // Create an inflow node using the aliased reference
    let mut n = InflowNode::new();
    n.name = "my_inflow".to_string();
    n.inflow_input = DynamicInput::from_string(
        "data.flow_data.by_name.value",
        &mut m.data_cache,
        true,
        None,
    )
    .expect("Failed to parse aliased reference");
    m.add_node(NodeEnum::InflowNode(n));

    // Specify outputs
    m.outputs.push("node.my_inflow.dsflow".to_string());

    // Configure and run
    m.configure().expect("Configuration error");
    m.run().expect("Simulation error");

    // Check results
    let ds_idx = m
        .data_cache
        .get_series_idx("node.my_inflow.dsflow", false)
        .unwrap();
    let ans = m.data_cache.series[ds_idx].clone();
    assert_eq!(ans.len(), 6);
    assert_eq!(ans.sum(), 38.1);
}

/// The same model as `test_model_with_aliased_data`, fed from a Pixie file
/// instead of a CSV -- an aliased Pixie source must run and produce identical
/// results, through `configure()`'s step-size validation and all.
#[test]
fn test_model_with_pixie_data() {
    use crate::model::Model;
    use crate::model_inputs::DynamicInput;
    use crate::nodes::inflow_node::InflowNode;
    use crate::nodes::NodeEnum;

    let base_path = make_pixie_fixture("pixie_model_run");

    let mut m = Model::new();
    m.load_input_data(&base_path.display().to_string(), Some("flow_data"))
        .expect("Failed to load Pixie input data with alias");

    let mut n = InflowNode::new();
    n.name = "my_inflow".to_string();
    n.inflow_input = DynamicInput::from_string(
        "data.flow_data.by_name.value",
        &mut m.data_cache,
        true,
        None,
    )
    .expect("Failed to parse aliased reference");
    m.add_node(NodeEnum::InflowNode(n));

    m.outputs.push("node.my_inflow.dsflow".to_string());

    m.configure().expect("Configuration error");
    m.run().expect("Simulation error");

    let ds_idx = m
        .data_cache
        .get_series_idx("node.my_inflow.dsflow", false)
        .unwrap();
    let ans = m.data_cache.series[ds_idx].clone();
    assert_eq!(ans.len(), 6);
    assert_eq!(ans.sum(), 38.1);

    cleanup_fixture(&base_path);
}

/// A `.csv.gz` source loads through the same funnel as `[data]` and
/// `observed_file`, named like any other file.
#[test]
fn test_csv_gz_source_loads_and_is_named_by_file() {
    let path = env::temp_dir().join(format!("kalix_{}_flows.csv.gz", process::id()));
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(b"Date,q\n2020-01-01,1.0\n2020-01-02,2.0\n").unwrap();
    fs::write(&path, encoder.finish().unwrap()).unwrap();

    let result = TimeseriesInput::load(&path.to_string_lossy(), None);
    fs::remove_file(&path).ok();
    let inputs = result.expect("load via .csv.gz");
    let expected = format!("kalix_{}_flows_csv_gz", process::id());
    assert_eq!(inputs[0].source_name, expected);
    assert_eq!(inputs[0].full_colname_path, format!("data.{expected}.by_name.q"));
    assert_eq!(inputs[0].timeseries.values, vec![1.0, 2.0]);
}
