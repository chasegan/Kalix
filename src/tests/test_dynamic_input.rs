/// Tests for DynamicInput functionality
///
/// This module tests the DynamicInput system which allows model inputs to be
/// constants, data references, or complex function expressions.

use crate::model_inputs::DynamicInput;
use crate::model_inputs::dynamic_input::{FoldOp, OptimizedExpressionNode};
use crate::data_management::data_cache::DataCache;
use crate::numerical::opt::optimisable_component::OptimisableComponent;
use crate::timeseries::Timeseries;
use crate::tid::utils::wrap_to_u64;

#[test]
fn test_dynamic_input_constant() {
    let mut data_cache = DataCache::new();

    // Test simple constant
    let input = DynamicInput::from_string("5.0", &mut data_cache, true, None)
        .expect("Failed to parse constant");

    // Should be optimised to Constant variant
    match input {
        DynamicInput::Constant { value, .. } => {
            assert_eq!(value, 5.0);
        }
        _ => panic!("Expected Constant variant"),
    }

    assert_eq!(input.get_value(&mut data_cache), 5.0);
}

#[test]
fn test_dynamic_input_constant_expression() {
    let mut data_cache = DataCache::new();

    // Test constant expression
    let input = DynamicInput::from_string("2 + 3 * 4", &mut data_cache, true, None)
        .expect("Failed to parse expression");

    // Should be optimised to Constant variant (no variables)
    match input {
        DynamicInput::Constant { value, .. } => {
            assert_eq!(value, 14.0); // 2 + (3 * 4) = 14
        }
        _ => panic!("Expected Constant variant for expression with no variables"),
    }
}

#[test]
fn test_dynamic_input_direct_reference() {
    let mut data_cache = DataCache::new();
    // Use a valid timestamp: 2020-01-01 00:00:00 UTC (wrapped)
    let start_timestamp: u64 = wrap_to_u64(1577836800);
    data_cache.initialize(start_timestamp);
    data_cache.set_start_and_stepsize(start_timestamp, 86400);

    // Add some data
    let idx = data_cache.get_or_add_new_series("data.test", true);
    let mut ts = Timeseries::new_daily();
    ts.start_timestamp = start_timestamp;
    ts.push_value(10.0);
    ts.push_value(20.0);
    ts.push_value(30.0);
    data_cache.set_series(idx, ts);

    // Test direct reference
    let input = DynamicInput::from_string("data.test", &mut data_cache, true, None)
        .expect("Failed to parse reference");

    // Should be optimised to DirectReference variant
    match input {
        DynamicInput::DirectReference { .. } => {
            // Correct optimisation!
        }
        _ => panic!("Expected DirectReference variant for single variable"),
    }

    data_cache.set_current_step(0);
    assert_eq!(input.get_value(&mut data_cache), 10.0);

    data_cache.set_current_step(1);
    assert_eq!(input.get_value(&mut data_cache), 20.0);

    data_cache.set_current_step(2);
    assert_eq!(input.get_value(&mut data_cache), 30.0);
}

#[test]
fn test_dynamic_input_function_expression() {
    let mut data_cache = DataCache::new();
    let start_timestamp: u64 = wrap_to_u64(1577836800);
    data_cache.initialize(start_timestamp);
    data_cache.set_start_and_stepsize(start_timestamp, 86400);

    // Add test data
    let idx1 = data_cache.get_or_add_new_series("data.temp", true);
    let mut ts1 = Timeseries::new_daily();
    ts1.start_timestamp = start_timestamp;
    ts1.push_value(25.0);
    ts1.push_value(30.0);
    ts1.push_value(15.0);
    data_cache.set_series(idx1, ts1);

    let idx2 = data_cache.get_or_add_new_series("data.adjustment", true);
    let mut ts2 = Timeseries::new_daily();
    ts2.start_timestamp = start_timestamp;
    ts2.push_value(0.8);
    ts2.push_value(1.2);
    ts2.push_value(0.9);
    data_cache.set_series(idx2, ts2);

    // Test function expression with multiple variables
    let input = DynamicInput::from_string("data.temp * data.adjustment", &mut data_cache, true, None)
        .expect("Failed to parse function");

    // Should be Function variant (multiple variables)
    match input {
        DynamicInput::Function { .. } => {
            // Correct!
        }
        _ => panic!("Expected Function variant for multi-variable expression"),
    }

    data_cache.set_current_step(0);
    assert_eq!(input.get_value(&mut data_cache), 20.0); // 25.0 * 0.8

    data_cache.set_current_step(1);
    assert_eq!(input.get_value(&mut data_cache), 36.0); // 30.0 * 1.2

    data_cache.set_current_step(2);
    assert_eq!(input.get_value(&mut data_cache), 13.5); // 15.0 * 0.9
}

#[test]
fn test_dynamic_input_conditional() {
    let mut data_cache = DataCache::new();
    let start_timestamp: u64 = wrap_to_u64(1577836800);
    data_cache.initialize(start_timestamp);
    data_cache.set_start_and_stepsize(start_timestamp, 86400);

    // Add temperature data
    let idx = data_cache.get_or_add_new_series("data.temperature", true);
    let mut ts = Timeseries::new_daily();
    ts.start_timestamp = start_timestamp;
    ts.push_value(5.0);
    ts.push_value(15.0);
    ts.push_value(25.0);
    data_cache.set_series(idx, ts);

    // Test conditional expression
    let input = DynamicInput::from_string(
        "if(data.temperature > 20, 10.0, 5.0)",
        &mut data_cache,
        true, None
    ).expect("Failed to parse conditional");

    data_cache.set_current_step(0);
    assert_eq!(input.get_value(&mut data_cache), 5.0); // temp=5, not > 20

    data_cache.set_current_step(1);
    assert_eq!(input.get_value(&mut data_cache), 5.0); // temp=15, not > 20

    data_cache.set_current_step(2);
    assert_eq!(input.get_value(&mut data_cache), 10.0); // temp=25, > 20
}

#[test]
fn test_dynamic_input_complex_expression() {
    let mut data_cache = DataCache::new();
    let start_timestamp: u64 = wrap_to_u64(1577836800);
    data_cache.initialize(start_timestamp);
    data_cache.set_start_and_stepsize(start_timestamp, 86400);

    // Add data series with dots in names
    let idx1 = data_cache.get_or_add_new_series("data.rex_rain_csv.by_name.value", true);
    let mut ts1 = Timeseries::new_daily();
    ts1.start_timestamp = start_timestamp;
    ts1.push_value(10.0);
    data_cache.set_series(idx1, ts1);

    let idx2 = data_cache.get_or_add_new_series("data.evap.factor", true);
    let mut ts2 = Timeseries::new_daily();
    ts2.start_timestamp = start_timestamp;
    ts2.push_value(1.5);
    data_cache.set_series(idx2, ts2);

    // Test complex expression with dotted variable names
    let input = DynamicInput::from_string(
        "max(data.rex_rain_csv.by_name.value * data.evap.factor, 0)",
        &mut data_cache,
        true, None
    ).expect("Failed to parse complex expression");

    data_cache.set_current_step(0);
    assert_eq!(input.get_value(&mut data_cache), 15.0); // max(10.0 * 1.5, 0) = 15.0
}

#[test]
fn test_dynamic_input_none() {
    let mut data_cache = DataCache::new();

    // Test empty string
    let input = DynamicInput::from_string("", &mut data_cache, true, None)
        .expect("Failed to parse empty");

    // Should be None variant
    match input {
        DynamicInput::None { .. } => {
            // Correct!
        }
        _ => panic!("Expected None variant for empty string"),
    }

    assert_eq!(input.get_value(&mut data_cache), 0.0);
}

#[test]
fn test_dynamic_input_case_insensitive_data_references() {
    let mut data_cache = DataCache::new();
    let start_timestamp: u64 = wrap_to_u64(1577836800);
    data_cache.initialize(start_timestamp);
    data_cache.set_start_and_stepsize(start_timestamp, 86400);

    // Add series with lowercase name
    let idx = data_cache.get_or_add_new_series("data.evap", true);
    let mut ts = Timeseries::new_daily();
    ts.start_timestamp = start_timestamp;
    ts.push_value(5.0);
    data_cache.set_series(idx, ts);

    // Reference with CAPITALIZED name should work
    let input = DynamicInput::from_string("data.EVAP * 2", &mut data_cache, true, None)
        .expect("Failed to parse capitalized reference");

    data_cache.set_current_step(0);
    assert_eq!(input.get_value(&mut data_cache), 10.0); // 5.0 * 2
}

#[test]
fn test_dynamic_input_mixed_case_data_references() {
    let mut data_cache = DataCache::new();
    let start_timestamp: u64 = wrap_to_u64(1577836800);
    data_cache.initialize(start_timestamp);
    data_cache.set_start_and_stepsize(start_timestamp, 86400);

    // Add series
    let idx_a = data_cache.get_or_add_new_series("data.rainfall", true);
    let mut ts_a = Timeseries::new_daily();
    ts_a.start_timestamp = start_timestamp;
    ts_a.push_value(100.0);
    data_cache.set_series(idx_a, ts_a);

    let idx_b = data_cache.get_or_add_new_series("data.evap", true);
    let mut ts_b = Timeseries::new_daily();
    ts_b.start_timestamp = start_timestamp;
    ts_b.push_value(20.0);
    data_cache.set_series(idx_b, ts_b);

    // Use various capitalizations in expression
    let input = DynamicInput::from_string("data.RAINFALL - data.Evap", &mut data_cache, true, None)
        .expect("Failed to parse mixed case references");

    data_cache.set_current_step(0);
    assert_eq!(input.get_value(&mut data_cache), 80.0); // 100.0 - 20.0
}

