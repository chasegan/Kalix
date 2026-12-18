package com.kalix.ide.linter.validators;

import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.DisplayName;

import java.util.List;

import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * Unit tests for FunctionExpressionValidator
 */
class FunctionExpressionValidatorTest {

    private FunctionExpressionValidator validator;

    @BeforeEach
    void setUp() {
        validator = new FunctionExpressionValidator();
    }

    // ==================== Valid Expressions ====================

    @Test
    @DisplayName("Simple number should be valid")
    void testSimpleNumber() {
        assertValid("5.0");
        assertValid("42");
        assertValid("-3.14");
        assertValid("1.23e-4");
    }

    @Test
    @DisplayName("Simple data reference should be valid")
    void testSimpleDataReference() {
        assertValid("data.evap");
        assertValid("data.rex_mpot_csv");
        assertValid("data.rex_mpot_csv.by_name.value");
        assertValid("data.temp_data.field_1.value");
    }

    @Test
    @DisplayName("Simple constant reference should be valid")
    void testSimpleConstantReference() {
        assertValid("const.pi");
        assertValid("const.node_1_demand_levels.high");
        assertValid("const.some_value");
        assertValid("const.nested.constant.path");
    }

    @Test
    @DisplayName("Simple arithmetic expressions should be valid")
    void testSimpleArithmetic() {
        assertValid("2 + 3");
        assertValid("10 - 5");
        assertValid("4 * 7");
        assertValid("20 / 4");
        assertValid("10 % 3");
    }

    @Test
    @DisplayName("Complex arithmetic expressions should be valid")
    void testComplexArithmetic() {
        assertValid("2 + 3 * 4");
        assertValid("(2 + 3) * 4");
        assertValid("data.evap * 1.2");
        assertValid("data.temp * 2.5 + 10");
        assertValid("(data.a + data.b) / 2");
    }

    @Test
    @DisplayName("Power expressions should be valid")
    void testPowerExpressions() {
        assertValid("2 ^ 3");
        assertValid("2 ** 3");
        assertValid("data.temp ^ 2");
        assertValid("pow(2, 3)");
    }

    @Test
    @DisplayName("Comparison expressions should be valid")
    void testComparisonExpressions() {
        assertValid("data.temp > 20");
        assertValid("data.temp >= 20");
        assertValid("data.temp < 20");
        assertValid("data.temp <= 20");
        assertValid("data.temp == 20");
        assertValid("data.temp != 20");
    }

    @Test
    @DisplayName("Logical expressions should be valid")
    void testLogicalExpressions() {
        // The engine's expression grammar uses C-style logical operators
        // (src/functions/operators.rs: "&&" -> And, "||" -> Or).
        assertValid("data.a > 0 && data.b > 0");
        assertValid("data.a > 0 || data.b > 0");
        assertValid("!(data.a > 0)");
    }

    @Test
    @DisplayName("Unary operators should be valid")
    void testUnaryOperators() {
        assertValid("-data.temp");
        assertValid("+5");
        assertValid("!data.flag");
    }

    @Test
    @DisplayName("Known functions should be valid")
    void testKnownFunctions() {
        // Conditional
        assertValid("if(data.temp > 20, 10.0, 5.0)");

        // Math functions
        assertValid("abs(-5)");
        assertValid("sqrt(16)");
        assertValid("sin(data.angle)");
        assertValid("cos(data.angle)");
        assertValid("exp(data.x)");
        assertValid("ln(data.x)");
        assertValid("log10(data.x)");
        assertValid("log2(data.x)");
        assertValid("sign(data.x)");
        assertValid("infill(data.x, 0)");
        assertInvalid("infill(data.x)", "expects 2 argument");
        assertInvalid("infill(data.x, 0, 1)", "expects 2 argument");

        // Aggregation
        assertValid("max(1, 2, 3)");
        assertValid("min(data.a, data.b)");
        assertValid("mean(data.x, data.y, data.z)");
        assertValid("sum(1, 2, 3, 4, 5)");
        assertValid("sum(data.x)"); // sum and mean accept a single argument
        assertValid("mean(data.x)");

        // Two argument
        assertValid("pow(2, 8)");
        assertValid("atan2(data.y, data.x)");
    }

    @Test
    @DisplayName("Functions that don't exist in the engine should be invalid")
    void testEngineDriftFunctions() {
        // These were historically accepted by the linter but never existed in
        // the engine's BuiltinFunction set - keep the two in sync.
        assertInvalid("log(data.x)", "Unknown function"); // deliberate: use ln or log10
        assertInvalid("avg(data.x, data.y)", "Unknown function"); // deliberate: the statistic is mean
        assertInvalid("sinh(data.x)", "Unknown function");
        assertInvalid("cosh(data.x)", "Unknown function");
        assertInvalid("tanh(data.x)", "Unknown function");
    }

