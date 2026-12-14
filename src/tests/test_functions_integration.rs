use std::collections::HashMap;
use crate::functions::{evaluate_expression, parse_function, parse_program};

#[test]
fn test_basic_arithmetic() {
    let vars = HashMap::new();
    
    assert_eq!(evaluate_expression("2 + 3", &vars).unwrap(), 5.0);
    assert_eq!(evaluate_expression("10 - 4", &vars).unwrap(), 6.0);
    assert_eq!(evaluate_expression("3 * 7", &vars).unwrap(), 21.0);
    assert_eq!(evaluate_expression("15 / 3", &vars).unwrap(), 5.0);
    assert_eq!(evaluate_expression("2 ^ 3", &vars).unwrap(), 8.0);
}

#[test]
fn test_operator_precedence() {
    let vars = HashMap::new();
    
    // Multiplication before addition
    assert_eq!(evaluate_expression("2 + 3 * 4", &vars).unwrap(), 14.0);
    
    // Power before multiplication
    assert_eq!(evaluate_expression("2 * 3 ^ 2", &vars).unwrap(), 18.0);
    
    // Parentheses override precedence
    assert_eq!(evaluate_expression("(2 + 3) * 4", &vars).unwrap(), 20.0);
}

#[test]
fn test_variables() {
    let mut vars = HashMap::new();
    vars.insert("x".to_string(), 5.0);
    vars.insert("y".to_string(), 3.0);
    
    assert_eq!(evaluate_expression("x + y", &vars).unwrap(), 8.0);
    assert_eq!(evaluate_expression("x * y", &vars).unwrap(), 15.0);
    assert_eq!(evaluate_expression("x ^ y", &vars).unwrap(), 125.0);
}

#[test]
fn test_mathematical_functions() {
    let vars = HashMap::new();
    
    assert_eq!(evaluate_expression("abs(-5)", &vars).unwrap(), 5.0);
    assert_eq!(evaluate_expression("sqrt(16)", &vars).unwrap(), 4.0);
    assert_eq!(evaluate_expression("min(3, 7, 2)", &vars).unwrap(), 2.0);
    assert_eq!(evaluate_expression("max(3, 7, 2)", &vars).unwrap(), 7.0);
    assert_eq!(evaluate_expression("if(1, 100, 200)", &vars).unwrap(), 100.0);
    assert_eq!(evaluate_expression("if(0, 100, 200)", &vars).unwrap(), 200.0);
}

#[test]
fn test_comparison_operators() {
    let vars = HashMap::new();
    
    assert_eq!(evaluate_expression("5 > 3", &vars).unwrap(), 1.0);
    assert_eq!(evaluate_expression("3 > 5", &vars).unwrap(), 0.0);
    assert_eq!(evaluate_expression("5 == 5", &vars).unwrap(), 1.0);
    assert_eq!(evaluate_expression("5 != 3", &vars).unwrap(), 1.0);
}

#[test]
fn test_logical_operators() {
    let vars = HashMap::new();
    
    assert_eq!(evaluate_expression("1 && 1", &vars).unwrap(), 1.0);
    assert_eq!(evaluate_expression("1 && 0", &vars).unwrap(), 0.0);
    assert_eq!(evaluate_expression("1 || 0", &vars).unwrap(), 1.0);
    assert_eq!(evaluate_expression("!0", &vars).unwrap(), 1.0);
    assert_eq!(evaluate_expression("!1", &vars).unwrap(), 0.0);
}

#[test]
fn test_complex_expressions() {
    let mut vars = HashMap::new();
    vars.insert("x".to_string(), 10.0);
    vars.insert("y".to_string(), 5.0);
    vars.insert("z".to_string(), 2.0);
    
    // Complex arithmetic with variables
    let result = evaluate_expression("(x + y) * z", &vars).unwrap();
    assert_eq!(result, 30.0);
    
    // Conditional with comparison
    let result = evaluate_expression("if(x > y, x * 2, y * 2)", &vars).unwrap();
    assert_eq!(result, 20.0);
    
    // Mixed operations
    let result = evaluate_expression("sqrt(x) + abs(y - z * 5)", &vars).unwrap();
    assert!((result - (10.0_f64.sqrt() + (5.0_f64 - 10.0_f64).abs())).abs() < 1e-10);
}

#[test]
fn test_trigonometric_functions() {
    let vars = HashMap::new();
    
    let result = evaluate_expression("sin(0)", &vars).unwrap();
    assert!((result - 0.0).abs() < 1e-10);
    
    let result = evaluate_expression("cos(0)", &vars).unwrap();
    assert!((result - 1.0).abs() < 1e-10);
    
    // Using pi/2 approximation
    let pi_half = std::f64::consts::PI / 2.0;
    let expr = format!("sin({})", pi_half);
    let result = evaluate_expression(&expr, &vars).unwrap();
    assert!((result - 1.0).abs() < 1e-10);
}