#[test]
fn test_dynamic_input_case_insensitive_functions() {
    let mut data_cache = DataCache::new();
    let start_timestamp: u64 = wrap_to_u64(1577836800);
    data_cache.initialize(start_timestamp);
    data_cache.set_start_and_stepsize(start_timestamp, 86400);

    // Add test data
    let idx_a = data_cache.get_or_add_new_series("data.a", true);
    let mut ts_a = Timeseries::new_daily();
    ts_a.start_timestamp = start_timestamp;
    ts_a.push_value(5.0);
    data_cache.set_series(idx_a, ts_a);

    let idx_b = data_cache.get_or_add_new_series("data.b", true);
    let mut ts_b = Timeseries::new_daily();
    ts_b.start_timestamp = start_timestamp;
    ts_b.push_value(3.0);
    data_cache.set_series(idx_b, ts_b);

    data_cache.set_current_step(0);

    // Test MAX (uppercase)
    let input_max = DynamicInput::from_string("MAX(data.a, data.b)", &mut data_cache, true, None)
        .expect("Failed to parse MAX");
    assert_eq!(input_max.get_value(&mut data_cache), 5.0);

    // Test Max (mixed case)
    let input_max_mixed = DynamicInput::from_string("Max(data.a, data.b)", &mut data_cache, true, None)
        .expect("Failed to parse Max");
    assert_eq!(input_max_mixed.get_value(&mut data_cache), 5.0);

    // Test IF (uppercase)
    let input_if = DynamicInput::from_string("IF(data.a > data.b, 10, 20)", &mut data_cache, true, None)
        .expect("Failed to parse IF");
    assert_eq!(input_if.get_value(&mut data_cache), 10.0);

    // Test ABS (uppercase)
    let input_abs = DynamicInput::from_string("ABS(-5)", &mut data_cache, true, None)
        .expect("Failed to parse ABS");
    assert_eq!(input_abs.get_value(&mut data_cache), 5.0);

    // Test SQRT (uppercase)
    let input_sqrt = DynamicInput::from_string("SQRT(16)", &mut data_cache, true, None)
        .expect("Failed to parse SQRT");
    assert_eq!(input_sqrt.get_value(&mut data_cache), 4.0);
}

#[test]
fn test_dynamic_input_direct_constant_reference() {
    let mut data_cache = DataCache::new();

    // Set a constant value
    data_cache.constants.set_value("const.gravity", 9.81);

    // Test direct constant reference
    let input = DynamicInput::from_string("const.gravity", &mut data_cache, true, None)
        .expect("Failed to parse constant reference");

    // Should be optimised to DirectConstantReference variant
    match input {
        DynamicInput::DirectConstantReference { .. } => {
            // Correct optimisation!
        }
        _ => panic!("Expected DirectConstantReference variant for single constant"),
    }

    assert_eq!(input.get_value(&mut data_cache), 9.81);
}

#[test]
fn test_dynamic_input_constant_in_expression() {
    let mut data_cache = DataCache::new();
    let start_timestamp: u64 = wrap_to_u64(1577836800);
    data_cache.initialize(start_timestamp);
    data_cache.set_start_and_stepsize(start_timestamp, 86400);

    // Set a constant
    data_cache.constants.set_value("const.factor", 1.2);

    // Add rainfall data
    let idx = data_cache.get_or_add_new_series("data.rain", true);
    let mut ts = Timeseries::new_daily();
    ts.start_timestamp = start_timestamp;
    ts.push_value(10.0);
    ts.push_value(20.0);
    ts.push_value(30.0);
    data_cache.set_series(idx, ts);

    // Test expression mixing constant and data
    let input = DynamicInput::from_string("const.factor * data.rain", &mut data_cache, true, None)
        .expect("Failed to parse constant expression");

    // Should be Function variant (has both constant and data variable)
    match input {
        DynamicInput::Function { .. } => {
            // Correct!
        }
        _ => panic!("Expected Function variant for expression with constant and data"),
    }

    data_cache.set_current_step(0);
    assert_eq!(input.get_value(&mut data_cache), 12.0); // 1.2 * 10.0

    data_cache.set_current_step(1);
    assert_eq!(input.get_value(&mut data_cache), 24.0); // 1.2 * 20.0

    data_cache.set_current_step(2);
    assert_eq!(input.get_value(&mut data_cache), 36.0); // 1.2 * 30.0
}

#[test]
fn test_dynamic_input_multiple_constants() {
    let mut data_cache = DataCache::new();

    // Set multiple constants
    data_cache.constants.set_value("const.a", 5.0);
    data_cache.constants.set_value("const.b", 3.0);

    // Test expression with multiple constants
    let input = DynamicInput::from_string("const.a + const.b", &mut data_cache, true, None)
        .expect("Failed to parse multi-constant expression");

    // Should be Function variant (multiple variables)
    match input {
        DynamicInput::Function { .. } => {
            // Correct!
        }
        _ => panic!("Expected Function variant for multi-constant expression"),
    }

    assert_eq!(input.get_value(&mut data_cache), 8.0); // 5.0 + 3.0
}

#[test]
fn test_dynamic_input_constant_conditional() {
    let mut data_cache = DataCache::new();
    let start_timestamp: u64 = wrap_to_u64(1577836800);
    data_cache.initialize(start_timestamp);
    data_cache.set_start_and_stepsize(start_timestamp, 86400);

    // Set constant threshold
    data_cache.constants.set_value("const.threshold", 20.0);

    // Add temperature data
    let idx = data_cache.get_or_add_new_series("data.temperature", true);
    let mut ts = Timeseries::new_daily();
    ts.start_timestamp = start_timestamp;
    ts.push_value(15.0);
    ts.push_value(25.0);
    ts.push_value(18.0);
    data_cache.set_series(idx, ts);

    // Test conditional with constant threshold
    let input = DynamicInput::from_string(
        "if(data.temperature > const.threshold, 1.0, 0.0)",
        &mut data_cache,
        true, None
    ).expect("Failed to parse conditional with constant");

    data_cache.set_current_step(0);
    assert_eq!(input.get_value(&mut data_cache), 0.0); // 15.0 not > 20.0

    data_cache.set_current_step(1);
    assert_eq!(input.get_value(&mut data_cache), 1.0); // 25.0 > 20.0

    data_cache.set_current_step(2);
    assert_eq!(input.get_value(&mut data_cache), 0.0); // 18.0 not > 20.0
}

#[test]
fn test_dynamic_input_constant_case_insensitive() {
    let mut data_cache = DataCache::new();

    // Set constant with lowercase
    data_cache.constants.set_value("const.my_constant", 42.0);

    // Reference with mixed case
    let input = DynamicInput::from_string("CONST.MY_CONSTANT * 2", &mut data_cache, true, None)
        .expect("Failed to parse mixed case constant");

    assert_eq!(input.get_value(&mut data_cache), 84.0); // 42.0 * 2
}

#[test]
fn test_dynamic_input_unassigned_constant_registers() {
    let mut data_cache = DataCache::new();

    // Parse expression with constant that hasn't been assigned yet
    let input = DynamicInput::from_string("const.unassigned * 10", &mut data_cache, true, None)
        .expect("Failed to parse unassigned constant");

    // The constant should be registered (but not assigned)
    assert!(data_cache.constants.len() > 0);

    // Validation should fail
    let validation = data_cache.constants.assert_all_constants_have_assigned_values();
    assert!(validation.is_err());
    assert!(validation.unwrap_err().contains("const.unassigned"));

    // Now assign it
    data_cache.constants.set_value("const.unassigned", 5.0);

    // Validation should now pass
    assert!(data_cache.constants.assert_all_constants_have_assigned_values().is_ok());

    // And the expression should evaluate correctly, once its run-constant
    // value is recomputed (Model::run does this at every run start)
    data_cache.refresh_hoisted();
    assert_eq!(input.get_value(&mut data_cache), 50.0); // 5.0 * 10
}

#[test]
fn test_dynamic_input_mixed_case_same_constant() {
    let mut data_cache = DataCache::new();

    // Set a constant
    data_cache.constants.set_value("const.factor", 2.0);

    // Expression uses the same constant with different cases
    // This tests that we don't create duplicate map entries
    let input = DynamicInput::from_string("const.FACTOR + CONST.Factor + CONST.factor", &mut data_cache, true, None)
        .expect("Failed to parse mixed-case constant expression");

    // Should evaluate to 2.0 + 2.0 + 2.0 = 6.0
    // This verifies that all three references resolve to the same constant
    assert_eq!(input.get_value(&mut data_cache), 6.0);
}

#[test]
fn test_dynamic_input_mixed_case_constant_and_data() {
    let mut data_cache = DataCache::new();
    let start_timestamp: u64 = wrap_to_u64(1577836800);
    data_cache.initialize(start_timestamp);
    data_cache.set_start_and_stepsize(start_timestamp, 86400);

    // Set constant
    data_cache.constants.set_value("const.multiplier", 3.0);

    // Add data
    let idx = data_cache.get_or_add_new_series("data.value", true);
    let mut ts = Timeseries::new_daily();
    ts.start_timestamp = start_timestamp;
    ts.push_value(10.0);
    data_cache.set_series(idx, ts);

    // Use mixed cases for both constant and data variable
    let input = DynamicInput::from_string("CONST.MULTIPLIER * DATA.VALUE", &mut data_cache, true, None)
        .expect("Failed to parse mixed-case expression");

    data_cache.set_current_step(0);
    assert_eq!(input.get_value(&mut data_cache), 30.0); // 3.0 * 10.0
}

// ============================================================================
// Tests for node.* namespace (referencing other node outputs)
// ============================================================================

#[test]
fn test_dynamic_input_node_direct_reference() {
    let mut data_cache = DataCache::new();
    let start_timestamp: u64 = wrap_to_u64(1577836800);
    data_cache.initialize(start_timestamp);
    data_cache.set_start_and_stepsize(start_timestamp, 86400);

    // Simulate a node output being recorded (as would happen during simulation)
    let idx = data_cache.get_or_add_new_series("node.upstream.ds_1", false);
    let mut ts = Timeseries::new_daily();
    ts.start_timestamp = start_timestamp;
    ts.push_value(100.0);
    ts.push_value(150.0);
    ts.push_value(200.0);
    data_cache.set_series(idx, ts);

    // Test direct reference to node output
    let input = DynamicInput::from_string("node.upstream.ds_1", &mut data_cache, true, None)
        .expect("Failed to parse node reference");

    // Should be optimised to DirectReference variant
    match input {
        DynamicInput::DirectReference { .. } => {
            // Correct optimisation!
        }
        _ => panic!("Expected DirectReference variant for single node variable"),
    }

    data_cache.set_current_step(0);
    assert_eq!(input.get_value(&mut data_cache), 100.0);

    data_cache.set_current_step(1);
    assert_eq!(input.get_value(&mut data_cache), 150.0);

    data_cache.set_current_step(2);
    assert_eq!(input.get_value(&mut data_cache), 200.0);
}