    @Test
    @DisplayName("Nested function calls should be valid")
    void testNestedFunctions() {
        assertValid("max(abs(-5), sqrt(16))");
        assertValid("if(data.temp > 20, max(data.a, data.b), min(data.c, data.d))");
        assertValid("sin(cos(data.angle))");
    }

    @Test
    @DisplayName("Complex realistic expressions should be valid")
    void testComplexRealisticExpressions() {
        assertValid("if(data.temperature > 20, data.evap_high, data.evap_low) * 1.2");
        assertValid("max(data.rainfall * data.adjustment, 0)");
        assertValid("(data.flow - data.demand) * if(data.season == 1, 1.1, 0.9)");
    }

    @Test
    @DisplayName("Mixed data and constant references should be valid")
    void testMixedDataAndConstantReferences() {
        assertValid("data.temp * const.pi");
        assertValid("if(data.x > const.threshold, const.high, const.low)");
        assertValid("max(data.value, const.minimum) * const.adjustment_factor");
        assertValid("data.flow + const.base_offset - const.calibration.factor");
    }

    // ==================== Invalid Expressions ====================

    @Test
    @DisplayName("Empty expression should be invalid")
    void testEmptyExpression() {
        assertInvalid("", "Expression is empty");
    }

    @Test
    @DisplayName("Unbalanced parentheses should be invalid")
    void testUnbalancedParentheses() {
        assertInvalid("(2 + 3", "Expected RPAREN");
        assertInvalid("2 + 3)", "Unexpected tokens");
        assertInvalid("if(data.a > data.b, 1, 2", "Expected RPAREN");
    }

    @Test
    @DisplayName("Unknown function should be invalid")
    void testUnknownFunction() {
        assertInvalid("foo(1)", "Unknown function");
        assertInvalid("maximum(data.a, data.b)", "Unknown function"); // Should suggest 'max'
    }

    @Test
    @DisplayName("Wrong argument count should be invalid")
    void testWrongArgumentCount() {
        assertInvalid("if(data.a > data.b, 1)", "expects 3 argument");
        assertInvalid("abs(1, 2)", "expects 1 argument");
        assertInvalid("pow(2)", "expects 2 argument");
        assertInvalid("max(1)", "at least 2 argument");
    }

    @Test
    @DisplayName("Invalid operators should be invalid")
    void testInvalidOperators() {
        assertInvalid("data.a & data.b", "Invalid operator '&'");
        assertInvalid("data.a | data.b", "Invalid operator '|'");
        assertInvalid("data.a = 5", "Invalid operator '='");
    }

    @Test
    @DisplayName("Malformed data references should be invalid")
    void testMalformedDataReferences() {
        assertInvalid("data..evap", "Malformed data reference");
        assertInvalid("data.", "Incomplete data reference");
        assertInvalid("data.evap.", "Malformed data reference");
    }

    @Test
    @DisplayName("Malformed constant references should be invalid")
    void testMalformedConstantReferences() {
        assertInvalid("const..pi", "Malformed constant reference");
        assertInvalid("const.", "Incomplete constant reference");
        assertInvalid("const.value.", "Malformed constant reference");
    }

    @Test
    @DisplayName("Trailing operators should be invalid")
    void testTrailingOperators() {
        assertInvalid("data.evap *", "Expected number");
        assertInvalid("5 +", "Expected number");
    }

    @Test
    @DisplayName("Division by a zero constant is allowed (a valid NaN-manufacturing idiom)")
    void testDivisionByZeroConstant() {
        assertValid("5 / 0");
        assertValid("data.x / 0");
    }

    @Test
    @DisplayName("Missing commas in function calls should be invalid")
    void testMissingCommas() {
        assertInvalid("if(data.a > data.b 10 5)", "Expected RPAREN");
        assertInvalid("max(1 2 3)", "Expected RPAREN");
    }

    @Test
    @DisplayName("Invalid number format should be invalid")
    void testInvalidNumberFormat() {
        assertInvalid("1.2.3", "Unexpected tokens");
        assertInvalid("..5", "Unexpected character");
    }

    @Test
    @DisplayName("Unexpected characters should be invalid")
    void testUnexpectedCharacters() {
        assertInvalid("data.evap @ 5", "Unexpected character");
        assertInvalid("$var", "Unexpected character");
        assertInvalid("#comment", "Unexpected character");
    }

    // ==================== Edge Cases ====================

