
/// Format an f64 value intelligently based on its magnitude
///
/// This function provides a compact, human-readable string representation of any f64 value
/// that is guaranteed to be parsable and non-empty.
///
/// # Formatting rules:
/// - Very small values (< 1e-4) use scientific notation
/// - Very large values (>= 1e6) use scientific notation
/// - Values between 0.0001 and 999999 use normal notation
/// - Trailing zeros after decimal point are removed
/// - Maximum of 10 significant figures for precision
///
/// # Examples:
/// - 0.5 → "0.5"
/// - 0.3333333 → "0.3333333"
/// - 0.00001 → "1e-5"
/// - 1000000 → "1e+6"
/// - 1.0 → "1"
/// - 0.0 → "0"
pub fn format_f64(value: f64) -> String {
    let abs_value = value.abs();

    // Choose format based on magnitude
    let formatted = if abs_value == 0.0 {
        "0".to_string()
    } else if abs_value < 1e-4 || abs_value >= 1e6 {
        // Use scientific notation
        // For very large numbers, use more precision to avoid rounding
        let precision = if abs_value >= 1e10 { 13 } else { 10 };
        let s = format!("{:.prec$e}", value, prec = precision);
        // Remove trailing zeros from the mantissa only (not the exponent)
        if let Some(e_pos) = s.find('e') {
            let (mantissa, exponent_part) = s.split_at(e_pos);
            let cleaned_mantissa = mantissa.trim_end_matches('0').trim_end_matches('.');

            // Parse the exponent (skip the 'e')
            let exp_str = &exponent_part[1..];
            if let Ok(exp_num) = exp_str.parse::<i32>() {
                // Format with explicit sign
                if exp_num >= 0 {
                    format!("{}e+{}", cleaned_mantissa, exp_num)
                } else {
                    format!("{}e{}", cleaned_mantissa, exp_num)
                }
            } else {
                // Fallback - shouldn't happen with valid scientific notation
                format!("{}{}", cleaned_mantissa, exponent_part)
            }
        } else {
            s
        }
    } else if abs_value >= 1.0 {
        // For values >= 1, use up to 10 significant figures
        let s = format!("{:.10}", value);
        // If it has a decimal point, remove trailing zeros
        if s.contains('.') {
            s.trim_end_matches('0').trim_end_matches('.').to_string()
        } else {
            s
        }
    } else {
        // For values between 0.0001 and 1, show up to 10 decimal places
        let s = format!("{:.10}", value);
        // Remove trailing zeros
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    };

    formatted
}

/// Format an f64 so that it reads back as the same f64.
///
/// The notation follows [`format_f64`]: scientific below 1e-4 and from 1e6
/// up, plain otherwise. The digits do not. `format_f64` rounds to about ten
/// figures, which suits a number a modeller wrote. This keeps every digit
/// the value needs, which suits a number an optimiser arrived at.
///
/// # Examples:
/// - 0.5 → "0.5"
/// - 0.37787955710074755 → "0.37787955710074755"
/// - 0.00001 → "1e-5"
/// - 1000000 → "1e+6"
/// - 1.0 → "1"
pub fn format_f64_exact(value: f64) -> String {
    let abs_value = value.abs();
    if !value.is_finite() || abs_value == 0.0 {
        return if value.is_finite() { "0".to_string() } else { value.to_string() };
    }
    if abs_value < 1e-4 || abs_value >= 1e6 {
        // `{:e}` writes the shortest mantissa that reads back exactly, and
        // an exponent with no sign when it is positive.
        let s = format!("{:e}", value);
        return match s.split_once('e') {
            Some((mantissa, exponent)) if !exponent.starts_with('-') => format!("{}e+{}", mantissa, exponent),
            _ => s,
        };
    }
    // The shortest digits that read back exactly.
    value.to_string()
}

pub fn make_result_name(node_name: &str, parameter: &str) -> String {
    format!("node.{node_name}.{parameter}")
}

pub fn split_interleaved(interleaved: &[f64]) -> (Vec<f64>, Vec<f64>) {
    let x_values: Vec<f64> = interleaved.iter().step_by(2).copied().collect();
    let y_values: Vec<f64> = interleaved.iter().skip(1).step_by(2).copied().collect();
    (x_values, y_values)
}