#[test]
fn test_dynamic_input_node_reference_not_critical() {
    let mut data_cache = DataCache::new();
    let start_timestamp: u64 = wrap_to_u64(1577836800);
    data_cache.initialize(start_timestamp);
    data_cache.set_start_and_stepsize(start_timestamp, 86400);

    // Parse a node reference - should NOT be marked as critical
    let _input = DynamicInput::from_string("node.upstream.ds_1", &mut data_cache, true, None)
        .expect("Failed to parse node reference");

    // Find the series and verify it's NOT critical
    let idx = data_cache.get_existing_series_idx("node.upstream.ds_1")
        .expect("Series should exist");
    assert!(!data_cache.is_critical[idx], "node.* references should NOT be marked as critical");

    // Now parse a data reference with the same flag - should be critical
    let _input2 = DynamicInput::from_string("data.rainfall", &mut data_cache, true, None)
        .expect("Failed to parse data reference");

    let idx2 = data_cache.get_existing_series_idx("data.rainfall")
        .expect("Series should exist");
    assert!(data_cache.is_critical[idx2], "data.* references SHOULD be marked as critical");
}

#[test]
fn test_dynamic_input_node_in_expression() {
    let mut data_cache = DataCache::new();
    let start_timestamp: u64 = wrap_to_u64(1577836800);
    data_cache.initialize(start_timestamp);
    data_cache.set_start_and_stepsize(start_timestamp, 86400);

    // Simulate node outputs
    let idx1 = data_cache.get_or_add_new_series("node.catchment1.dsflow", false);
    let mut ts1 = Timeseries::new_daily();
    ts1.start_timestamp = start_timestamp;
    ts1.push_value(50.0);
    data_cache.set_series(idx1, ts1);

    let idx2 = data_cache.get_or_add_new_series("node.catchment2.dsflow", false);
    let mut ts2 = Timeseries::new_daily();
    ts2.start_timestamp = start_timestamp;
    ts2.push_value(30.0);
    data_cache.set_series(idx2, ts2);

    // Test expression combining two node outputs
    let input = DynamicInput::from_string(
        "node.catchment1.dsflow + node.catchment2.dsflow",
        &mut data_cache,
        true, None
    ).expect("Failed to parse node expression");

    data_cache.set_current_step(0);
    assert_eq!(input.get_value(&mut data_cache), 80.0); // 50.0 + 30.0
}

#[test]
fn test_dynamic_input_node_and_data_mixed() {
    let mut data_cache = DataCache::new();
    let start_timestamp: u64 = wrap_to_u64(1577836800);
    data_cache.initialize(start_timestamp);
    data_cache.set_start_and_stepsize(start_timestamp, 86400);

    // Add input data (critical)
    let idx1 = data_cache.get_or_add_new_series("data.evap_factor", true);
    let mut ts1 = Timeseries::new_daily();
    ts1.start_timestamp = start_timestamp;
    ts1.push_value(0.8);
    data_cache.set_series(idx1, ts1);

    // Simulate node output (not critical)
    let idx2 = data_cache.get_or_add_new_series("node.upstream.dsflow", false);
    let mut ts2 = Timeseries::new_daily();
    ts2.start_timestamp = start_timestamp;
    ts2.push_value(100.0);
    data_cache.set_series(idx2, ts2);

    // Test expression mixing data and node references
    let input = DynamicInput::from_string(
        "node.upstream.dsflow * data.evap_factor",
        &mut data_cache,
        true, None
    ).expect("Failed to parse mixed expression");

    data_cache.set_current_step(0);
    assert_eq!(input.get_value(&mut data_cache), 80.0); // 100.0 * 0.8
}

#[test]
fn test_dynamic_input_node_with_constant() {
    let mut data_cache = DataCache::new();
    let start_timestamp: u64 = wrap_to_u64(1577836800);
    data_cache.initialize(start_timestamp);
    data_cache.set_start_and_stepsize(start_timestamp, 86400);

    // Set a constant
    data_cache.constants.set_value("const.loss_factor", 0.1);

    // Simulate node output
    let idx = data_cache.get_or_add_new_series("node.catchment.dsflow", false);
    let mut ts = Timeseries::new_daily();
    ts.start_timestamp = start_timestamp;
    ts.push_value(1000.0);
    data_cache.set_series(idx, ts);

    // Test expression with constant and node reference
    let input = DynamicInput::from_string(
        "node.catchment.dsflow * (1 - const.loss_factor)",
        &mut data_cache,
        true, None
    ).expect("Failed to parse node + constant expression");

    data_cache.set_current_step(0);
    assert_eq!(input.get_value(&mut data_cache), 900.0); // 1000.0 * 0.9
}

#[test]
fn test_dynamic_input_node_conditional() {
    let mut data_cache = DataCache::new();
    let start_timestamp: u64 = wrap_to_u64(1577836800);
    data_cache.initialize(start_timestamp);
    data_cache.set_start_and_stepsize(start_timestamp, 86400);

    // Simulate node output (storage volume)
    let idx = data_cache.get_or_add_new_series("node.reservoir.volume", false);
    let mut ts = Timeseries::new_daily();
    ts.start_timestamp = start_timestamp;
    ts.push_value(5000.0);  // Below threshold
    ts.push_value(15000.0); // Above threshold
    data_cache.set_series(idx, ts);

    // Test conditional based on node output
    let input = DynamicInput::from_string(
        "if(node.reservoir.volume > 10000, 100, 50)",
        &mut data_cache,
        true, None
    ).expect("Failed to parse node conditional");

    data_cache.set_current_step(0);
    assert_eq!(input.get_value(&mut data_cache), 50.0); // 5000 not > 10000

    data_cache.set_current_step(1);
    assert_eq!(input.get_value(&mut data_cache), 100.0); // 15000 > 10000
}

#[test]
fn test_dynamic_input_node_case_insensitive() {
    let mut data_cache = DataCache::new();
    let start_timestamp: u64 = wrap_to_u64(1577836800);
    data_cache.initialize(start_timestamp);
    data_cache.set_start_and_stepsize(start_timestamp, 86400);

    // Add series with lowercase name
    let idx = data_cache.get_or_add_new_series("node.mynode.dsflow", false);
    let mut ts = Timeseries::new_daily();
    ts.start_timestamp = start_timestamp;
    ts.push_value(42.0);
    data_cache.set_series(idx, ts);

    // Reference with mixed case should work
    let input = DynamicInput::from_string("NODE.MyNode.DSFlow", &mut data_cache, true, None)
        .expect("Failed to parse mixed case node reference");

    data_cache.set_current_step(0);
    assert_eq!(input.get_value(&mut data_cache), 42.0);
}

#[test]
fn test_dynamic_input_node_creates_series_if_not_exists() {
    let mut data_cache = DataCache::new();
    let start_timestamp: u64 = wrap_to_u64(1577836800);
    data_cache.initialize(start_timestamp);
    data_cache.set_start_and_stepsize(start_timestamp, 86400);

    // Parse a node reference before any data exists
    // This simulates parsing during INI load, before nodes initialize
    let _input = DynamicInput::from_string("node.future_node.ds_1", &mut data_cache, true, None)
        .expect("Failed to parse node reference");

    // The series should have been created
    let idx = data_cache.get_existing_series_idx("node.future_node.ds_1");
    assert!(idx.is_some(), "Series should be created for node reference");

    // And it should NOT be marked as critical
    assert!(!data_cache.is_critical[idx.unwrap()], "node.* should not be critical");
}

// ============================================================================
// Tests for temporal offset syntax [offset, default]
// Offset convention: -ve = past, 0 = current, +ve = future
// ============================================================================

#[test]
fn test_dynamic_input_offset_zero_same_as_direct() {
    let mut data_cache = DataCache::new();
    let start_timestamp: u64 = wrap_to_u64(1577836800);
    data_cache.initialize(start_timestamp);
    data_cache.set_start_and_stepsize(start_timestamp, 86400);

    // Add test data
    let idx = data_cache.get_or_add_new_series("data.flow", true);
    let mut ts = Timeseries::new_daily();
    ts.start_timestamp = start_timestamp;
    ts.push_value(100.0);
    ts.push_value(200.0);
    ts.push_value(300.0);
    data_cache.set_series(idx, ts);

    // Parse with offset [0, 0.0] - should optimize to DirectReference (same as no offset)
    let input = DynamicInput::from_string("data.flow[0, 0.0]", &mut data_cache, true, None)
        .expect("Failed to parse offset reference");

    // Should be DirectReference (optimized away the [0, default])
    match input {
        DynamicInput::DirectReference { .. } => {
            // Correct - offset 0 optimizes to DirectReference
        }
        _ => panic!("Expected DirectReference for [0, default] offset"),
    }

    data_cache.set_current_step(2);
    assert_eq!(input.get_value(&mut data_cache), 300.0);
}

#[test]
fn test_dynamic_input_offset_previous_timestep() {
    let mut data_cache = DataCache::new();
    let start_timestamp: u64 = wrap_to_u64(1577836800);
    data_cache.initialize(start_timestamp);
    data_cache.set_start_and_stepsize(start_timestamp, 86400);

    // Add test data - simulating data over 5 days
    let idx = data_cache.get_or_add_new_series("data.flow", true);
    let mut ts = Timeseries::new_daily();
    ts.start_timestamp = start_timestamp;
    ts.push_value(1000.0); // Day 0
    ts.push_value(1100.0); // Day 1
    ts.push_value(1200.0); // Day 2
    ts.push_value(1300.0); // Day 3
    ts.push_value(1400.0); // Day 4
    data_cache.set_series(idx, ts);

    // Parse with offset [-1, 0.0] - yesterday's value, default 0.0
    let input = DynamicInput::from_string("data.flow[-1, 0.0]", &mut data_cache, true, None)
        .expect("Failed to parse offset reference");

    // Should be DirectReferenceWithOffset
    match &input {
        DynamicInput::DirectReferenceWithOffset { offset, default_value, .. } => {
            assert_eq!(*offset, -1);
            assert_eq!(*default_value, 0.0);
        }
        _ => panic!("Expected DirectReferenceWithOffset for [-1, 0.0] offset"),
    }

    // Test at different timesteps
    data_cache.set_current_step(0);
    assert_eq!(input.get_value(&mut data_cache), 0.0); // Default because no previous value

    data_cache.set_current_step(1);
    assert_eq!(input.get_value(&mut data_cache), 1000.0); // Yesterday was Day 0

    data_cache.set_current_step(2);
    assert_eq!(input.get_value(&mut data_cache), 1100.0); // Yesterday was Day 1

    data_cache.set_current_step(4);
    assert_eq!(input.get_value(&mut data_cache), 1300.0); // Yesterday was Day 3
}