    @Test
    @DisplayName("Whitespace should be handled correctly")
    void testWhitespace() {
        assertValid("  2 + 3  ");
        assertValid("if ( data.temp > 20 , 10 , 5 )");
    }

    @Test
    @DisplayName("Case sensitivity for function names")
    void testCaseInsensitivity() {
        assertValid("IF(data.temp > 20, 10, 5)");
        assertValid("Max(1, 2, 3)");
        assertValid("SIN(data.angle)");
    }

    @Test
    @DisplayName("Scientific notation should be valid")
    void testScientificNotation() {
        assertValid("1.5e10");
        assertValid("2.3E-5");
        assertValid("1e6");
    }

    @Test
    @DisplayName("Very long data reference paths should be valid")
    void testLongDataPaths() {
        assertValid("data.very.long.path.to.some.deeply.nested.value");
    }

    // ==================== Edge-case Tests ====================

    @Test
    @DisplayName("Unterminated bracket in a reference should be invalid")
    void testUnterminatedBracket() {
        // Historically the tokenizer consumed the rest of the input scanning for ']'
        // and the expression validated clean.
        assertInvalid("data.rain[unclosed", "Unterminated '['");
        assertInvalid("node.storage1.dsflow[-1, 0", "Unterminated '['");
        assertValid("data.rain[-1, 0]");
    }

    @Test
    @DisplayName("Division by a zero constant is allowed for every zero spelling")
    void testDivisionByZeroSpellings() {
        assertValid("data.a / 0");
        assertValid("data.a / 0.0");
        assertValid("data.a / 0e5");
        assertValid("data.a / 0.5");
    }

    @Test
    @DisplayName("Simple expressions should be very fast (<1ms)")
    void testFastPathPerformance() {
        long start = System.nanoTime();
        for (int i = 0; i < 10000; i++) {
            validator.validate("data.evap");
            validator.validate("5.0");
            validator.validate("2 + 3");
        }
        long elapsed = (System.nanoTime() - start) / 1_000_000; // Convert to ms

        double avgTime = elapsed / 30000.0; // 10000 iterations * 3 expressions
        assertTrue(avgTime < 1.0,
            "Average fast path time should be < 1ms, was: " + avgTime + "ms");
    }

    @Test
    @DisplayName("Functions should be case-insensitive")
    void testCaseInsensitiveFunctions() {
        // Test various capitalizations of common functions
        assertValid("MAX(data.a, data.b)");
        assertValid("Max(data.a, data.b)");
        assertValid("max(data.a, data.b)");

        assertValid("MIN(data.a, data.b)");
        assertValid("Min(data.a, data.b)");

        assertValid("IF(data.a > data.b, 1, 2)");
        assertValid("If(data.a > data.b, 1, 2)");

        assertValid("ABS(data.a)");
        assertValid("Abs(data.a)");

        assertValid("SQRT(data.a)");
        assertValid("Sqrt(data.a)");

        assertValid("POW(data.a, 2)");
        assertValid("Pow(data.a, 2)");
    }

    // ==================== Table Lookups ====================

    @Test
    @DisplayName("Table lookup calls should be valid without model context")
    void testTableCallsWithoutContext() {
        assertValid("table.rating(data.stage)");
        assertValid("table.pump(sim.month, node.dam.volume)");
        assertValid("2 * table.rating(data.stage) + 1");
        assertValid("max(table.rating(data.stage), const.floor_value)");
        assertValid("table.rating(table.other(data.x))");
    }

    @Test
    @DisplayName("Bare table references should be invalid")
    void testBareTableReference() {
        assertInvalid("table.rating", "must be called with arguments");
        assertInvalid("2 * table.rating", "must be called with arguments");
    }

    @Test
    @DisplayName("Malformed table references should be invalid")
    void testMalformedTableReferences() {
        assertInvalid("table.", "Incomplete table reference");
        // The tokenizer stops a dotted read at a double dot, so this surfaces
        // as an incomplete reference ("table.") rather than a dot-count error.
        assertInvalid("table..rating(1)", "Incomplete table reference");
        assertInvalid("table.a.b(1)", "table names cannot contain dots");
    }

