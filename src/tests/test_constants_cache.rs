use crate::data_management::constants_cache::ConstantsCache;
use crate::misc::misc_functions::is_valid_variable_name;
/*
Test basic functionality: add constants, set values, and retrieve them.
 */
#[test]
// The constants here stand in for whatever a modeller would type; 3.14159 is a
// number the cache round-trips, not an approximation of PI that wants tightening.
#[allow(clippy::approx_constant)]
fn test_constants_cache_basic_operations() {
    println!("========== STARTING TEST ==========");
    let mut cache = ConstantsCache::new();

    // Add a constant and set its value
    let idx1 = cache.set_value("const.gravity", 9.81);
    println!("Added 'const.gravity' at idx: {}", idx1);

    // Add another constant
    let idx2 = cache.set_value("const.pi", 3.14159);
    println!("Added 'const.pi' at idx: {}", idx2);

    // Retrieve the values
    assert_eq!(cache.get_value(idx1), 9.81);
    assert_eq!(cache.get_value(idx2), 3.14159);
    assert_eq!(cache.len(), 2);

    println!("All values retrieved correctly!");
}


/*
Test that add_if_needed_and_get_idx returns the same idx for duplicate names,
and that setting a value updates the existing entry.
 */
#[test]
fn test_constants_cache_duplicate_names() {
    let mut cache = ConstantsCache::new();

    // Add a constant without assigning a value
    let idx1 = cache.add_if_needed_and_get_idx("const.temperature");
    println!("First add of 'const.temperature' at idx: {}", idx1);

    // Try to add the same constant again - should return same idx
    let idx2 = cache.add_if_needed_and_get_idx("const.temperature");
    println!("Second add of 'const.temperature' at idx: {}", idx2);
    assert_eq!(idx1, idx2);

    // Now set the value
    let idx3 = cache.set_value("const.temperature", 25.0);
    assert_eq!(idx3, idx1);
    assert_eq!(cache.get_value(idx3), 25.0);

    // Update the value
    cache.set_value("const.temperature", 30.0);
    assert_eq!(cache.get_value(idx1), 30.0);

    // Should still only have 1 constant
    assert_eq!(cache.len(), 1);
}


/*
Test that assert_all_constants_have_assigned_values correctly identifies
unassigned constants and returns an error.
 */
#[test]
fn test_constants_cache_assert_all_assigned() {
    let mut cache = ConstantsCache::new();

    // Add a constant with a value
    cache.set_value("const.assigned_constant", 42.0);

    // Add a constant without assigning a value
    cache.add_if_needed_and_get_idx("const.unassigned_constant");

    // Should fail because one constant is unassigned
    let result = cache.assert_all_constants_have_assigned_values();
    println!("Assertion result: {:?}", result);
    assert!(result.is_err());
    assert!(result.unwrap_err().contains("const.unassigned_constant"));

    // Now assign the missing constant
    cache.set_value("const.unassigned_constant", 100.0);

    // Should succeed now
    let result = cache.assert_all_constants_have_assigned_values();
    assert!(result.is_ok());
    println!("All constants have assigned values!");
}



/*
Test that names are case-insensitive at every entry point: registering,
looking up, or setting a value under any casing all resolve to the same
entry, and the name stored internally is always lowercase.
 */
#[test]
fn test_constants_cache_case_insensitive() {
    let mut cache = ConstantsCache::new();

    // Register under one casing, look up under others - same idx every time.
    let idx1 = cache.add_if_needed_and_get_idx("const.Gravity");
    assert_eq!(cache.add_if_needed_and_get_idx("const.gravity"), idx1);
    assert_eq!(cache.add_if_needed_and_get_idx("CONST.GRAVITY"), idx1);
    assert_eq!(cache.get_idx("const.GrAvItY"), Some(idx1));
    assert_eq!(cache.len(), 1);

    // set_value under a different casing updates the existing entry rather
    // than creating a second one.
    let idx2 = cache.set_value("CONST.gravity", 9.81);
    assert_eq!(idx2, idx1);
    assert_eq!(cache.len(), 1);
    assert_eq!(cache.get_value(idx1), 9.81);

    // get_value_by_name resolves regardless of casing.
    assert_eq!(cache.get_value_by_name("const.gravity").unwrap(), 9.81);
    assert_eq!(cache.get_value_by_name("Const.Gravity").unwrap(), 9.81);
    assert_eq!(cache.get_value_by_name("CONST.GRAVITY").unwrap(), 9.81);

    // The stored name itself is normalized to lowercase regardless of how it
    // was first registered.
    assert_eq!(cache.list_names(), vec!["const.gravity".to_string()]);
}

#[test]
fn test_variable_name_checker() {
    assert!(is_valid_variable_name("const.temperature"));
    assert!(is_valid_variable_name("const.unassigned_temperature"));
    assert!(is_valid_variable_name("const.big_dam.volume"));
    assert!(is_valid_variable_name("node.big_dam.ds_1"));
    assert!(is_valid_variable_name("c.Temperature")); // either case (ADR-0031 §1)
    assert!(!is_valid_variable_name("123_abc")); //starts with digit
    assert!(!is_valid_variable_name("abc+def")); //contains +
    assert!(!is_valid_variable_name("abc(d)ef")); //contains brackets
    assert!(!is_valid_variable_name("abc.def.")); //ends with a .
}

#[test]
fn test_name_value_pairs_leave_out_unassigned_constants() {
    let mut cache = ConstantsCache::new();
    cache.set_value("const.a", 1.5);
    cache.add_if_needed_and_get_idx("const.referenced_only");
    assert_eq!(cache.get_name_value_pairs(), vec![("const.a".to_string(), 1.5)]);
}

#[test]
fn test_unknown_constant_error_suggests_the_bare_key() {
    let mut cache = ConstantsCache::new();
    cache.add_if_needed_and_get_idx("const.k");
    assert_eq!(cache.assert_all_constants_have_assigned_values(),
               Err("Unknown constant 'const.k'. Declare it in [const] as 'k = <number>'.".to_string()));
}