#[test]
fn test_dynamic_input_offset_with_nonzero_default() {
    let mut data_cache = DataCache::new();
    let start_timestamp: u64 = wrap_to_u64(1577836800);
    data_cache.initialize(start_timestamp);
    data_cache.set_start_and_stepsize(start_timestamp, 86400);

    // Add test data
    let idx = data_cache.get_or_add_new_series("data.volume", true);
    let mut ts = Timeseries::new_daily();
    ts.start_timestamp = start_timestamp;
    ts.push_value(5000.0);
    ts.push_value(6000.0);
    data_cache.set_series(idx, ts);

    // Parse with offset [-1, 5000.0] - default to initial volume
    let input = DynamicInput::from_string("data.volume[-1, 5000.0]", &mut data_cache, true, None)
        .expect("Failed to parse offset reference");

    // At step 0, no yesterday - should return default 5000.0
    data_cache.set_current_step(0);
    assert_eq!(input.get_value(&mut data_cache), 5000.0);

    // At step 1, yesterday was 5000.0
    data_cache.set_current_step(1);
    assert_eq!(input.get_value(&mut data_cache), 5000.0);
}

#[test]
fn test_dynamic_input_offset_multiple_days() {
    let mut data_cache = DataCache::new();
    let start_timestamp: u64 = wrap_to_u64(1577836800);
    data_cache.initialize(start_timestamp);
    data_cache.set_start_and_stepsize(start_timestamp, 86400);

    // Add test data
    let idx = data_cache.get_or_add_new_series("data.rainfall", true);
    let mut ts = Timeseries::new_daily();
    ts.start_timestamp = start_timestamp;
    for i in 0..10 {
        ts.push_value((i * 10) as f64);
    }
    data_cache.set_series(idx, ts);

    // Parse with offset [-3, -999.0] - value from 3 days ago, obvious default
    let input = DynamicInput::from_string("data.rainfall[-3, -999.0]", &mut data_cache, true, None)
        .expect("Failed to parse offset reference");

    data_cache.set_current_step(5);
    assert_eq!(input.get_value(&mut data_cache), 20.0); // 3 days ago was step 2 (value=20)

    data_cache.set_current_step(9);
    assert_eq!(input.get_value(&mut data_cache), 60.0); // 3 days ago was step 6 (value=60)

    // Edge case: offset exceeds current step - returns default
    data_cache.set_current_step(2);
    assert_eq!(input.get_value(&mut data_cache), -999.0); // Can't go back 3 days from day 2
}

#[test]
fn test_dynamic_input_offset_in_expression() {
    let mut data_cache = DataCache::new();
    let start_timestamp: u64 = wrap_to_u64(1577836800);
    data_cache.initialize(start_timestamp);
    data_cache.set_start_and_stepsize(start_timestamp, 86400);

    // Add test data for current flow
    let idx1 = data_cache.get_or_add_new_series("data.dam.dsflow", false);
    let mut ts1 = Timeseries::new_daily();
    ts1.start_timestamp = start_timestamp;
    ts1.push_value(100.0);
    ts1.push_value(150.0);
    ts1.push_value(200.0);
    data_cache.set_series(idx1, ts1);

    // Expression: current flow minus yesterday's flow (change in flow)
    // Default to current flow so day 0 shows 0 change
    let input = DynamicInput::from_string(
        "data.dam.dsflow - data.dam.dsflow[-1, 100.0]",
        &mut data_cache,
        true, None
    ).expect("Failed to parse expression with offset");

    data_cache.set_current_step(0);
    assert_eq!(input.get_value(&mut data_cache), 0.0); // 100 - 100 (default)

    data_cache.set_current_step(1);
    assert_eq!(input.get_value(&mut data_cache), 50.0); // 150 - 100

    data_cache.set_current_step(2);
    assert_eq!(input.get_value(&mut data_cache), 50.0); // 200 - 150
}

#[test]
fn test_dynamic_input_offset_in_conditional() {
    let mut data_cache = DataCache::new();
    let start_timestamp: u64 = wrap_to_u64(1577836800);
    data_cache.initialize(start_timestamp);
    data_cache.set_start_and_stepsize(start_timestamp, 86400);

    // Add storage volume data (increasing)
    let idx = data_cache.get_or_add_new_series("data.reservoir.volume", false);
    let mut ts = Timeseries::new_daily();
    ts.start_timestamp = start_timestamp;
    ts.push_value(5000.0);
    ts.push_value(6000.0);
    ts.push_value(5500.0); // Decreased
    ts.push_value(7000.0); // Increased
    data_cache.set_series(idx, ts);

    // Expression: if volume increased compared to yesterday, return 1, else 0
    // Default yesterday to 0 so first day always shows "increased"
    let input = DynamicInput::from_string(
        "if(data.reservoir.volume > data.reservoir.volume[-1, 0.0], 1, 0)",
        &mut data_cache,
        true, None
    ).expect("Failed to parse conditional with offset");

    data_cache.set_current_step(0);
    assert_eq!(input.get_value(&mut data_cache), 1.0); // 5000 > 0 (default)

    data_cache.set_current_step(1);
    assert_eq!(input.get_value(&mut data_cache), 1.0); // 6000 > 5000 (increased)

    data_cache.set_current_step(2);
    assert_eq!(input.get_value(&mut data_cache), 0.0); // 5500 not > 6000 (decreased)

    data_cache.set_current_step(3);
    assert_eq!(input.get_value(&mut data_cache), 1.0); // 7000 > 5500 (increased)
}

#[test]
fn test_dynamic_input_offset_constant_not_supported() {
    let mut data_cache = DataCache::new();

    // Set a constant
    data_cache.constants.set_value("const.threshold", 100.0);

    // Offset on constants should fail
    let result = DynamicInput::from_string("const.threshold[-1, 0.0]", &mut data_cache, true, None);
    assert!(result.is_err(), "Offset syntax should not be supported for constants");
    assert!(result.unwrap_err().contains("not supported for constants"));
}

#[test]
fn test_dynamic_input_offset_requires_default() {
    let mut data_cache = DataCache::new();
    data_cache.get_or_add_new_series("data.test", true);

    // Missing default should fail at parse time
    let result = DynamicInput::from_string("data.test[-1]", &mut data_cache, true, None);
    assert!(result.is_err(), "Offset syntax should require default value");
    assert!(result.unwrap_err().contains("requires default value"));
}

#[test]
fn test_dynamic_input_offset_negative_default() {
    let mut data_cache = DataCache::new();
    let start_timestamp: u64 = wrap_to_u64(1577836800);
    data_cache.initialize(start_timestamp);
    data_cache.set_start_and_stepsize(start_timestamp, 86400);

    let idx = data_cache.get_or_add_new_series("data.temp", true);
    let mut ts = Timeseries::new_daily();
    ts.start_timestamp = start_timestamp;
    ts.push_value(20.0);
    data_cache.set_series(idx, ts);

    // Negative default value should work (e.g., for temperatures)
    let input = DynamicInput::from_string("data.temp[-1, -10.0]", &mut data_cache, true, None)
        .expect("Failed to parse offset with negative default");

    data_cache.set_current_step(0);
    assert_eq!(input.get_value(&mut data_cache), -10.0); // Returns negative default
}

#[test]
fn test_dynamic_input_offset_nan_default() {
    let mut data_cache = DataCache::new();
    let start_timestamp: u64 = wrap_to_u64(1577836800);
    data_cache.initialize(start_timestamp);
    data_cache.set_start_and_stepsize(start_timestamp, 86400);

    let idx = data_cache.get_or_add_new_series("data.flow", true);
    let mut ts = Timeseries::new_daily();
    ts.start_timestamp = start_timestamp;
    ts.push_value(100.0);
    ts.push_value(200.0);
    data_cache.set_series(idx, ts);

    // NaN default - makes missing data explicit in output
    let input = DynamicInput::from_string("data.flow[-1, nan]", &mut data_cache, true, None)
        .expect("Failed to parse offset with nan default");

    data_cache.set_current_step(0);
    assert!(input.get_value(&mut data_cache).is_nan()); // Returns NaN default

    data_cache.set_current_step(1);
    assert_eq!(input.get_value(&mut data_cache), 100.0); // Normal lookback works

    // Also test case-insensitive: NaN, NAN
    let input2 = DynamicInput::from_string("data.flow[-1, NaN]", &mut data_cache, true, None)
        .expect("Failed to parse offset with NaN default");
    data_cache.set_current_step(0);
    assert!(input2.get_value(&mut data_cache).is_nan());

    let input3 = DynamicInput::from_string("data.flow[-1, NAN]", &mut data_cache, true, None)
        .expect("Failed to parse offset with NAN default");
    data_cache.set_current_step(0);
    assert!(input3.get_value(&mut data_cache).is_nan());
}

// ============================================================================
// Tests for forward lookups (positive offsets)
// ============================================================================

#[test]
fn test_dynamic_input_forward_lookup() {
    let mut data_cache = DataCache::new();
    let start_timestamp: u64 = wrap_to_u64(1577836800);
    data_cache.initialize(start_timestamp);
    data_cache.set_start_and_stepsize(start_timestamp, 86400);

    // Pre-populate data for entire simulation period
    let idx = data_cache.get_or_add_new_series("data.forecast", true);
    let mut ts = Timeseries::new_daily();
    ts.start_timestamp = start_timestamp;
    ts.push_value(100.0); // day 0
    ts.push_value(150.0); // day 1
    ts.push_value(200.0); // day 2
    ts.push_value(250.0); // day 3
    data_cache.set_series(idx, ts);

    // Forward lookup: tomorrow's value
    let input = DynamicInput::from_string("data.forecast[1, -999.0]", &mut data_cache, true, None)
        .expect("Failed to parse forward lookup");

    data_cache.set_current_step(0);
    assert_eq!(input.get_value(&mut data_cache), 150.0); // Tomorrow (day 1)

    data_cache.set_current_step(1);
    assert_eq!(input.get_value(&mut data_cache), 200.0); // Tomorrow (day 2)

    data_cache.set_current_step(2);
    assert_eq!(input.get_value(&mut data_cache), 250.0); // Tomorrow (day 3)

    // Edge case: at end of data, forward lookup returns default
    data_cache.set_current_step(3);
    assert_eq!(input.get_value(&mut data_cache), -999.0); // No day 4, returns default
}