    @Test
    @DisplayName("Table existence and arity should be validated with model context")
    void testTableValidationWithModelContext() {
        String ini = """
            [table.rating]
            values = 0, 0, 1, 100

            [table.pump]
            n_cols = 3
            values = x, 1, 2, 0, 5, 6
            """;
        com.kalix.ide.linter.parsing.INIModelParser.ParsedModel model =
                com.kalix.ide.linter.parsing.INIModelParser.parse(ini);
        com.kalix.ide.linter.model.ValidationContext context =
                com.kalix.ide.linter.model.ValidationContext.builder().model(model).build();

        assertTrue(validator.validate("table.rating(data.stage)", context).isEmpty());
        assertTrue(validator.validate("table.pump(sim.month, data.volume)", context).isEmpty());

        // Unknown table
        assertFalse(validator.validate("table.nope(1)", context).isEmpty());
        // 1D table called with 2 arguments
        List<String> errors = validator.validate("table.rating(1, 2)", context);
        assertTrue(errors.stream().anyMatch(e -> e.contains("expects 1 argument")),
                "Expected 1D arity error, got: " + errors);
        // 2D table called with 1 argument
        errors = validator.validate("table.pump(1)", context);
        assertTrue(errors.stream().anyMatch(e -> e.contains("expects 2 arguments")),
                "Expected 2D arity error, got: " + errors);
    }

    // ==================== Temporal & Clamp Functions ====================

    @Test
    @DisplayName("Temporal and clamp functions validate their arity")
    void testTemporalAndClampFunctions() {
        assertValid("moving_mean(data.x, 30, 0)");
        assertInvalid("moving_mean(data.x, 30)", "expects 3 argument");
        assertValid("steps_since(sim.new_month)");
        assertValid("latch(data.x, sim.new_month, 0)");
        assertInvalid("latch(data.x, sim.new_month)", "expects 3 argument");
        assertInvalid("latch(data.x, sim.new_month, 0, 1)", "expects 3 argument");
        assertValid("clamp(data.x, 0, 10)");
        assertInvalid("clamp(1, 2)", "expects 3 argument");
    }

    // ==================== Calendar-boundary Sim Flags ====================

    @Test
    @DisplayName("Calendar-boundary sim flags are valid; unknown ones are rejected")
    void testCalendarBoundarySimFlags() {
        assertValid("sim.new_day");
        assertValid("sim.new_month");
        assertValid("sim.new_year");
        assertInvalid("sim.new_week", "Unknown sim variable");
    }

    // ==================== Engine-drift Function Names ====================

    @Test
    @DisplayName("Drift-prone function names are rejected with a did-you-mean suggestion")
    void testDriftFunctionSuggestions() {
        assertInvalid("running_mean(data.x, 5, 0)", "Unknown function");
        assertInvalid("running_mean(data.x, 5, 0)", "did you mean 'moving_mean'");
        assertInvalid("running_sum(data.x, 5, 0)", "did you mean 'moving_sum'");
        assertInvalid("rolling_mean(data.x, 5, 0)", "did you mean 'moving_mean'");
        assertInvalid("days_since(sim.new_day)", "did you mean 'steps_since'");
        assertInvalid("avg(data.x, data.y)", "did you mean 'mean'");
        assertInvalid("log(data.x)", "did you mean 'ln'");
    }

    @Test
    @DisplayName("nan and inf are numbers, in any case, as the engine reads them")
    void testNanAndInfAreNumbers() {
        for (String valid : List.of("nan", "INF", "-inf", "if(data.x < 10, 0, inf)", "infill(data.x, NaN)",
                "min(inf, data.x)", "data.x[-1, inf]", "moving_max(data.x, 3, -INF)", "const.inf + 1", "moving_sum(data.x, 3, nan)",
                "{ cap = inf; min(data.x, cap) }")) {
            assertValid(valid);
        }
    }

    @Test
    @DisplayName("nan and inf are refused as window lengths and as local names, as the engine refuses them")
    void testNanAndInfAreRefusedAsWindowsAndNames() {
        for (String window : List.of("inf", "nan")) {
            assertInvalid("moving_sum(data.x, " + window + ", 0)", "must be a positive integer");
            assertInvalid("moving_sum_years(data.x, " + window + ", 7)", "must be a positive integer");
            assertInvalid("moving_sum_days(data.x, " + window + ")", "must be a positive integer");
            assertInvalid("moving_sum_years(data.x, 3, " + window + ")", "integer between 1 and 12");
        }
        assertInvalid("{ inf = 3; inf }", "Cannot use reserved word name 'inf' as a local variable");
        assertInvalid("{ NaN = 3; 1 }", "Cannot use reserved word name 'nan' as a local variable");
    }

    // ==================== Program Blocks ====================

    @Test
    @DisplayName("A well-formed program block is valid")
    void testValidProgramBlock() {
        assertValid("{ x = data.a * 2; assert(x >= 0); x + 1 }");
    }

    @Test
    @DisplayName("Program blocks that never yield a bare result are rejected")
    void testProgramBlockNoResult() {
        assertInvalid("{ x = 1; x; }", "no result value");
        assertInvalid("{ x = 1; }", "no result value");
        assertInvalid("{}", "no result value");
    }