#[test]
fn test_error_handling() {
    let vars = HashMap::new();

    // Missing variable should error
    assert!(evaluate_expression("x + 5", &vars).is_err());

    // Division by zero returns infinity (IEEE 754)
    let result = evaluate_expression("5 / 0", &vars).unwrap();
    assert!(result.is_infinite() && result.is_sign_positive());

    // Square root of negative returns NaN (IEEE 754)
    let result = evaluate_expression("sqrt(-1)", &vars).unwrap();
    assert!(result.is_nan());

    // Invalid syntax should error
    assert!(parse_function("2 + * 3").is_err());
}

#[test]
fn test_variable_extraction() {
    let function = parse_function("x + y * sin(z)").unwrap();
    let variables = function.get_variables();
    
    assert_eq!(variables.len(), 3);
    assert!(variables.contains("x"));
    assert!(variables.contains("y"));
    assert!(variables.contains("z"));
}

#[test]
fn test_edge_cases() {
    let vars = HashMap::new();
    
    // Empty parentheses for functions
    assert_eq!(evaluate_expression("sum()", &vars).is_err(), true);
    
    // Single number
    assert_eq!(evaluate_expression("42", &vars).unwrap(), 42.0);
    
    // Unary operators
    assert_eq!(evaluate_expression("-5", &vars).unwrap(), -5.0);
    assert_eq!(evaluate_expression("+7", &vars).unwrap(), 7.0);
    
    // Nested function calls
    assert_eq!(evaluate_expression("abs(sin(0))", &vars).unwrap(), 0.0);
}

#[test]
fn test_scientific_notation() {
    let vars = HashMap::new();

    // Basic scientific notation
    assert_eq!(evaluate_expression("1e3", &vars).unwrap(), 1000.0);
    assert_eq!(evaluate_expression("1E3", &vars).unwrap(), 1000.0);
    assert_eq!(evaluate_expression("2.5e2", &vars).unwrap(), 250.0);
    assert_eq!(evaluate_expression("1.5E2", &vars).unwrap(), 150.0);

    // Negative exponents
    assert_eq!(evaluate_expression("1e-3", &vars).unwrap(), 0.001);
    assert_eq!(evaluate_expression("2.5e-2", &vars).unwrap(), 0.025);
    assert_eq!(evaluate_expression("5E-1", &vars).unwrap(), 0.5);

    // Positive exponents with explicit sign
    assert_eq!(evaluate_expression("1e+3", &vars).unwrap(), 1000.0);
    assert_eq!(evaluate_expression("2.5E+2", &vars).unwrap(), 250.0);

    // Scientific notation in expressions
    assert_eq!(evaluate_expression("1e3 + 1e2", &vars).unwrap(), 1100.0);
    assert_eq!(evaluate_expression("2e-3 * 1e6", &vars).unwrap(), 2000.0);
    assert_eq!(evaluate_expression("1.5e-2 + 2.5e-2", &vars).unwrap(), 0.04);

    // Scientific notation in function arguments
    assert_eq!(evaluate_expression("sqrt(1e4)", &vars).unwrap(), 100.0);
    assert_eq!(evaluate_expression("max(1e-3, 1e-2, 1e-1)", &vars).unwrap(), 0.1);
}

/// A word some languages use as a logical operator gets a hint, inside parentheses,
/// in a call, at the top level and in a program block. An unclosed parenthesis is still
/// reported as one.
#[test]
fn test_word_operators_get_a_hint() {
    for (expr, symbol) in [("(1 and 1)", "&&"), ("1 and 1", "&&"), ("max(1 OR 0, 2)", "||"),
                           ("not x", "!"), ("(not x)", "!"), ("if(not a, 1, 0)", "!"), ("not(x)", "!"),
                           ("NOT 1", "!"), ("not !x", "!")] {
        let err = parse_function(expr).expect_err("refused").to_string();
        assert!(err.contains("is not an operator") && err.contains(&format!("write '{symbol}'")), "{expr}: {err}");
    }
    // A 'not' that is not followed by an operand is left alone
    for expr in ["not + 1", "2 * not", "max(not, 1)"] {
        assert!(parse_function(expr).is_ok(), "{expr}");
    }
    // An infix 'not' has no symbol to swap in, so it gets the plain error
    let err = parse_function("(1 not 2)").expect_err("refused").to_string();
    assert!(err.contains("Expected ')' but found 'not'"), "{err}");
    let err = parse_function("(1 + 2").expect_err("refused").to_string();
    assert!(err.contains("Unmatched parentheses"), "{err}");
    let err = parse_function("(1 2)").expect_err("refused").to_string();
    assert!(err.contains("Expected ')' but found '2'"), "{err}");
    // In a program block, after an assignment, in the result and in an assertion
    for (program, symbol) in [("{ y = a and b; y }", "&&"), ("{ a or b }", "||"),
                              ("{ assert(a and b); a }", "&&")] {
        let err = parse_program(program).expect_err("refused").to_string();
        assert!(err.contains("is not an operator") && err.contains(&format!("write '{symbol}'")), "{program}: {err}");
    }
}