#[test]
fn test_dynamic_input_forward_lookup_rejected_for_node() {
    let mut data_cache = DataCache::new();
    data_cache.get_or_add_new_series("node.dam.storage", false);

    // Forward lookup on node.* should fail - future values haven't been computed
    let result = DynamicInput::from_string("node.dam.storage[1, 0.0]", &mut data_cache, true, None);
    assert!(result.is_err(), "Forward lookup should be rejected for node.*");
    assert!(result.unwrap_err().contains("Forward lookup not supported"));
}

/// Account state and RAS series are computed during the run, as node outputs
/// and vars are, so none of them can be read forward.
#[test]
fn a_forward_lookup_is_refused_for_every_computed_series() {
    for name in ["node.dam.storage", "var.demand", "acc.town.balance", "ras.north.allocation"] {
        for expression in [format!("{name}[1, 0.0]"), format!("2 * {name}[1, 0.0]")] {
            let mut data_cache = DataCache::new();
            data_cache.get_or_add_new_series(name, false);
            let error = DynamicInput::from_string(&expression, &mut data_cache, true, None)
                .expect_err(&format!("'{expression}' reads a value the run has not computed"));
            assert_eq!(error, format!("Forward lookup not supported for computed series: {name}"));
        }
    }
}

/// The cache learns how far back and how far forward the model's expressions
/// read as each one is built, whichever way the expression is lowered.
#[test]
fn the_cache_counts_the_furthest_lookback_and_lookahead() {
    let mut data_cache = DataCache::new();
    assert_eq!((data_cache.max_lookback(), data_cache.max_lookahead()), (0, 0));

    // No offset at all, and a function that keeps its own state.
    DynamicInput::from_string("data.rain * 2", &mut data_cache, true, None).unwrap();
    DynamicInput::from_string("moving_sum(data.rain, 365, 0.0)", &mut data_cache, true, None).unwrap();
    assert_eq!((data_cache.max_lookback(), data_cache.max_lookahead()), (0, 0));

    // A reference on its own.
    DynamicInput::from_string("data.rain[-2, 0.0]", &mut data_cache, true, None).unwrap();
    assert_eq!((data_cache.max_lookback(), data_cache.max_lookahead()), (2, 0));

    // A reference inside an expression, and a forward read of an input.
    DynamicInput::from_string("max(node.dam.storage[-5, 0.0], data.rain[3, 0.0])", &mut data_cache, true, None).unwrap();
    assert_eq!((data_cache.max_lookback(), data_cache.max_lookahead()), (5, 3));

    // A block, where the offset is in a statement.
    DynamicInput::from_string("{ a = data.rain[-7, 0.0]; a + 1 }", &mut data_cache, true, None).unwrap();
    assert_eq!((data_cache.max_lookback(), data_cache.max_lookahead()), (7, 3));

    // A function, where the offset is in the body and not in the call.
    data_cache.fns.parse_and_insert("last_week(x)", "x + data.rain[-9, 0.0]").unwrap();
    DynamicInput::from_string("fn.last_week(1)", &mut data_cache, true, None).unwrap();
    assert_eq!((data_cache.max_lookback(), data_cache.max_lookahead()), (9, 3));

    // A reference to the node's own output, written with `this`.
    DynamicInput::from_string("this.storage[-11, 0.0]", &mut data_cache, true, Some("node.dam")).unwrap();
    assert_eq!((data_cache.max_lookback(), data_cache.max_lookahead()), (11, 3));

    // A shorter reach never lowers the count.
    DynamicInput::from_string("data.rain[-1, 0.0]", &mut data_cache, true, None).unwrap();
    assert_eq!((data_cache.max_lookback(), data_cache.max_lookahead()), (11, 3));
}

// ============================================================================
// Tests for sim.* namespace (simulation context variables)
// ============================================================================

#[test]
fn test_sim_year() {
    let mut data_cache = DataCache::new();
    // 2020-06-15 12:00:00 UTC
    let start_timestamp: u64 = wrap_to_u64(1592222400);
    data_cache.initialize(start_timestamp);
    data_cache.set_start_and_stepsize(start_timestamp, 86400);
    data_cache.set_current_step(0);

    let input = DynamicInput::from_string("sim.year", &mut data_cache, true, None)
        .expect("Failed to parse sim.year");

    assert_eq!(input.get_value(&mut data_cache), 2020.0);
}

#[test]
fn test_sim_month() {
    let mut data_cache = DataCache::new();
    // 2020-06-15 12:00:00 UTC
    let start_timestamp: u64 = wrap_to_u64(1592222400);
    data_cache.initialize(start_timestamp);
    data_cache.set_start_and_stepsize(start_timestamp, 86400);
    data_cache.set_current_step(0);

    let input = DynamicInput::from_string("sim.month", &mut data_cache, true, None)
        .expect("Failed to parse sim.month");

    assert_eq!(input.get_value(&mut data_cache), 6.0);
}

#[test]
fn test_sim_day() {
    let mut data_cache = DataCache::new();
    // 2020-06-15 12:00:00 UTC
    let start_timestamp: u64 = wrap_to_u64(1592222400);
    data_cache.initialize(start_timestamp);
    data_cache.set_start_and_stepsize(start_timestamp, 86400);
    data_cache.set_current_step(0);

    let input = DynamicInput::from_string("sim.day", &mut data_cache, true, None)
        .expect("Failed to parse sim.day");

    assert_eq!(input.get_value(&mut data_cache), 15.0);
}

#[test]
fn test_sim_day_of_year() {
    let mut data_cache = DataCache::new();
    // 2020-06-15 12:00:00 UTC - day 167 of a leap year
    // Jan=31, Feb=29, Mar=31, Apr=30, May=31, Jun 1-15 = 31+29+31+30+31+15 = 167
    let start_timestamp: u64 = wrap_to_u64(1592222400);
    data_cache.initialize(start_timestamp);
    data_cache.set_start_and_stepsize(start_timestamp, 86400);
    data_cache.set_current_step(0);

    let input = DynamicInput::from_string("sim.day_of_year", &mut data_cache, true, None)
        .expect("Failed to parse sim.day_of_year");

    assert_eq!(input.get_value(&mut data_cache), 167.0);
}

#[test]
fn test_sim_day_of_year_non_leap() {
    let mut data_cache = DataCache::new();
    // 2019-03-01 12:00:00 UTC - day 60 of a non-leap year
    // Jan=31, Feb=28, Mar 1 = 31+28+1 = 60
    let start_timestamp: u64 = wrap_to_u64(1551441600);
    data_cache.initialize(start_timestamp);
    data_cache.set_start_and_stepsize(start_timestamp, 86400);
    data_cache.set_current_step(0);

    let input = DynamicInput::from_string("sim.day_of_year", &mut data_cache, true, None)
        .expect("Failed to parse sim.day_of_year");

    assert_eq!(input.get_value(&mut data_cache), 60.0);
}

#[test]
fn test_sim_day_of_year_leap_year() {
    let mut data_cache = DataCache::new();
    // 2020-03-01 12:00:00 UTC - day 61 of a leap year
    // Jan=31, Feb=29, Mar 1 = 31+29+1 = 61
    let start_timestamp: u64 = wrap_to_u64(1583064000);
    data_cache.initialize(start_timestamp);
    data_cache.set_start_and_stepsize(start_timestamp, 86400);
    data_cache.set_current_step(0);

    let input = DynamicInput::from_string("sim.day_of_year", &mut data_cache, true, None)
        .expect("Failed to parse sim.day_of_year");

    assert_eq!(input.get_value(&mut data_cache), 61.0);
}

#[test]
fn test_sim_step() {
    let mut data_cache = DataCache::new();
    let start_timestamp: u64 = wrap_to_u64(1592222400);
    data_cache.initialize(start_timestamp);
    data_cache.set_start_and_stepsize(start_timestamp, 86400);

    let input = DynamicInput::from_string("sim.step", &mut data_cache, true, None)
        .expect("Failed to parse sim.step");

    data_cache.set_current_step(0);
    assert_eq!(input.get_value(&mut data_cache), 0.0);

    data_cache.set_current_step(10);
    assert_eq!(input.get_value(&mut data_cache), 10.0);

    data_cache.set_current_step(365);
    assert_eq!(input.get_value(&mut data_cache), 365.0);
}

#[test]
fn test_sim_in_expression() {
    let mut data_cache = DataCache::new();
    // 2020-07-15 - summer month
    let start_timestamp: u64 = wrap_to_u64(1594814400);
    data_cache.initialize(start_timestamp);
    data_cache.set_start_and_stepsize(start_timestamp, 86400);
    data_cache.set_current_step(0);

    // Test conditional based on month (summer = June-August)
    let input = DynamicInput::from_string(
        "if(sim.month >= 6 && sim.month <= 8, 1.5, 1.0)",
        &mut data_cache,
        true, None
    ).expect("Failed to parse conditional with sim.month");

    // July is summer, should return 1.5
    assert_eq!(input.get_value(&mut data_cache), 1.5);
}

#[test]
fn test_sim_in_arithmetic() {
    let mut data_cache = DataCache::new();
    // 2020-06-15
    let start_timestamp: u64 = wrap_to_u64(1592222400);
    data_cache.initialize(start_timestamp);
    data_cache.set_start_and_stepsize(start_timestamp, 86400);
    data_cache.set_current_step(0);

    // Test arithmetic with sim values
    let input = DynamicInput::from_string("sim.year + sim.month", &mut data_cache, true, None)
        .expect("Failed to parse sim arithmetic");

    assert_eq!(input.get_value(&mut data_cache), 2026.0); // 2020 + 6
}

#[test]
fn test_sim_case_insensitive() {
    let mut data_cache = DataCache::new();
    let start_timestamp: u64 = wrap_to_u64(1592222400);
    data_cache.initialize(start_timestamp);
    data_cache.set_start_and_stepsize(start_timestamp, 86400);
    data_cache.set_current_step(0);

    // Test various case combinations
    let input1 = DynamicInput::from_string("SIM.YEAR", &mut data_cache, true, None)
        .expect("Failed to parse SIM.YEAR");
    let input2 = DynamicInput::from_string("Sim.Month", &mut data_cache, true, None)
        .expect("Failed to parse Sim.Month");
    let input3 = DynamicInput::from_string("SIM.day_of_year", &mut data_cache, true, None)
        .expect("Failed to parse SIM.day_of_year");

    assert_eq!(input1.get_value(&mut data_cache), 2020.0);
    assert_eq!(input2.get_value(&mut data_cache), 6.0);
    assert_eq!(input3.get_value(&mut data_cache), 167.0);
}