    @Test
    @DisplayName("A non-final bare expression in a block has no effect")
    void testProgramBlockStatementHasNoEffect() {
        assertInvalid("{ 1 + 2; 3 }", "Statement has no effect");
    }

    @Test
    @DisplayName("Assigning to a dotted model reference in a block is rejected")
    void testProgramBlockCannotAssignDotted() {
        assertInvalid("{ data.x = 1; 1 }", "Cannot assign to");
    }

    @Test
    @DisplayName("A builtin function name cannot be a local variable")
    void testProgramBlockBuiltinLocalName() {
        assertInvalid("{ min = 1; min }", "builtin function name");
    }

    @Test
    @DisplayName("A local used before assignment is rejected")
    void testProgramBlockUsedBeforeAssigned() {
        assertInvalid("{ y = x + 1; y }", "used before it is assigned");
    }

    @Test
    @DisplayName("A block missing its closing brace reports as unclosed")
    void testProgramBlockUnclosed() {
        assertInvalid("{ x = 1; x", "Unclosed program block");
    }

    @Test
    @DisplayName("A plain assert (outside a block) is rejected as a statement")
    void testAssertAsPlainExpression() {
        assertInvalid("assert(data.x > 0)", "statement");
    }

    // ==================== User-defined Function References ====================

    @Test
    @DisplayName("User-defined fn calls need no unknown-function error without a model")
    void testFnCallWithoutModel() {
        assertValid("fn.double(5)");
    }

    @Test
    @DisplayName("A bare fn reference must be called with parentheses")
    void testBareFnReference() {
        assertInvalid("fn.double", "must be called");
    }

    @Test
    @DisplayName("Dotted fn names are rejected")
    void testDottedFnReference() {
        assertInvalid("fn.a.b(1)", "cannot contain dots");
    }

    // ==================== Var References ====================

    @Test
    @DisplayName("Var references validate their shape and reject forward lookups")
    void testVarReferences() {
        assertValid("var.acct.headroom");
        assertInvalid("var.acct", "Invalid var reference");
        assertInvalid("var.acct.headroom[1, 0]", "Forward lookup");
        assertValid("var.acct.headroom[-1, 0]");
    }

    // ==================== Fn Body Validation ====================

    @Test
    @DisplayName("Fn bodies resolve bare names against their parameters")
    void testValidateFnBody() {
        assertFnBodyValid("x * 2", List.of("x"));
        assertFnBodyInvalid("y * 2", List.of("x"), "used before it is assigned");
        assertFnBodyInvalid("{ b = a; a = 1; b + x }", List.of("x"), "used before it is assigned");
        assertFnBodyValid("{ m = x + 1; m * 2 }", List.of("x"));
        // 'this.' is late-bound to the calling node, so it passes here.
        assertFnBodyValid("this.inflow[-1, 0] + x", List.of("x"));
    }

    // ============ moving_* literal window/default rule (finding #3) ============

    @Test
    @DisplayName("moving_* accepts a bare positive-integer window and a bare default")
    void testMovingLiteralArgsAccepted() {
        assertValid("moving_mean(data.x, 30, 0)");
        assertValid("moving_sum(data.q, 1, 0)");
        assertValid("moving_min(data.q, 5, 0)");
    }

    @Test
    @DisplayName("moving_* rejects a non-literal window (state is sized at model load)")
    void testMovingNonLiteralWindowRejected() {
        assertInvalid("moving_mean(data.q, data.window, 0)", "window (2nd argument) must be known when the model loads");
        assertInvalid("moving_mean(data.q, const.n, 0)", "window (2nd argument) must be known when the model loads");
        assertInvalid("moving_min(data.x, 2 * data.n, 0)", "window (2nd argument) must be known when the model loads");
        assertInvalid("moving_min(data.x, month_at(1), 0)", "window (2nd argument) must be known when the model loads");
    }

