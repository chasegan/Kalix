//! `f64::parse` reads `nan`, `inf` and `infinity` in any case. A model file takes
//! finite numbers only, so each of these is refused wherever the reader takes a plain number.

use crate::io::ini_model_io::IniModelIO;
use crate::misc::misc_functions::parse_finite_f64;

const NON_FINITE: [&str; 6] = ["nan", "NaN", "inf", "-inf", "Infinity", "-INFINITY"];

fn storage_model(initial_volume: &str, area: &str, loc: &str) -> String {
    format!(
        "[kalix]\nstart = 2000-01-01\nend = 2000-01-03\n\n\
         [node.s]\ntype = storage\nloc = {loc}\ninitial_volume = {initial_volume}\n\
         dimensions = 0, 0, 0, 0,\n    10, 1000, {area}, 50\n\n\
         [const]\nconst.k = 2\n")
}

#[test]
fn test_parse_finite_f64() {
    assert_eq!(parse_finite_f64(" 2.5 "), Ok(2.5));
    assert_eq!(parse_finite_f64("-0"), Ok(0.0));
    for s in NON_FINITE {
        assert!(parse_finite_f64(s).unwrap_err().contains("not a finite number"), "{s}");
    }
    assert!(parse_finite_f64("abc").unwrap_err().contains("not a number"));
}

#[test]
fn test_finite_model_loads() {
    IniModelIO::read_model_string(&storage_model("5", "100", "0, 0")).expect("finite model loads");
}

#[test]
fn test_non_finite_node_property_is_refused() {
    for s in NON_FINITE {
        let err = IniModelIO::read_model_string(&storage_model(s, "100", "0, 0")).err()
            .unwrap_or_else(|| panic!("initial_volume = {s} should be refused"));
        assert!(err.to_string().contains("initial_volume"), "{s}: {err}");
    }
}

#[test]
fn test_non_finite_node_table_cell_is_refused() {
    for s in NON_FINITE {
        let err = load_error(&storage_model("5", s, "0, 0"), &format!("dimensions cell {s}"));
        assert!(err.contains(&format!("Could not read '{s}' (cell 7) as a finite number")), "{s}: {err}");
    }
}

#[test]
fn test_non_finite_loc_is_refused() {
    for s in NON_FINITE {
        let err = load_error(&storage_model("5", "100", &format!("0, {s}")), &format!("loc = 0, {s}"));
        assert!(err.contains(&format!("Error on line 7: Error parsing node location: '{s}' is not a finite number (value 2 of '0, {s}')")), "{s}: {err}");
    }
}

#[test]
fn test_mistyped_loc_names_the_value() {
    let err = load_error(&storage_model("5", "100", "0,  x "), "loc = 0, x");
    assert!(err.contains("Error on line 7: Error parsing node location: 'x' is not a number (value 2 of '0,  x')"), "{err}");
}

#[test]
fn test_non_finite_constant_is_refused() {
    for s in NON_FINITE {
        let ini = storage_model("5", "100", "0, 0").replace("const.k = 2", &format!("const.k = {s}"));
        let err = load_error(&ini, &format!("const.k = {s}"));
        assert!(err.contains("Error on line 13: Value for constant") && err.contains("must be a number"), "{s}: {err}");
    }
}

#[test]
fn test_non_finite_lookup_table_cell_is_refused() {
    for s in NON_FINITE {
        let ini = format!("{}\n[table.t]\nvalues = 0, 0, 1, {s}\n", storage_model("5", "100", "0, 0"));
        let err = load_error(&ini, &format!("[table.t] cell {s}"));
        assert!(err.contains(&format!("Table 'table.t': could not parse '{s}' as a finite number")), "{s}: {err}");
    }
}

#[test]
fn test_non_finite_crop_kcb_is_refused_as_a_number() {
    for s in NON_FINITE {
        let err = load_error(&format!("[kalix]\n\n[crop.wheat]\nkcb = {s}\n"), &format!("kcb = {s}"));
        assert!(err.contains(&format!("kcb for crop 'wheat' must be a finite number, got '{s}'")), "{s}: {err}");
    }
}

/// The error from loading `ini`, which must be refused; `what` names the bad value.
fn load_error(ini: &str, what: &str) -> String {
    IniModelIO::read_model_string(ini).err()
        .unwrap_or_else(|| panic!("{what} should be refused")).to_string()
}