#[test]
fn test_sim_offset_not_supported() {
    let mut data_cache = DataCache::new();
    let start_timestamp: u64 = wrap_to_u64(1592222400);
    data_cache.initialize(start_timestamp);
    data_cache.set_start_and_stepsize(start_timestamp, 86400);

    // Offset syntax should not be supported for sim.* variables
    let result = DynamicInput::from_string("sim.year[1, 0]", &mut data_cache, true, None);
    assert!(result.is_err());
    assert!(result.unwrap_err().contains("Offset syntax not supported"));
}

#[test]
fn test_sim_with_data_reference() {
    let mut data_cache = DataCache::new();
    let start_timestamp: u64 = wrap_to_u64(1592222400);
    data_cache.initialize(start_timestamp);
    data_cache.set_start_and_stepsize(start_timestamp, 86400);

    // Add some data
    let idx = data_cache.get_or_add_new_series("data.base_value", true);
    let mut ts = Timeseries::new_daily();
    ts.start_timestamp = start_timestamp;
    ts.push_value(100.0);
    data_cache.set_series(idx, ts);

    data_cache.set_current_step(0);

    // Mix sim.* with data.* reference
    let input = DynamicInput::from_string(
        "data.base_value * (1 + (sim.month - 6) * 0.1)",
        &mut data_cache,
        true, None
    ).expect("Failed to parse mixed expression");

    // month=6, so (6-6)*0.1 = 0, result = 100 * 1 = 100
    assert_eq!(input.get_value(&mut data_cache), 100.0);
}

// ============================================================================
// Tests for "this." self-reference expansion
// ============================================================================

#[test]
fn test_this_simple_reference() {
    let mut data_cache = DataCache::new();
    let start_timestamp: u64 = wrap_to_u64(1577836800);
    data_cache.initialize(start_timestamp);
    data_cache.set_start_and_stepsize(start_timestamp, 86400);

    // Register a node output series and populate it
    let idx = data_cache.get_or_add_new_series("node.my_dam.volume", false);
    let mut ts = Timeseries::new_daily();
    ts.start_timestamp = start_timestamp;
    ts.push_value(42.0);
    data_cache.set_series(idx, ts);
    data_cache.set_current_step(0);

    // Parse "this.volume" with self_context = "node.my_dam"
    let input = DynamicInput::from_string(
        "this.volume", &mut data_cache, false, Some("node.my_dam")
    ).expect("Failed to parse this. reference");

    // Should resolve to the node output
    assert_eq!(input.get_value(&mut data_cache), 42.0);

    // Round-trip should preserve "this.volume"
    assert_eq!(input.to_string(), "this.volume");
}

#[test]
fn test_this_in_expression() {
    let mut data_cache = DataCache::new();
    let start_timestamp: u64 = wrap_to_u64(1577836800);
    data_cache.initialize(start_timestamp);
    data_cache.set_start_and_stepsize(start_timestamp, 86400);

    // Register node output and data series
    let idx1 = data_cache.get_or_add_new_series("node.big_node.dsflow", false);
    let idx2 = data_cache.get_or_add_new_series("data.threshold", false);
    let mut ts1 = Timeseries::new_daily();
    ts1.start_timestamp = start_timestamp;
    ts1.push_value(100.0);
    data_cache.set_series(idx1, ts1);
    let mut ts2 = Timeseries::new_daily();
    ts2.start_timestamp = start_timestamp;
    ts2.push_value(30.0);
    data_cache.set_series(idx2, ts2);
    data_cache.set_current_step(0);

    // Parse expression mixing this. with data.
    let input = DynamicInput::from_string(
        "this.dsflow - data.threshold", &mut data_cache, false, Some("node.big_node")
    ).expect("Failed to parse expression with this.");

    assert_eq!(input.get_value(&mut data_cache), 70.0);
    assert_eq!(input.to_string(), "this.dsflow - data.threshold");
}

#[test]
fn test_this_not_replaced_inside_node_name() {
    let mut data_cache = DataCache::new();
    let start_timestamp: u64 = wrap_to_u64(1577836800);
    data_cache.initialize(start_timestamp);
    data_cache.set_start_and_stepsize(start_timestamp, 86400);

    // Register a node with "this" embedded in its name
    let idx = data_cache.get_or_add_new_series("node.that_and_this.inflow", false);
    let mut ts = Timeseries::new_daily();
    ts.start_timestamp = start_timestamp;
    ts.push_value(55.0);
    data_cache.set_series(idx, ts);
    data_cache.set_current_step(0);

    // "this." inside the node name should NOT be expanded
    let input = DynamicInput::from_string(
        "node.that_and_this.inflow", &mut data_cache, false, Some("node.other_node")
    ).expect("Failed to parse node reference with 'this' in name");

    assert_eq!(input.get_value(&mut data_cache), 55.0);
}

#[test]
fn test_this_without_context_is_passthrough() {
    let mut data_cache = DataCache::new();
    let start_timestamp: u64 = wrap_to_u64(1577836800);
    data_cache.initialize(start_timestamp);
    data_cache.set_start_and_stepsize(start_timestamp, 86400);

    // With self_context=None, "this." is not expanded, so it gets treated as a
    // literal variable name "this.dsflow" rather than being resolved to a node output.
    // Verify it creates a separate series from "node.mynode.dsflow".
    let idx_node = data_cache.get_or_add_new_series("node.mynode.dsflow", false);
    let mut ts = Timeseries::new_daily();
    ts.start_timestamp = start_timestamp;
    ts.push_value(99.0);
    data_cache.set_series(idx_node, ts);

    let input = DynamicInput::from_string(
        "this.dsflow", &mut data_cache, false, None
    ).expect("Parses as a literal variable name");

    // The input should NOT resolve to node.mynode.dsflow — it should
    // have created a separate "this.dsflow" series (different index)
    match &input {
        DynamicInput::DirectReference { idx, .. } => {
            assert_ne!(*idx, idx_node, "this.dsflow should not resolve to node.mynode.dsflow");
        }
        _ => panic!("Expected DirectReference variant"),
    }
}

#[test]
fn test_this_multiple_references() {
    let mut data_cache = DataCache::new();
    let start_timestamp: u64 = wrap_to_u64(1577836800);
    data_cache.initialize(start_timestamp);
    data_cache.set_start_and_stepsize(start_timestamp, 86400);

    let idx1 = data_cache.get_or_add_new_series("node.mynode.dsflow", false);
    let idx2 = data_cache.get_or_add_new_series("node.mynode.usflow", false);
    let mut ts1 = Timeseries::new_daily();
    ts1.start_timestamp = start_timestamp;
    ts1.push_value(80.0);
    data_cache.set_series(idx1, ts1);
    let mut ts2 = Timeseries::new_daily();
    ts2.start_timestamp = start_timestamp;
    ts2.push_value(50.0);
    data_cache.set_series(idx2, ts2);
    data_cache.set_current_step(0);

    // Expression with multiple this. references
    let input = DynamicInput::from_string(
        "this.dsflow - this.usflow", &mut data_cache, false, Some("node.mynode")
    ).expect("Failed to parse multiple this. references");

    assert_eq!(input.get_value(&mut data_cache), 30.0);
    assert_eq!(input.to_string(), "this.dsflow - this.usflow");
}


// ---------------------------------------------------------------------------
// Tests for the lowered hot-path evaluator (2026-07): construction-time
// validation, short-circuiting, and fold semantics. Each expression references
// a data series so it stays a Function variant (constant-only expressions are
// folded at parse time and never reach the optimised evaluator).
// ---------------------------------------------------------------------------

/// Build a cache with a single series "data.x" holding the given values.
fn cache_with_x(values: &[f64]) -> DataCache {
    let mut data_cache = DataCache::new();
    let start_timestamp: u64 = wrap_to_u64(1577836800);
    data_cache.initialize(start_timestamp);
    data_cache.set_start_and_stepsize(start_timestamp, 86400);
    let idx = data_cache.get_or_add_new_series("data.x", true);
    let mut ts = Timeseries::new_daily();
    ts.start_timestamp = start_timestamp;
    for &v in values {
        ts.push_value(v);
    }
    data_cache.set_series(idx, ts);
    data_cache.set_current_step(0);
    data_cache
}

fn eval_x(expression: &str, x: f64) -> f64 {
    let mut data_cache = cache_with_x(&[x]);
    let input = DynamicInput::from_string(expression, &mut data_cache, true, None)
        .unwrap_or_else(|e| panic!("'{}' failed to parse: {}", expression, e));
    input.get_value(&mut data_cache)
}

/// A Function's step-0 read list holds every zero-offset reference, from
/// every branch, in tree order; offset references are not in it.
#[test]
fn test_function_read_list_in_tree_order() {
    let mut data_cache = cache_with_x(&[1.0]);
    for name in ["data.y", "data.z"] {
        data_cache.get_or_add_new_series(name, true);
    }
    let input = DynamicInput::from_string(
        "if(data.x > 0, data.y, data.z + data.x[-1, 0])", &mut data_cache, true, None).unwrap();
    let idx = |n: &str| data_cache.get_existing_series_idx(n).unwrap();
    match input {
        DynamicInput::Function { reads, .. } =>
            assert_eq!(&*reads, &[idx("data.x"), idx("data.y"), idx("data.z")]),
        other => panic!("expected Function, got {:?}", other),
    }
}

/// Subtrees of literals fold to their value at load; anything that reads the
/// run stays in the tree.
#[test]
fn test_literal_subtrees_fold() {
    let mut data_cache = cache_with_x(&[3.0]);
    let input = DynamicInput::from_string("0.01 * 2 * data.x + sqrt(16)", &mut data_cache, true, None).unwrap();
    match &input {
        DynamicInput::Function { optimised_ast: OptimizedExpressionNode::BinaryOp { left, right, .. }, .. } => {
            assert!(matches!(**right, OptimizedExpressionNode::Constant { value } if value == 4.0));
            match &**left {
                OptimizedExpressionNode::BinaryOp { left, .. } =>
                    assert!(matches!(**left, OptimizedExpressionNode::Constant { value } if value == 0.01 * 2.0)),
                other => panic!("expected 0.02 * data.x, got {:?}", other),
            }
        }
        other => panic!("expected a Function sum, got {:?}", other),
    }
    assert_eq!(input.get_value(&mut data_cache), 0.01 * 2.0 * 3.0 + 4.0);

    // The calendar is read every step, even with a literal offset.
    let month = DynamicInput::from_string("month_at(3) + data.x", &mut data_cache, true, None).unwrap();
    assert!(matches!(month, DynamicInput::Function { optimised_ast: OptimizedExpressionNode::BinaryOp { ref left, .. }, .. }
        if matches!(**left, OptimizedExpressionNode::CalendarAt { .. })), "{:?}", month);
}