    @Test
    @DisplayName("moving_* takes arithmetic on literals, which the engine works out at load")
    void testMovingLiteralArithmeticAccepted() {
        assertValid("moving_min(data.x, 2+3, 0)");
        assertValid("moving_mean(data.x, 4 * 7, -(1 / 2))");
        assertValid("moving_mean(data.x, max(3, round(7.2)), 0)");
        assertValid("moving_sum_years(data.x, 1 + 1, 3 + 4)");
        assertValid("moving_sum_months(data.x, (12))");
        assertValid("moving_mean(data.x, table.t(3), 0)");
        assertValid("moving_mean(data.x, fn.week(), 0)");
        assertValid("{ n = 7; moving_mean(data.x, n, 0) }");
        assertValid("{ n = data.x; n = 7; moving_mean(data.x, N * 2, n) }");
        assertValid("moving_mean(data.x, fn.second(data.x, 2), 0)");
        assertValid("{ n = fn.second(const.k, 2); moving_mean(data.x, n, 0) }");
        assertInvalid("{ n = const.k; moving_mean(data.x, n, 0) }", "window (2nd argument) must be known when the model loads");
        assertInvalid("{ n = 7; n = data.x; m = n + 1; moving_mean(data.x, M, 0) }", "window (2nd argument) must be known when the model loads");
        assertInvalid("moving_mean(data.x, fn.second(data.x, 2) + data.x, 0)", "window (2nd argument) must be known when the model loads");
        assertFnBodyValid("moving_mean(v, n, 0)", List.of("v", "n"));
        assertInvalid("{ d = data.x; moving_mean(data.x, 7, d) }", "default (3rd argument) must be known when the model loads");
        assertInvalid("moving_mean(data.x, table.t(data.n), 0)", "window (2nd argument) must be known when the model loads");
        assertValid("moving_mean(moving_mean(data.x, 3, 0), 2 * 2, 0)");
        assertInvalid("moving_mean(moving_mean(data.x, data.n, 0), 2 * 2, 0)", "window (2nd argument) must be known when the model loads");
    }

    @Test
    @DisplayName("moving_* rejects a non-positive-integer literal window")
    void testMovingNonIntegerWindowRejected() {
        assertInvalid("moving_sum(data.q, 2.5, 0)", "positive integer");
        assertInvalid("moving_sum(data.q, 0, 0)", "positive integer");
    }

    @Test
    @DisplayName("moving_* rejects a non-literal default")
    void testMovingNonLiteralDefaultRejected() {
        assertInvalid("moving_mean(data.q, 3, data.d)", "default (3rd argument) must be known when the model loads");
        // A signed literal is a constant; a signed reference is not.
        assertValid("moving_min(data.q, 3, -1)");
        assertValid("moving_max(data.q, 3, +2.5)");
        assertInvalid("moving_min(data.q, 3, -data.x)", "must be known when the model loads");
        assertInvalid("moving_sum(data.q, -3, 0)", "positive integer");
    }

    @Test
    @DisplayName("*_since functions carry no literal constraint on their arguments")
    void testSinceFunctionsUnconstrained() {
        assertValid("sum_since(data.q, sim.new_month)");
        assertValid("count_since(data.q > data.threshold, sim.new_year)");
        assertValid("steps_since(data.flag)");
    }

    // ============ moving_*_years literal n/wy_month rule ============

    @Test
    @DisplayName("moving_*_years accepts a bare positive n and a bare wy_month in [1,12]")
    void testMovingYearsLiteralArgsAccepted() {
        assertValid("moving_sum_years(data.x, 5, 7)");
        assertValid("moving_min_years(data.x, 3, 12)");
        assertValid("moving_max_years(data.x, 10, 6)");
    }

    @Test
    @DisplayName("moving_*_years rejects a non-literal window length (state is sized at model load)")
    void testMovingYearsNonLiteralNRejected() {
        assertInvalid("moving_sum_years(data.q, data.n, 7)",
                "window length (2nd argument) must be known when the model loads");
        assertInvalid("moving_sum_years(data.q, const.n, 7)",
                "window length (2nd argument) must be known when the model loads");
    }

    @Test
    @DisplayName("moving_*_years rejects a non-positive-integer window length")
    void testMovingYearsNRejected() {
        assertInvalid("moving_sum_years(data.q, 0, 7)", "window length (2nd argument) must be a positive integer");
        assertInvalid("moving_sum_years(data.q, 2.5, 7)", "window length (2nd argument) must be a positive integer");
        assertInvalid("moving_sum_years(data.q, -1, 7)", "positive integer");
    }

    @Test
    @DisplayName("moving_*_years rejects a wy_month that is non-literal or outside [1,12]")
    void testMovingYearsWyMonthRejected() {
        assertInvalid("moving_sum_years(data.q, 3, data.month)",
                "water year month (3rd argument) must be known when the model loads");
        assertInvalid("moving_sum_years(data.q, 3, 0)", "water year month (3rd argument) must be an integer between 1 and 12");
        assertInvalid("moving_sum_years(data.q, 3, 13)", "water year month (3rd argument) must be an integer between 1 and 12");
        assertInvalid("moving_sum_years(data.q, 3, 6.5)", "water year month (3rd argument) must be an integer between 1 and 12");
    }

    @Test
    @DisplayName("moving_*_years is a distinct validation family from the fixed-window moving_* rule")
    void testMovingYearsNotConflatedWithFixedWindow() {
        // The fixed-window family allows any constant in slot 3 (the element
        // default); this family requires a month in [1,12] there.
        assertValid("moving_sum(data.q, 3, 7)");
        assertInvalid("moving_sum_years(data.q, 3, 99)", "between 1 and 12");
    }