/// Read a boolean as Kalix writes it in a model file: `true` or `false`, in any case,
/// with surrounding whitespace ignored. The one definition every boolean property uses.
pub fn true_or_false(s: &str) -> Result<bool, String> {
    let temp = s.trim().to_lowercase();
    if temp == "true" {
        Ok(true)
    } else if temp == "false" {
        Ok(false)
    } else {
        Err(format!("Expected 'true' or 'false': {}", s))
    }
}


/// The rule for BARE definition names — [fn] function names and parameters,
/// [var.*] block and key names, crops, account groups and accounts, RAS
/// names: an ASCII letter first, then letters, digits and underscores, in
/// either case (ADR-0006 §2.6; ADR-0031 §1). No dots (dots are
/// namespace separators), no leading digit or underscore (parameters appear
/// bare in expressions). Names differing only in case are the same name.
///
/// Contrast [`is_valid_variable_name`], which is the rule for dotted data
/// paths and permits '.' separators.
pub fn is_valid_bare_name(s: &str) -> bool {
    let mut bytes = s.bytes();
    match bytes.next() {
        Some(b) if b.is_ascii_alphabetic() => {}
        _ => return false,
    }
    bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
}


/// The rule for node names and for each segment of an `[outputs]` entry: ASCII
/// letters (either case), digits and underscores, non-empty. Weaker than
/// [`is_valid_bare_name`] on purpose (ADR-0006 amendment 2026-10-29): node IDs
/// from converted models often start with a digit, and matching is
/// case-insensitive. Expressions can reach every such name; the tokenizer also
/// accepts non-ASCII letters, which are deliberately not allowed here.
pub fn is_valid_name_segment(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}


/// The rule for dotted definition names (constants, tables): as
/// [`is_valid_bare_name`], with '.' separators allowed but not last.
pub fn is_valid_variable_name(s: &str) -> bool {
    // First char must be a letter
    if !s.bytes().next().is_some_and(|b| b.is_ascii_alphabetic()) { return false; }
    for b in s.bytes() {
        // All chars must be letters, digits, '_' or '.'
        if !(b.is_ascii_alphanumeric() || b == b'_' || b == b'.') {
            return false;
        }
    }
    // Last element cannot be a '.'
    if s.bytes().last() == Some(b'.') { return false; }
    // Looks okay
    true
}


/// Sanitize a name for use in data references within function expressions.
///
/// Converts the input to lowercase and replaces any character that is not
/// a-z, 0-9, or underscore with an underscore.
pub fn sanitize_name(name: &str) -> String {
    name.to_lowercase()
        .chars()
        .map(|ch| {
            if ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_' {
                ch
            } else {
                '_'
            }
        })
        .collect()
}


/// Splits a comma-separated value into trimmed parts. One trailing comma is
/// allowed, as Kalix writes one; an empty part anywhere else is an error, so
/// nothing in the value is silently dropped. An empty value gives no parts.
pub fn split_list(s: &str) -> Result<Vec<&str>, String> {
    let t = s.trim_end();
    if t.trim().is_empty() {
        return Ok(Vec::new());
    }
    let t = t.strip_suffix(',').unwrap_or(t);
    if t.trim().is_empty() {
        return Err(format!("Empty item 1 in '{}' (only one trailing comma is allowed)", s.trim()));
    }
    let parts: Vec<&str> = t.split(',').map(str::trim).collect();
    if let Some(i) = parts.iter().position(|p| p.is_empty()) {
        return Err(format!("Empty item {} in '{}' (only one trailing comma is allowed)", i + 1, s.trim()));
    }
    Ok(parts)
}

/// A whole number written plainly: digits only, no sign and no leading zero.
pub fn parse_plain_index(s: &str) -> Option<usize> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) || (s.len() > 1 && s.starts_with('0')) {
        return None;
    }
    s.parse().ok()
}