/// A literal `if` condition keeps only the branch it takes, but the step-0
/// read list still holds the dropped branch's references.
#[test]
fn test_literal_if_keeps_taken_branch_and_all_reads() {
    let mut data_cache = cache_with_x(&[3.0]);
    let y = data_cache.get_or_add_new_series("data.y", true);
    let x = data_cache.get_existing_series_idx("data.x").unwrap();
    let input = DynamicInput::from_string("if(1 - 1, data.y, data.x)", &mut data_cache, true, None).unwrap();
    match input {
        DynamicInput::Function { optimised_ast: OptimizedExpressionNode::DataCacheReference { cache_index }, reads, .. } => {
            assert_eq!(cache_index, x);
            assert_eq!(&*reads, &[y, x]);
        }
        other => panic!("expected the else branch alone, got {:?}", other),
    }

    // Folded to a literal with nothing left to validate: a plain Constant.
    let input = DynamicInput::from_string("if(1, 5, sim.month)", &mut data_cache, true, None).unwrap();
    assert!(matches!(input, DynamicInput::Constant { value, .. } if value == 5.0), "{:?}", input);
}

/// A multi-node subtree of constants is computed once into an arena slot;
/// a lone constant read, and anything that reads the run, stays in the tree.
#[test]
fn test_run_constant_subtrees_are_hoisted() {
    let mut data_cache = cache_with_x(&[3.0]);
    data_cache.constants.set_value("const.a", 7.5);
    let input = DynamicInput::from_string("(const.a - 5.5)^2 + data.x * const.a", &mut data_cache, true, None).unwrap();
    match &input {
        DynamicInput::Function { optimised_ast: OptimizedExpressionNode::BinaryOp { left, right, .. }, .. } => {
            assert!(matches!(**left, OptimizedExpressionNode::Local { .. }), "{:?}", left);
            assert!(matches!(**right, OptimizedExpressionNode::BinaryOp { .. }), "{:?}", right);
        }
        other => panic!("expected a Function sum, got {:?}", other),
    }
    assert_eq!(input.get_value(&mut data_cache), (7.5f64 - 5.5).powf(2.0) + 3.0 * 7.5);

    // Re-initialising the cache discards the hoisted list with the arena
    // slots it points into.
    assert!(!data_cache.hoisted.entries.is_empty());
    let mut fresh = data_cache.clone();
    fresh.initialize(wrap_to_u64(1577836800));
    assert!(fresh.hoisted.entries.is_empty() && fresh.expr_state.f.is_empty());

    // Hoisting a plain function does not make it stateful.
    let whole = DynamicInput::from_string("const.a * 2 + const.a", &mut data_cache, true, None).unwrap();
    assert!(matches!(whole, DynamicInput::Function { optimised_ast: OptimizedExpressionNode::Local { .. }, .. }),
        "{:?}", whole);
}

/// Static properties are fixed for the run, so subtrees over them hoist too.
#[test]
fn test_static_property_subtree_is_hoisted() {
    let mut data_cache = cache_with_x(&[3.0]);
    data_cache.static_properties.set_value("node.c.area", 50.0);
    let input = DynamicInput::from_string("node.c.area * 0.5 + data.x", &mut data_cache, true, None).unwrap();
    assert!(matches!(&input, DynamicInput::Function { optimised_ast: OptimizedExpressionNode::BinaryOp { left, .. }, .. }
        if matches!(**left, OptimizedExpressionNode::Local { .. })), "{:?}", input);
    assert_eq!(input.get_value(&mut data_cache), 28.0);
}

/// `set_param` recomputes hoisted subtrees, so the new constant is seen
/// without a run.
#[test]
fn test_set_param_refreshes_hoisted_subtrees() {
    let mut data_cache = cache_with_x(&[3.0]);
    data_cache.constants.set_value("const.a", 3.0);
    let input = DynamicInput::from_string("(const.a - 1) * 2 + data.x", &mut data_cache, true, None).unwrap();
    assert!(!data_cache.hoisted.entries.is_empty());
    assert_eq!(input.get_value(&mut data_cache), 7.0);
    data_cache.set_param("const.a", 6.0).unwrap();
    assert_eq!(input.get_value(&mut data_cache), 13.0);
}

/// `set_param` recomputes only the hoisted subtrees that read the constant,
/// and leaves the cache current.
#[test]
fn test_set_param_refreshes_only_readers() {
    let mut data_cache = cache_with_x(&[3.0]);
    data_cache.constants.set_value("const.a", 1.0);
    data_cache.constants.set_value("const.b", 2.0);
    let with_a = DynamicInput::from_string("(const.a + 1) * 2 + data.x", &mut data_cache, true, None).unwrap();
    let _with_b = DynamicInput::from_string("(const.b + 1) * 2 + data.x", &mut data_cache, true, None).unwrap();
    // A sentinel in b's slot survives a's refresh only if b is not recomputed.
    let b_slot = data_cache.hoisted.entries[1].0;
    data_cache.expr_state.f[b_slot] = -99.0;
    data_cache.set_param("const.a", 4.0).unwrap();
    assert_eq!(data_cache.expr_state.f[b_slot], -99.0);
    assert!(data_cache.hoisted_is_current());
    assert_eq!(with_a.get_value(&mut data_cache), 13.0);
}

/// A direct write leaves hoisted values stale until the next refresh: a
/// set_param, a later lowering, or a run start. Debug builds refuse to
/// evaluate in between.
#[test]
fn test_direct_constant_write_marks_hoisted_stale() {
    let mut data_cache = cache_with_x(&[3.0]);
    data_cache.constants.set_value("const.a", 1.0);
    let first = DynamicInput::from_string("(const.a + 1) * 2 + data.x", &mut data_cache, true, None).unwrap();
    data_cache.constants.set_value("const.a", 5.0);
    assert!(!data_cache.hoisted_is_current());

    // Lowering another expression brings every hoisted value up to date.
    let _second = DynamicInput::from_string("const.a * 3 + data.x", &mut data_cache, true, None).unwrap();
    assert!(data_cache.hoisted_is_current());
    assert_eq!(first.get_value(&mut data_cache), 15.0);

    // A stale set_param refreshes everything, not only the constant's readers.
    data_cache.constants.set_value("const.a", 2.0);
    data_cache.set_param("const.b", 0.0).unwrap();
    assert!(data_cache.hoisted_is_current());
    assert_eq!(first.get_value(&mut data_cache), 9.0);
}

#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "hoisted expression values are stale")]
fn test_stale_hoisted_value_panics_in_debug() {
    let mut data_cache = cache_with_x(&[3.0]);
    data_cache.constants.set_value("const.a", 1.0);
    let input = DynamicInput::from_string("(const.a + 1) * 2 + data.x", &mut data_cache, true, None).unwrap();
    data_cache.constants.set_value("const.a", 5.0);
    input.get_value(&mut data_cache);
}

/// Unknown function names must be rejected at model load, not at runtime.
#[test]
fn test_unknown_function_errors_at_load() {
    let mut data_cache = cache_with_x(&[1.0]);
    let result = DynamicInput::from_string("foo(data.x)", &mut data_cache, true, None);
    let err = result.expect_err("unknown function should fail at load time");
    assert!(err.contains("foo"), "error should name the function: {}", err);
}

/// Wrong argument counts must be rejected at model load.
#[test]
fn test_wrong_arity_errors_at_load() {
    for bad in ["sqrt(data.x, 2)", "pow(data.x)", "if(data.x, 1)", "min(data.x)", "atan2(data.x)"] {
        let mut data_cache = cache_with_x(&[1.0]);
        let result = DynamicInput::from_string(bad, &mut data_cache, true, None);
        assert!(result.is_err(), "'{}' should fail at load time", bad);
    }
}

/// Lowered single- and two-argument built-ins produce the same values as before.
#[test]
fn test_lowered_builtin_values() {
    assert_eq!(eval_x("sqrt(data.x)", 9.0), 3.0);
    assert_eq!(eval_x("abs(data.x)", -4.5), 4.5);
    assert_eq!(eval_x("pow(data.x, 2)", 5.0), 25.0);
    assert_eq!(eval_x("floor(data.x)", 2.9), 2.0);
    assert!((eval_x("atan2(data.x, 1)", 1.0) - std::f64::consts::FRAC_PI_4).abs() < 1e-12);
}

/// Variadic min/max/sum/mean fold correctly (including with >2 args).
#[test]
fn test_fold_builtin_values() {
    assert_eq!(eval_x("min(data.x, 3, 7)", 5.0), 3.0);
    assert_eq!(eval_x("max(data.x, 3, 7)", 5.0), 7.0);
    assert_eq!(eval_x("min(data.x, 2)", 5.0), 2.0);
    assert_eq!(eval_x("max(data.x, 2)", 5.0), 5.0);
    assert_eq!(eval_x("max(2, data.x)", 1.0), 2.0);
    assert_eq!(eval_x("sum(data.x, 1, 2)", 5.0), 8.0);
    assert_eq!(eval_x("mean(data.x, 3)", 5.0), 4.0);
    // NaN handling matches f64::min/max (the non-NaN operand wins), as before.
    assert_eq!(eval_x("min(data.x, 2)", f64::NAN), 2.0);
    assert_eq!(eval_x("max(2, data.x)", f64::NAN), 2.0);
    assert_eq!(eval_x("min(data.x, 3, 7)", f64::NAN), 3.0);
}