    // ============ moving_*_months / moving_*_days literal n rule ============

    @Test
    @DisplayName("moving_*_months / moving_*_days accept a bare positive-integer n")
    void testMovingPeriodicLiteralArgsAccepted() {
        assertValid("moving_sum_months(data.x, 3)");
        assertValid("moving_min_months(data.x, 12)");
        assertValid("moving_max_months(data.x, 6)");
        assertValid("moving_sum_days(data.x, 3)");
        assertValid("moving_min_days(data.x, 12)");
        assertValid("moving_max_days(data.x, 6)");
    }

    @Test
    @DisplayName("moving_*_months / moving_*_days reject a non-literal n (state is sized at model load)")
    void testMovingPeriodicNonLiteralNRejected() {
        assertInvalid("moving_sum_months(data.q, data.n)", "window length (2nd argument) must be known when the model loads");
        assertInvalid("moving_sum_months(data.q, const.n)", "window length (2nd argument) must be known when the model loads");
        assertInvalid("moving_sum_days(data.q, data.n)", "window length (2nd argument) must be known when the model loads");
    }

    @Test
    @DisplayName("moving_*_months / moving_*_days reject a non-positive-integer literal n")
    void testMovingPeriodicNonIntegerNRejected() {
        assertInvalid("moving_sum_months(data.q, 2.5)", "positive integer");
        assertInvalid("moving_sum_months(data.q, 0)", "positive integer");
        assertInvalid("moving_sum_days(data.q, 2.5)", "positive integer");
        assertInvalid("moving_sum_days(data.q, 0)", "positive integer");
    }

    @Test
    @DisplayName("moving_*_months / moving_*_days take no wy_month and are a distinct family from moving_*_years")
    void testMovingPeriodicNotConflatedWithAnnual() {
        // Only 2 arguments — a 3rd argument is a genuine arity error, not a
        // wy_month/n_years pair.
        assertInvalid("moving_sum_months(data.q, 6, 3)", "expects 2 argument");
        assertInvalid("moving_sum_days(data.q, 6, 3)", "expects 2 argument");
    }

    // ============ fn arity consistency (finding #4) ============

    @Test
    @DisplayName("A trailing-comma [fn] signature is unregistered, so a call is 'unknown', not a bogus arity")
    void testFnArityConsistentWithTrailingComma() {
        String ini = """
            [fn]
            foo(a,) = a
            bar(a, b) = a + b
            """;
        var context = contextFor(ini);
        // foo(a,) is an invalid signature (rejected by FnSectionValidator), so it
        // is not in the registry - the call is 'unknown', never "expects 2".
        List<String> fooErrors = validator.validate("fn.foo(5)", context);
        assertTrue(fooErrors.stream().anyMatch(e -> e.contains("Unknown function")),
                "expected unknown-function, got: " + fooErrors);
        assertTrue(fooErrors.stream().noneMatch(e -> e.contains("expects")),
                "must not emit a bogus arity error, got: " + fooErrors);
        // A well-formed definition still gets a real arity error.
        assertTrue(validator.validate("fn.bar(1)", context).stream()
                .anyMatch(e -> e.contains("expects 2 arguments")));
        assertTrue(validator.validate("fn.bar(1, 2)", context).isEmpty());
    }

    // ============ var refs: case-insensitive + phase excluded (findings #2, #6) ============

    @Test
    @DisplayName("A var reference resolves case-insensitively on block and key")
    void testVarReferenceCaseInsensitive() {
        String ini = """
            [var.acct]
            headroom = 5.0
            """;
        var context = contextFor(ini);
        assertTrue(validator.validate("var.acct.headroom", context).isEmpty());
        assertTrue(validator.validate("var.Acct.Headroom", context).isEmpty(),
                "block and key should match case-insensitively");
        assertFalse(validator.validate("var.acct.missing", context).isEmpty());
    }

    @Test
    @DisplayName("var.<block>.phase is not a valid reference (the engine skips 'phase')")
    void testVarPhaseNotReferenceable() {
        String ini = """
            [var.acct]
            phase = flow
            headroom = 5.0
            """;
        var context = contextFor(ini);
        List<String> errors = validator.validate("var.acct.phase", context);
        assertTrue(errors.stream().anyMatch(e -> e.contains("Unknown var")),
                "phase must be excluded from var references, got: " + errors);
    }

    // ==================== Account / RAS references ====================