/// Parses `true` or `false` (in any case), optionally followed by a reset
/// month: `true`, `false` or `true, 7`. A month after `false` would do
/// nothing, so it is refused.
pub fn parse_csv_to_bool_option_u8(input: &str) -> Result<(bool, Option<u8>), String> {
    let parts = split_list(input)?;
    let (first, month) = match parts.as_slice() {
        [first] => (*first, None),
        [first, month] => (*first, Some(*month)),
        [] => return Err("Input string is empty".to_string()),
        _ => return Err(format!("Expected true or false and at most a month, got '{}'", input.trim())),
    };
    let bool_val = true_or_false(first)
        .map_err(|_| format!("Failed to parse '{}' as bool", first))?;
    let u8_val = match month {
        Some(_) if !bool_val => return Err(format!("A reset month needs true, got '{}'", input.trim())),
        Some(m) => Some(m.parse::<u8>().map_err(|_| format!("Failed to parse '{}' as u8", m))?),
        None => None,
    };
    Ok((bool_val, u8_val))
}


/// Helper for checking property values
pub fn require_non_empty<'a>(value: &'a str, name: &str, line_number: usize) -> Result<&'a str, String> {
    if value.is_empty() {
        Err(format!("Error on line {}: Missing value for {}", line_number, name))
    } else {
        Ok(value)
    }
}


/// Set a property in an INI document only if the value is not empty
pub fn set_property_if_not_empty(ini_doc: &mut crate::io::custom_ini_parser::IniDocument,
                                   section: &str,
                                   property: &str,
                                   value: &str) {
    if !value.is_empty() {
        ini_doc.set_property(section, property, value);
    }
}


/// Set a property unless its value equals `default`. Keeps default-valued
/// optional numerics (e.g. `initial_volume = 0`) out of a canonical render.
/// An explicit default in the source is still preserved on save: the
/// formatting-preserving merge keeps unchanged sections verbatim, so this only
/// suppresses the default in sections that are re-rendered (changed or new).
pub fn set_property_unless_default(ini_doc: &mut crate::io::custom_ini_parser::IniDocument,
                                   section: &str,
                                   property: &str,
                                   value: &str,
                                   default: &str) {
    if value != default {
        ini_doc.set_property(section, property, value);
    }
}


/// Format a vector of f64 values as a multi-line table for INI files
///
/// # Arguments
///
/// * `values` - The vector of values to format
/// * `n_cols` - Number of columns per line
/// * `n_spaces` - Number of spaces to indent continuation lines
///
/// # Returns
///
/// A formatted string with values separated by ", " and wrapped to n_cols per line.
/// Each value is followed by ", " including the last value.
///
/// # Example
///
/// ```
/// use kalix::misc::misc_functions::format_vec_as_multiline_table;
///
/// let values = vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
/// let result = format_vec_as_multiline_table(&values, 3, 9);
/// assert_eq!(result, "1, 2, 3, \n         4, 5, 6, ");
/// ```
pub fn format_vec_as_multiline_table(values: &[f64], n_cols: usize, n_spaces: usize) -> String {
    if values.is_empty() {
        return String::new();
    }

    let mut result = String::new();
    let indent = " ".repeat(n_spaces);

    for (i, value) in values.iter().enumerate() {
        // Add indentation for continuation lines (not the first line)
        if i > 0 && i % n_cols == 0 {
            result.push('\n');
            result.push_str(&indent);
        }

        // Add the value with comma and space
        result.push_str(&value.to_string());
        result.push_str(", ");
    }

    result
}

#[cfg(test)]
mod list_tests {
    use super::*;

    #[test]
    fn split_list_allows_one_trailing_comma_only() {
        assert_eq!(split_list(" 1, 2 ,3, ").unwrap(), vec!["1", "2", "3"]);
        assert_eq!(split_list("  ").unwrap(), Vec::<&str>::new());
        assert!(split_list("1, 2,,").is_err());
        assert!(split_list("1,,2").is_err());
        // A lone comma is one empty part, not an empty list
        assert!(split_list(",").is_err());
        assert!(split_list(" , ").is_err());
    }

    #[test]
    fn plain_index_has_no_sign_or_leading_zero() {
        assert_eq!(parse_plain_index("12"), Some(12));
        for bad in ["", "01", "+1", "1.0", "-1"] {
            assert_eq!(parse_plain_index(bad), None, "{bad}");
        }
    }
}