/// The two-argument forms give the same bits as the two-argument Fold they
/// replace (built here by hand), signed zeros and NaN included, on every
/// target CI runs.
#[test]
fn test_two_argument_min_max_clamp_match_fold() {
    let fold = |op, args| OptimizedExpressionNode::Fold { op, args };
    let values = [0.0, -0.0, f64::NAN, 1.0, -1.0];
    // NaN has no literal; 0/0 lowers to it.
    let text = |v: f64| if v.is_nan() { "0/0".to_string() } else { format!("{:?}", v) };
    for x in values {
        let mut data_cache = cache_with_x(&[x]);
        let x_idx = data_cache.get_existing_series_idx("data.x").unwrap();
        let x_ref = || OptimizedExpressionNode::DataCacheReference { cache_index: x_idx };
        // The literal's bits as the expression produces them (0/0's NaN sign).
        let mut scratch = cache_with_x(&[0.0]);
        let mut lit = |v: f64| OptimizedExpressionNode::Constant {
            value: DynamicInput::from_string(&text(v), &mut scratch, true, None).unwrap().get_value(&mut scratch),
        };
        for k in values {
            let k_text = text(k);
            let mut cases = vec![];
            for (name, op) in [("min", FoldOp::Min), ("max", FoldOp::Max)] {
                cases.push((format!("{}(data.x, {})", name, k_text), fold(op, vec![x_ref(), lit(k)])));
                cases.push((format!("{}({}, data.x)", name, k_text), fold(op, vec![lit(k), x_ref()])));
            }
            for (lo, hi) in [(k, 1.0), (-1.0, k)] {
                let old = fold(FoldOp::Min, vec![fold(FoldOp::Max, vec![x_ref(), lit(lo)]), lit(hi)]);
                cases.push((format!("clamp(data.x, {}, {})", text(lo), text(hi)), old));
            }
            for (expr, old) in cases {
                let new = DynamicInput::from_string(&expr, &mut data_cache, true, None).unwrap();
                assert_eq!(new.get_value(&mut data_cache).to_bits(), old.evaluate(&data_cache).to_bits(),
                    "{} at x = {:?}", expr, x);
            }
        }
    }
}

/// Two-argument min/max and clamp lower to plain two-argument calls, not a Fold.
#[test]
fn test_two_argument_min_max_clamp_lower_without_fold() {
    for expr in ["min(data.x, 2)", "max(data.x, 2)", "clamp(data.x, 0, 10)"] {
        let mut data_cache = cache_with_x(&[1.0]);
        let input = DynamicInput::from_string(expr, &mut data_cache, true, None).unwrap();
        match input {
            DynamicInput::Function { optimised_ast: OptimizedExpressionNode::Func2 { a, .. }, .. } => {
                // clamp's inner max must not be a Fold either.
                assert!(!matches!(*a, OptimizedExpressionNode::Fold { .. }), "'{}' kept a Fold", expr);
            }
            other => panic!("'{}' should lower to Func2, got {:?}", expr, other),
        }
    }
}

/// if() short-circuits: only the taken branch is evaluated. Division by zero in
/// the untaken branch is irrelevant either way (IEEE semantics), but the values
/// must match the old both-branches-evaluated behaviour exactly.
#[test]
fn test_if_values_and_truthiness() {
    assert_eq!(eval_x("if(data.x > 3, 10, 20)", 5.0), 10.0);
    assert_eq!(eval_x("if(data.x > 3, 10, 20)", 1.0), 20.0);
    // NaN condition is truthy (NaN != 0.0), matching the pre-lowering builtin.
    assert_eq!(eval_x("if(data.x, 1, 2)", f64::NAN), 1.0);
    // Zero condition is false.
    assert_eq!(eval_x("if(data.x, 1, 2)", 0.0), 2.0);
}

/// && and || short-circuit without changing their numeric results.
#[test]
fn test_and_or_values() {
    assert_eq!(eval_x("data.x > 3 && data.x < 10", 5.0), 1.0);
    assert_eq!(eval_x("data.x > 3 && data.x < 10", 2.0), 0.0);
    assert_eq!(eval_x("data.x > 99 || data.x > 3", 5.0), 1.0);
    assert_eq!(eval_x("data.x > 99 || data.x > 6", 5.0), 0.0);
    // NaN operands are truthy, matching the non-short-circuit forms.
    assert_eq!(eval_x("data.x && 1", f64::NAN), 1.0);
    assert_eq!(eval_x("data.x || 0", f64::NAN), 1.0);
}

/// clamp(x, lo, hi) constrains x to [lo, hi]. Constant-only expressions fold to
/// DynamicInput::Constant via the generic evaluator, so assert the folded value.
#[test]
fn test_clamp_constant_folding() {
    let mut data_cache = DataCache::new();
    for (expr, expected) in [
        ("clamp(5, 0, 10)", 5.0),
        ("clamp(-1, 0, 10)", 0.0),
        ("clamp(11, 0, 10)", 10.0),
    ] {
        let input = DynamicInput::from_string(expr, &mut data_cache, true, None)
            .unwrap_or_else(|e| panic!("'{}' failed to parse: {}", expr, e));
        match input {
            DynamicInput::Constant { value, .. } => {
                assert_eq!(value, expected, "'{}' folded to wrong value", expr);
            }
            _ => panic!("'{}' should fold to a Constant", expr),
        }
    }
}

/// clamp with a data reference argument evaluates correctly through the lowered
/// (min(max(x, lo), hi)) path.
#[test]
fn test_clamp_data_reference() {
    assert_eq!(eval_x("clamp(data.x, 0, 10)", 5.0), 5.0);
    assert_eq!(eval_x("clamp(data.x, 0, 10)", -3.0), 0.0);
    assert_eq!(eval_x("clamp(data.x, 0, 10)", 42.0), 10.0);
}

/// clamp requires exactly three arguments; wrong arity is rejected at model load.
#[test]
fn test_clamp_wrong_arity_errors_at_load() {
    for bad in ["clamp(data.x, 0)", "clamp(data.x, 0, 10, 20)"] {
        let mut data_cache = cache_with_x(&[1.0]);
        let result = DynamicInput::from_string(bad, &mut data_cache, true, None);
        assert!(result.is_err(), "'{}' should fail at load time", bad);
    }
}

/// A NaN input is suppressed, not propagated: f64::max/min drop NaN (the non-NaN
/// operand wins), so clamp(NaN, lo, hi) yields lo. Deliberate: clamp is defined
/// as min(max(x, lo), hi), so it behaves exactly as that composition of the
/// min/max builtins does (see test_fold_builtin_values). sqrt(-1) produces the NaN.
#[test]
fn test_clamp_nan_input_suppressed() {
    // clamp(NaN, 0, 10) = NaN.max(0).min(10) = 0.
    assert_eq!(eval_x("clamp(sqrt(data.x), 0, 10)", -1.0), 0.0);
}

/// Documented composition behaviour: with lo > hi, the outer min wins, so the
/// result is hi.
#[test]
fn test_clamp_lo_greater_than_hi_yields_hi() {
    assert_eq!(eval_x("clamp(data.x, 10, 0)", 5.0), 0.0);
}

// ============ infill(x, value) ============

/// infill(x, value) substitutes `value` for a missing value (NaN) and passes
/// everything else through unchanged. Note it SUBSTITUTES rather than
/// excludes - see the moving_mean case below, which is why the name says
/// "infill" and not "skip".
#[test]
fn test_infill_substitutes_for_nan_and_passes_through_otherwise() {
    assert_eq!(eval_x("infill(data.x, 0)", f64::NAN), 0.0);
    assert_eq!(eval_x("infill(data.x, 0)", 5.0), 5.0);
    assert_eq!(eval_x("infill(data.x, 0)", -3.5), -3.5);
    assert_eq!(eval_x("infill(data.x, 0)", 0.0), 0.0);
    // The fill value is the modeller's, not a hardcoded zero.
    assert_eq!(eval_x("infill(data.x, -1)", f64::NAN), -1.0);
    assert_eq!(eval_x("infill(data.x, 42.5)", f64::NAN), 42.5);
    assert_eq!(eval_x("infill(data.x, 42.5)", 7.0), 7.0);
}

/// The infilled element is still an element, and the name has to carry that:
/// over [10, NaN, 20, 30] the mean of the non-missing values is 20, but
/// infilling 0 gives 15, because the 0 is one of the four values averaged.
/// Any name promising to *skip* the gap would make that a trap; `infill`
/// names the substitution honestly (ADR-0006 §1.1).
#[test]
fn test_infill_is_substitution_not_exclusion() {
    let values = [10.0, f64::NAN, 20.0, 30.0];
    let mut data_cache = cache_with_x(&values);
    let input = crate::model_inputs::DynamicInput::from_string(
        "moving_mean(infill(data.x, 0), 4, 0)", &mut data_cache, true, None).unwrap();
    let mut last = 0.0;
    for step in 0..values.len() {
        data_cache.set_current_step(step);
        last = input.get_value(&mut data_cache);
    }
    assert_eq!(last, 15.0,
        "infill substitutes into the window; it does not remove the element");
}

/// infill requires exactly two arguments; wrong arity is rejected at load.
#[test]
fn test_infill_wrong_arity_errors_at_load() {
    for bad in ["infill()", "infill(data.x)", "infill(data.x, 0, 1)"] {
        let mut data_cache = cache_with_x(&[1.0]);
        assert!(crate::model_inputs::DynamicInput::from_string(bad, &mut data_cache, true, None).is_err(),
            "'{}' should be rejected at load", bad);
    }
}

/// The composition the annual/monthly/daily families need: min/max already
/// suppress NaN, sum would poison on it, so infill(x, 0) lets one NaN-gated
/// signal feed both without writing two different gates.
#[test]
fn test_infill_composes_with_year_sum_matching_year_max_gating() {
    let n_days = 800;
    let values: Vec<f64> = (0..n_days)
        .map(|i| if i % 3 == 0 { (i % 7) as f64 } else { f64::NAN })
        .collect();
    let mut data_cache = cache_with_x(&values);
    let sum = crate::model_inputs::DynamicInput::from_string(
        "moving_sum_years(infill(data.x, 0), 2, 1)", &mut data_cache, true, None).unwrap();
    let max = crate::model_inputs::DynamicInput::from_string(
        "moving_max_years(data.x, 2, 1)", &mut data_cache, true, None).unwrap();
    for k in 0..n_days {
        data_cache.set_current_step(k);
        let s = sum.get_value(&mut data_cache);
        let m = max.get_value(&mut data_cache);
        assert!(s.is_finite(), "moving_sum_years(infill(...)) went NaN at step {}", k);
        assert!(m.is_finite() || k == 0, "moving_max_years went NaN at step {}", k);
    }
}

/// A literal NaN expression infills too, not just a NaN-valued series.
#[test]
fn test_infill_on_literal_nan_expression() {
    assert_eq!(eval_x("infill(0.0 / 0.0, 0)", 1.0), 0.0);
    assert_eq!(eval_x("infill(0.0 / 0.0, 9)", 1.0), 9.0);
}