    @Test
    @DisplayName("Account references should be valid")
    void testAccountReferences() {
        assertValid("acc.smith.opening_balance");
        assertValid("acc.smith.closing_balance");
        assertValid("acc.smith.debits");
        assertValid("acc.smith.size");
        assertValid("acc.smith.allocation_pct[-1, 0]");
        assertValid("0.1 * acc.smith.opening_balance");
        assertValid("if(acc.smith.opening_balance > 10, 5, 0)");
        assertValid("acc.smith.closing_balance[-1, 0]");
        assertValid("ras.gs_rollover.fired");
        assertValid("ras.gs_rollover.fired[-1, 0]");
        assertValid("ras.share.amount");
        assertValid("ras.share.undistributed[-1, 0]");
    }

    @Test
    @DisplayName("Malformed account references should be invalid")
    void testMalformedAccountReferences() {
        assertInvalid("acc.smith", "Invalid account reference");
        assertInvalid("acc.smith.balance", "Unknown field for account");
        assertInvalid("acc.smith.space", "Unknown field for account");
        assertInvalid("acc.smith.opening_balance[1, 0]", "Forward lookup not supported");
        assertInvalid("ras.r1.went_off", "Unknown RAS field");
        assertInvalid("ras.r1", "Invalid RAS reference");
    }

    @Test
    @DisplayName("Group aggregates accept only the summable fields")
    void testAccountGroupFields() {
        String ini = """
                [acc.gs_annual]
                accounts = name, size,
                           smith, 42,

                [node.n1]
                type = inflow
                loc = 0, 0
                """;
        com.kalix.ide.linter.model.ValidationContext context = contextFor(ini);

        // gs_annual names a group: every account field aggregates, size and
        // use included (mirrors the engine's GROUP_SERIES_FIELDS)
        assertTrue(validator.validate("acc.gs_annual.opening_balance", context).isEmpty(),
                "group opening_balance should be valid");
        assertTrue(validator.validate("acc.gs_annual.size", context).isEmpty(),
                "group size aggregate should be valid");
        assertTrue(validator.validate("acc.gs_annual.use", context).isEmpty(),
                "group use aggregate should be valid");
        assertTrue(validator.validate("acc.gs_annual.allocation_pct", context).isEmpty(),
                "group allocation_pct should be valid");
        assertTrue(validator.validate("acc.gs_annual.sizes", context).stream()
                        .anyMatch(e -> e.contains("Unknown field for account group")),
                "the group field set stays closed");

        // smith is not a section, so it reads as an account: 'size' is fine
        assertTrue(validator.validate("acc.smith.size", context).isEmpty(),
                "account size should be valid");

        // An account has a debit factor and a group has none (#520)
        assertTrue(validator.validate("acc.smith.debit_factor", context).isEmpty(),
                "account debit_factor should be valid");
        assertTrue(validator.validate("acc.gs_annual.debit_factor", context).stream()
                        .anyMatch(e -> e.contains("Unknown field for account group")),
                "a group has no debit_factor");
    }

    // ==================== Helper Methods ====================

    private com.kalix.ide.linter.model.ValidationContext contextFor(String ini) {
        com.kalix.ide.linter.parsing.INIModelParser.ParsedModel model =
                com.kalix.ide.linter.parsing.INIModelParser.parse(ini);
        return com.kalix.ide.linter.model.ValidationContext.builder().model(model).build();
    }

    private void assertFnBodyValid(String body, List<String> params) {
        List<String> errors = validator.validateFnBody(body, params,
                com.kalix.ide.linter.model.ValidationContext.empty());
        assertTrue(errors.isEmpty(),
            "Fn body '" + body + "' should be valid, but got errors: " + errors);
    }

    private void assertFnBodyInvalid(String body, List<String> params, String expectedError) {
        List<String> errors = validator.validateFnBody(body, params,
                com.kalix.ide.linter.model.ValidationContext.empty());
        assertFalse(errors.isEmpty(),
            "Fn body '" + body + "' should be invalid");
        assertTrue(errors.stream().anyMatch(e -> e.contains(expectedError)),
            "Expected error containing '" + expectedError + "', but got: " + errors);
    }

    private void assertValid(String expression) {
        List<String> errors = validator.validate(expression);
        assertTrue(errors.isEmpty(),
            "Expression '" + expression + "' should be valid, but got errors: " + errors);
    }

    private void assertInvalid(String expression, String expectedError) {
        List<String> errors = validator.validate(expression);
        assertFalse(errors.isEmpty(),
            "Expression '" + expression + "' should be invalid");

        boolean foundMatch = errors.stream()
            .anyMatch(error -> error.contains(expectedError));

        assertTrue(foundMatch,
            "Expected error containing '" + expectedError + "', but got: " + errors);
    }
}
