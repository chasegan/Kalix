package com.kalix.ide.linter.validators;

import com.kalix.ide.language.ExpressionLanguage;
import com.kalix.ide.linter.parsing.INIModelParser;
import com.kalix.ide.linter.parsing.IniSyntax;
import com.kalix.ide.linter.LinterSchema;
import com.kalix.ide.linter.model.FnRegistry;
import com.kalix.ide.linter.model.ValidationContext;
import com.kalix.ide.linter.schema.NodeTypeDefinition;
import com.kalix.ide.linter.utils.ValidationUtils;
import com.kalix.ide.utils.Name;

import java.util.ArrayList;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;

/**
 * Validates function expressions used in model parameters.
 * Supports these types of inputs:
 * - Data references: "data.evap", "data.field.subfield"
 * - Constant references: "const.pi", "const.node_1_demand_levels.high"
 * - Node output references: "node.node13_inflow.ds_1"
 * - This references: "this.dsflow", "this.volume" (shorthand for current node outputs)
 * - Sim references: "sim.year", "sim.month", "sim.day", "sim.day_of_year", "sim.step",
 *   and the calendar-boundary flags "sim.new_day", "sim.new_month", "sim.new_year"
 * - Table lookups: "table.rating(x)" (1D), "table.pump(col_key, row_key)" (2D)
 * - User-defined function calls: "fn.net_demand(x, y)" (validated against the [fn] section)
 * - Var references: "var.accounting.headroom" (a series written by a [var.*] block)
 * - Constant expressions: "5.0", "2 + 3"
 * - Complex functions: "if(data.temp > 20, 10.0, 5.0) * 1.2"
 * - Program blocks: "{ x = data.a * 2; assert(x >= 0); x + 1 }" - ';'-terminated
 *   statements (local assignments and asserts) followed by a bare result expression
 *
 * The known-function set and sim-variable set derive from the single Java
 * language definition ({@link ExpressionLanguage}), which mirrors the engine's
 * BuiltinFunction enum (src/functions/functions.rs).
 *
 * Performance target: < 10ms per expression validation
 */
public class FunctionExpressionValidator {

    // Known functions with their argument counts (negative = variadic with
    // minimum argument count of -value). Derived from ExpressionLanguage.
    private static final Map<String, Integer> KNOWN_FUNCTIONS = ExpressionLanguage.functionArities();

    // Fast-path recognisers, compiled once: these run per expression per validation
    // pass, and String.matches would recompile each pattern every call.
    private static final java.util.regex.Pattern NUMBER_FAST_PATTERN =
        java.util.regex.Pattern.compile("^-?\\d+(\\.\\d+)?([eE][+-]?\\d+)?$");
    private static final java.util.regex.Pattern DATA_REF_FAST_PATTERN =
        java.util.regex.Pattern.compile("^data\\.[a-zA-Z_][a-zA-Z0-9_]*(\\.[a-zA-Z_][a-zA-Z0-9_]*)*(\\[.*?\\])?$");
    private static final java.util.regex.Pattern CONST_REF_FAST_PATTERN =
        java.util.regex.Pattern.compile("^const\\.[a-zA-Z_][a-zA-Z0-9_]*(\\.[a-zA-Z_][a-zA-Z0-9_]*)*$");
    private static final java.util.regex.Pattern NODE_REF_FAST_PATTERN =
        java.util.regex.Pattern.compile("^node\\.[a-zA-Z_][a-zA-Z0-9_]*\\.[a-zA-Z_][a-zA-Z0-9_]*(\\[.*?\\])?$");
    private static final java.util.regex.Pattern THIS_REF_FAST_PATTERN =
        java.util.regex.Pattern.compile("^this\\.[a-zA-Z_][a-zA-Z0-9_]*(\\[.*?\\])?$");

    // Known simulation variables. Derived from ExpressionLanguage.
    private static final Set<String> KNOWN_SIM_VARIABLES = ExpressionLanguage.simVariableNames();

    /**
     * Validate a function expression without model context. Convenience for callers
     * (and tests) that only need syntax-level validation - node and 'this' references
     * cannot be checked without a context.
     */
    public List<String> validate(String expression) {
        return validate(expression, ValidationContext.empty());
    }

    /**
     * Validate a function expression with full context.
     * Returns empty list if expression is valid.
     *
     * <p>The context enables validation of:</p>
     * <ul>
     *   <li>node.xxx.yyy references - validates node exists and output is allowed</li>
     *   <li>this.yyy references - validates output is allowed for current node type</li>
     * </ul>
     *
     * @param expression The expression to validate
     * @param context The validation context (use {@link ValidationContext#empty()} for basic validation)
     * @return List of error messages, empty if valid
     */
    public List<String> validate(String expression, ValidationContext context) {
        if (expression == null) {
            return List.of("Expression is null");
        }
        if (context == null) {
            context = ValidationContext.empty();
        }

        return performValidation(expression.trim(), context);
    }

    private List<String> performValidation(String expression, ValidationContext context) {
        List<String> errors = new ArrayList<>();

        // Fast path: empty expression
        if (expression.isEmpty()) {
            errors.add("Expression is empty");
            return errors;
        }

        // Program block: '{ statements; result }' - the block form of a value.
        // Only legal as the entire value, so the first character decides.
        if (expression.startsWith("{")) {
            try {
                Tokenizer tokenizer = new Tokenizer(expression);
                Parser parser = new Parser(tokenizer, context);
                parser.parseProgram(errors);
                if (errors.isEmpty() && parser.current.type != TokenType.EOF) {
                    errors.add("Unexpected tokens after closing '}': '" + parser.current.value + "'");
                }
            } catch (ParseException e) {
                errors.add(e.getMessage());
            } catch (Exception e) {
                errors.add("Failed to parse program: " + e.getMessage());
            }
            return errors;
        }

        // Fast path: simple number
        if (isSimpleNumber(expression)) {
            return errors; // Valid
        }

        // Fast path: simple data reference
        if (isSimpleDataReference(expression)) {
            return errors; // Valid
        }

        // Fast path: simple constant reference
        if (isSimpleConstantReference(expression)) {
            return errors; // Valid
        }

        // Fast path: simple node reference
        if (isSimpleNodeReference(expression)) {
            // Validate node reference if model/schema available
            if (context.hasModelAndSchema()) {
                // Strip optional square brackets before validation
                String refWithoutBrackets = expression.replaceFirst("\\[.*?\\]$", "");
                String error = ValidationUtils.validateNodeReference(refWithoutBrackets, context.getModel(), context.getSchema());
                if (error != null) {
                    errors.add(error);
                }
            }
            return errors; // Valid format-wise
        }

        // Fast path: simple this reference
        if (isSimpleThisReference(expression)) {
            validateThisReference(expression, context, errors);
            return errors;
        }

        // Fast path: simple sim reference
        if (isSimpleSimReference(expression)) {
            return errors; // Valid
        }

        // Complex expression - tokenize and parse
        try {
            Tokenizer tokenizer = new Tokenizer(expression);
            Parser parser = new Parser(tokenizer, context);
            parser.parseExpression(errors);

            // Check for trailing tokens
            if (parser.current.type != TokenType.EOF) {
                errors.add("Unexpected tokens after expression: '" + parser.current.value + "'");
            }

        } catch (ParseException e) {
            errors.add(e.getMessage());
        } catch (Exception e) {
            errors.add("Failed to parse expression: " + e.getMessage());
        }

        return errors;
    }

    /**
     * Validate a [var.*] definition value: exactly {@link #validate(String,
     * ValidationContext)} plus the one reference only a var definition has —
     * bare {@code this[offset]}, the var's own series (ADR-0006
     * §2.8). Offset-less {@code this} and dotted {@code this.x} get targeted
     * errors mirroring the engine's.
     */
    public List<String> validateVarDefinition(String value, ValidationContext context) {
        List<String> errors = new ArrayList<>();
        if (value == null || value.trim().isEmpty()) {
            errors.add("Expression is empty");
            return errors;
        }
        if (context == null) {
            context = ValidationContext.empty();
        }
        String trimmed = value.trim();
        try {
            Tokenizer tokenizer = new Tokenizer(trimmed);
            Parser parser = new Parser(tokenizer, context);
            parser.allowBareThis = true;
            if (trimmed.startsWith("{")) {
                parser.parseProgram(errors);
            } else {
                parser.parseExpression(errors);
            }
            if (errors.isEmpty() && parser.current.type != TokenType.EOF) {
                errors.add("Unexpected tokens after expression: '" + parser.current.value + "'");
            }
        } catch (ParseException e) {
            errors.add(e.getMessage());
        } catch (Exception e) {
            errors.add("Failed to parse expression: " + e.getMessage());
        }
        return errors;
    }

    /**
     * Validate a [fn] definition body: an expression or a { } block whose
     * bare names resolve against the function's parameters (plus any locals
     * it assigns). 'this.' is late-bound to the calling node, so it cannot
     * be checked here and is allowed through.
     *
     * @param body   the body text as written (expression or block)
     * @param params the signature's parameter names, in order
     */
    public List<String> validateFnBody(String body, List<String> params, ValidationContext context) {
        List<String> errors = new ArrayList<>();
        if (body == null || body.trim().isEmpty()) {
            errors.add("Function body is empty");
            return errors;
        }
        if (context == null) {
            context = ValidationContext.empty();
        }
        String trimmed = body.trim();
        try {
            Tokenizer tokenizer = new Tokenizer(trimmed);
            Parser parser = new Parser(tokenizer, context);
            parser.allowLateThis = true;
            parser.programLocals = new HashSet<>();
            for (String p : params) {
                parser.programLocals.add(Name.of(p));
            }
            if (trimmed.startsWith("{")) {
                parser.parseProgram(errors);
            } else {
                parser.parseExpression(errors);
            }
            // Guard with errors.isEmpty() so a parse that stopped early (e.g. a
            // program statement with no effect) doesn't stack a trailing-token
            // error on top of the real diagnostic.
            if (errors.isEmpty() && parser.current.type != TokenType.EOF) {
                errors.add("Unexpected tokens after expression: '" + parser.current.value + "'");
            }
        } catch (ParseException e) {
            errors.add(e.getMessage());
        } catch (Exception e) {
            errors.add("Failed to parse function body: " + e.getMessage());
        }
        return errors;
    }

    /**
     * Collect the lowercased bare names of every {@code fn.*} call in a body, by
     * walking it with the expression Tokenizer and picking out {@code FN_REF}
     * tokens. Used by the {@code [fn]} recursion check.
     *
     * <p>Tokenizing rather than regex-scanning raw text makes the scan
     * case-correct ({@code fn.B} yields {@code "b"}) and immune to phantom
     * matches inside other references: {@code data.fn.a} lexes as a single
     * {@code DATA_REF} token, never an {@code FN_REF}, so it produces no edge.</p>
     */
    static List<String> collectFnCallees(String body) {
        List<String> out = new ArrayList<>();
        if (body == null) {
            return out;
        }
        try {
            Tokenizer tokenizer = new Tokenizer(body);
            for (Token tok = tokenizer.nextToken(); tok.type != TokenType.EOF; tok = tokenizer.nextToken()) {
                if (tok.type == TokenType.FN_REF) {
                    String bare = Name.fold(tok.value.substring(3)); // strip "fn."
                    // Skip malformed dotted names (e.g. fn.a.b) and empty tails:
                    // they match no definition, so they cannot be a real edge.
                    if (!bare.isEmpty() && bare.indexOf('.') < 0) {
                        out.add(bare);
                    }
                }
            }
        } catch (ParseException e) {
            // A malformed body throws mid-scan; its own body validation reports
            // that error. Return the edges collected before the throw.
        }
        return out;
    }

    // Fast path checks using simple regex
    private static boolean isSimpleNumber(String s) {
        return NUMBER_FAST_PATTERN.matcher(s).matches();
    }

    private static boolean isSimpleDataReference(String s) {
        // Matches: data.xxx or data.xxx.yyy.zzz (dots and underscores allowed)
        // Optional square brackets at the end: data.xxx[anything]
        return DATA_REF_FAST_PATTERN.matcher(s).matches();
    }

    private static boolean isSimpleConstantReference(String s) {
        // Matches: const.xxx or const.xxx.yyy.zzz (dots and underscores allowed)
        return CONST_REF_FAST_PATTERN.matcher(s).matches();
    }

    private static boolean isSimpleNodeReference(String s) {
        // Matches: node.xxx.yyy (node.nodename.property)
        // Optional square brackets at the end: node.xxx.yyy[anything]
        return NODE_REF_FAST_PATTERN.matcher(s).matches();
    }

    private static boolean isSimpleSimReference(String s) {
        return KNOWN_SIM_VARIABLES.contains(s);
    }

    private static boolean isSimpleThisReference(String s) {
        // Matches: this.xxx (this.property)
        // Optional square brackets at the end: this.xxx[anything]
        return THIS_REF_FAST_PATTERN.matcher(s).matches();
    }

    private void validateThisReference(String thisRef, ValidationContext context, List<String> errors) {
        // Strip optional square brackets for validation
        String refWithoutBrackets = thisRef.replaceFirst("\\[.*?\\]$", "");

        // Extract the output property (everything after "this."), in any case
        String outputProperty = IniSyntax.fold(refWithoutBrackets.substring(5)); // "this.".length() == 5

        // Check if we have current node context
        if (!context.hasCurrentNode()) {
            errors.add("Cannot use 'this' reference outside of node context: '" + thisRef + "'");
            return;
        }

        // Get allowed outputs for current node type
        Set<String> allowedOutputs = context.getCurrentNodeAllowedOutputs();

        // If no schema or node type definition, we can't validate further
        if (allowedOutputs.isEmpty()) {
            // No validation possible - allow it
            return;
        }

        // Check if the output property is allowed
        if (!allowedOutputs.contains(outputProperty)) {
            String nodeType = context.getCurrentNodeType();
            errors.add("Output property '" + outputProperty + "' is not allowed for node type '" + nodeType +
                      "'. Allowed outputs: " + allowedOutputs);
        }
    }

    // ==================== Tokenizer ====================

    enum TokenType {
        NUMBER, IDENT, DATA_REF, CONST_REF, NODE_REF, THIS_REF, SIM_REF, TABLE_REF, FN_REF, VAR_REF,
        ACC_REF, RAS_REF,
        OPERATOR, LPAREN, RPAREN, LBRACE, RBRACE, SEMICOLON, COMMA, EOF
    }

    /** Fields published per account (`acc.<account>.<field>`). Mirrors the
     *  engine's ACCOUNT_SERIES_FIELDS (src/hydrology/accounts/account_manager.rs).
     *  `size`, `initial` and `debit_factor` are static (fixed at load, not
     *  per-step), but are still valid field names here. */
    private static final java.util.Set<String> ACCOUNT_FIELDS =
        java.util.Set.of("opening_balance", "closing_balance", "debits", "allocation", "allocation_pct",
                         "use", "committed", "size", "initial", "debit_factor");

    /** Fields published per account group: every account field but
     *  `debit_factor` is aggregated over the members — summed, `size` and
     *  `use` included, except `allocation_pct`, which is group allocation
     *  over group size. A group has no `debit_factor`: a sum of factors means
     *  nothing. Mirrors the engine's GROUP_SERIES_FIELDS. */
    private static final java.util.Set<String> ACCOUNT_GROUP_FIELDS =
        java.util.Set.of("opening_balance", "closing_balance", "debits", "allocation", "allocation_pct",
                         "use", "committed", "size", "initial");

    /** Fields published per resource allocation system (`ras.<name>.<field>`).
     *  Mirrors the engine's RAS_SERIES_FIELDS. */
    private static final java.util.Set<String> RAS_FIELDS =
        java.util.Set.of("fired", "pct", "amount", "undistributed");

    static class Token {
        TokenType type;
        String value;
        int position;

        Token(TokenType type, String value, int position) {
            this.type = type;
            this.value = value;
            this.position = position;
        }

        @Override
        public String toString() {
            return type + "(" + value + ")";
        }
    }

    static class Tokenizer {
        private final String input;
        private int pos = 0;

        Tokenizer(String input) {
            this.input = input;
        }

        Token nextToken() throws ParseException {
            skipWhitespace();

            if (pos >= input.length()) {
                return new Token(TokenType.EOF, "", pos);
            }

            char ch = input.charAt(pos);

            // Numbers (including decimals and scientific notation)
            if (Character.isDigit(ch) || (ch == '.' && pos + 1 < input.length() && Character.isDigit(input.charAt(pos + 1)))) {
                return readNumber();
            }

            // Identifiers and data references
            if (Character.isLetter(ch) || ch == '_') {
                return readIdentOrDataRef();
            }

            // Operators (support multi-char operators)
            if (isOperatorChar(ch)) {
                return readOperator();
            }

            // Punctuation
            if (ch == '(') {
                pos++;
                return new Token(TokenType.LPAREN, "(", pos - 1);
            }
            if (ch == ')') {
                pos++;
                return new Token(TokenType.RPAREN, ")", pos - 1);
            }
            if (ch == ',') {
                pos++;
                return new Token(TokenType.COMMA, ",", pos - 1);
            }
            if (ch == '{') {
                pos++;
                return new Token(TokenType.LBRACE, "{", pos - 1);
            }
            if (ch == '}') {
                pos++;
                return new Token(TokenType.RBRACE, "}", pos - 1);
            }
            if (ch == ';') {
                pos++;
                return new Token(TokenType.SEMICOLON, ";", pos - 1);
            }

            throw new ParseException("Unexpected character at position " + pos + ": '" + ch + "'");
        }

        private void skipWhitespace() {
            while (pos < input.length() && Character.isWhitespace(input.charAt(pos))) {
                pos++;
            }
        }

        private Token readNumber() throws ParseException {
            int start = pos;

            // Integer part
            while (pos < input.length() && Character.isDigit(input.charAt(pos))) {
                pos++;
            }

            // Decimal part
            if (pos < input.length() && input.charAt(pos) == '.') {
                pos++;
                while (pos < input.length() && Character.isDigit(input.charAt(pos))) {
                    pos++;
                }
            }

            // Scientific notation
            if (pos < input.length() && (input.charAt(pos) == 'e' || input.charAt(pos) == 'E')) {
                pos++;
                if (pos < input.length() && (input.charAt(pos) == '+' || input.charAt(pos) == '-')) {
                    pos++;
                }
                while (pos < input.length() && Character.isDigit(input.charAt(pos))) {
                    pos++;
                }
            }

            String value = input.substring(start, pos);

            // Validate it's actually a valid number
            try {
                Double.parseDouble(value);
            } catch (NumberFormatException e) {
                throw new ParseException("Invalid number format: '" + value + "'");
            }

            return new Token(TokenType.NUMBER, value, start);
        }

        private Token readIdentOrDataRef() throws ParseException {
            int start = pos;

            // Read first segment (letters, digits, underscores)
            while (pos < input.length() && (Character.isLetterOrDigit(input.charAt(pos)) || input.charAt(pos) == '_')) {
                pos++;
            }

            String firstSegment = input.substring(start, pos);
            // Namespaces and 'this' match in any case.
            String ns = IniSyntax.fold(firstSegment);

            // Check if this is a data reference (starts with "data.")
            if (ns.equals("data") && pos < input.length() && input.charAt(pos) == '.') {
                return readDottedReference(start, ns, TokenType.DATA_REF);
            }

            // Check if this is a constant reference (starts with "const.")
            if (ns.equals("const") && pos < input.length() && input.charAt(pos) == '.') {
                return readDottedReference(start, ns, TokenType.CONST_REF);
            }

            // Check if this is a node reference (starts with "node.")
            if (ns.equals("node") && pos < input.length() && input.charAt(pos) == '.') {
                return readDottedReference(start, ns, TokenType.NODE_REF);
            }

            // Check if this is an account reference (starts with "acc.")
            if (ns.equals("acc") && pos < input.length() && input.charAt(pos) == '.') {
                return readDottedReference(start, ns, TokenType.ACC_REF);
            }

            // Check if this is a RAS reference (starts with "ras.")
            if (ns.equals("ras") && pos < input.length() && input.charAt(pos) == '.') {
                return readDottedReference(start, ns, TokenType.RAS_REF);
            }

            // Check if this is a table reference (starts with "table.")
            if (ns.equals("table") && pos < input.length() && input.charAt(pos) == '.') {
                return readDottedReference(start, ns, TokenType.TABLE_REF);
            }

            // Check if this is a user-defined function reference (starts with "fn.")
            if (ns.equals("fn") && pos < input.length() && input.charAt(pos) == '.') {
                return readDottedReference(start, ns, TokenType.FN_REF);
            }

            // Check if this is a var reference (starts with "var.") - a series
            // written by a [var.*] block; supports the offset bracket syntax.
            if (ns.equals("var") && pos < input.length() && input.charAt(pos) == '.') {
                return readDottedReference(start, ns, TokenType.VAR_REF);
            }

            // Check if this is a sim reference (starts with "sim.")
            if (ns.equals("sim") && pos < input.length() && input.charAt(pos) == '.') {
                return readSimReference(start);
            }

            // Check if this is a 'this' reference (starts with "this.")
            if (ns.equals("this") && pos < input.length() && input.charAt(pos) == '.') {
                return readThisReference(start);
            }

            // Bare 'this' — a var definition's self-reference (its own series,
            // with an optional offset bracket). Validity is context-checked in
            // validateThisRef; tokenizing it here keeps the error targeted
            // instead of falling through to "unknown identifier".
            if (ns.equals("this")) {
                return readBareThisReference(start);
            }

            // nan and inf are numbers
            if (ExpressionLanguage.numberWord(firstSegment) != null) {
                return new Token(TokenType.NUMBER, firstSegment, start);
            }

            // Regular identifier (function name or variable)
            return new Token(TokenType.IDENT, firstSegment, start);
        }

        // Extract the common dotted reference reading logic
        private Token readDottedReference(int start, String prefix, TokenType tokenType) throws ParseException {
            StringBuilder sb = new StringBuilder(prefix);

            while (pos < input.length() && input.charAt(pos) == '.') {
                sb.append('.');
                pos++;

                // Check for consecutive dots or trailing dot
                if (pos >= input.length() || !Character.isLetterOrDigit(input.charAt(pos)) && input.charAt(pos) != '_') {
                    break; // Will be caught as malformed
                }

                int segStart = pos;
                while (pos < input.length() && (Character.isLetterOrDigit(input.charAt(pos)) || input.charAt(pos) == '_')) {
                    pos++;
                }
                sb.append(input, segStart, pos);
            }

            // Check for optional square brackets (data, node, var, account and RAS references)
            if ((tokenType == TokenType.DATA_REF || tokenType == TokenType.NODE_REF || tokenType == TokenType.VAR_REF
                    || tokenType == TokenType.ACC_REF || tokenType == TokenType.RAS_REF) &&
                pos < input.length() && input.charAt(pos) == '[') {
                int bracketStart = pos;
                pos++; // consume '['

                // Find matching closing bracket
                while (pos < input.length() && input.charAt(pos) != ']') {
                    pos++;
                }

                if (pos < input.length() && input.charAt(pos) == ']') {
                    pos++; // consume ']'
                    sb.append(input, bracketStart, pos);
                } else {
                    // No closing bracket: the scan consumed the rest of the input, so
                    // "caught as error later" never happened - the next token was EOF
                    // and expressions like data.rain[unclosed validated clean.
                    throw new ParseException(
                        "Unterminated '[' in reference at position " + bracketStart);
                }
            }

            return new Token(tokenType, sb.toString(), start);
        }

        // Read a sim reference (sim.year, sim.month, etc.)
        private Token readSimReference(int start) {
            StringBuilder sb = new StringBuilder("sim");

            // Consume the dot
            sb.append('.');
            pos++;

            // Read the variable name
            while (pos < input.length() && (Character.isLetterOrDigit(input.charAt(pos)) || input.charAt(pos) == '_')) {
                sb.append(input.charAt(pos));
                pos++;
            }

            return new Token(TokenType.SIM_REF, sb.toString(), start);
        }

        // Read a 'this' reference (this.dsflow, this.volume, etc.)
        private Token readBareThisReference(int start) {
            StringBuilder sb = new StringBuilder("this");
            if (pos < input.length() && input.charAt(pos) == '[') {
                int bracketStart = pos;
                pos++;
                while (pos < input.length() && input.charAt(pos) != ']') {
                    pos++;
                }
                if (pos < input.length() && input.charAt(pos) == ']') {
                    pos++;
                    sb.append(input, bracketStart, pos);
                }
            }
            return new Token(TokenType.THIS_REF, sb.toString(), start);
        }

        private Token readThisReference(int start) {
            StringBuilder sb = new StringBuilder("this");

            // Consume the dot
            sb.append('.');
            pos++;

            // Read the property name
            while (pos < input.length() && (Character.isLetterOrDigit(input.charAt(pos)) || input.charAt(pos) == '_')) {
                sb.append(input.charAt(pos));
                pos++;
            }

            // Check for optional square brackets
            if (pos < input.length() && input.charAt(pos) == '[') {
                int bracketStart = pos;
                pos++; // consume '['

                // Find matching closing bracket
                while (pos < input.length() && input.charAt(pos) != ']') {
                    pos++;
                }

                if (pos < input.length() && input.charAt(pos) == ']') {
                    pos++; // consume ']'
                    sb.append(input, bracketStart, pos);
                }
            }

            return new Token(TokenType.THIS_REF, sb.toString(), start);
        }

        private boolean isOperatorChar(char ch) {
            return "+-*/%^<>=!&|".indexOf(ch) >= 0;
        }

        private Token readOperator() {
            int start = pos;
            char ch = input.charAt(pos);
            pos++;

            // Check for two-character operators
            if (pos < input.length()) {
                char next = input.charAt(pos);
                String twoChar = "" + ch + next;

                // Valid two-char operators: ==, !=, <=, >=, &&, ||, **
                if (twoChar.equals("==") || twoChar.equals("!=") ||
                    twoChar.equals("<=") || twoChar.equals(">=") ||
                    twoChar.equals("&&") || twoChar.equals("||") ||
                    twoChar.equals("**")) {
                    pos++;
                    return new Token(TokenType.OPERATOR, twoChar, start);
                }
            }

            return new Token(TokenType.OPERATOR, String.valueOf(ch), start);
        }
    }

    // ==================== Parser ====================

    static class Parser {
        private final Tokenizer tokenizer;
        private final ValidationContext context;
        Token current;
        /** How many tokens consumed so far read the model, so are not known when it loads. */
        private int tokensReadingTheModel;
        /** The locals whose latest value reads the model. */
        private final Set<Name> localsReadingTheModel = new HashSet<>();
        private final List<Token> lookaheadBuffer = new ArrayList<>();

        /** Non-null while validating a program block or fn body: the bare
         *  local/parameter names (lowercased) assigned so far. Bare
         *  identifiers resolve against this set instead of erroring. */
        Set<Name> programLocals;

        /** True when validating a [fn] body: 'this.' is late-bound to the
         *  calling node, so context checks are suppressed. */
        boolean allowLateThis;
        /** Set for [var.*] definition values: bare `this[offset]` is the
         *  var's own series (dotted this.x is then rejected). */
        boolean allowBareThis;

        Parser(Tokenizer tokenizer, ValidationContext context) throws ParseException {
            this.tokenizer = tokenizer;
            this.context = context;
            this.current = tokenizer.nextToken();
        }

        private void advance() throws ParseException {
            if (!mayBeKnownAtLoad(current)) {
                tokensReadingTheModel++;
            }
            if (!lookaheadBuffer.isEmpty()) {
                current = lookaheadBuffer.remove(0);
            } else {
                current = tokenizer.nextToken();
            }
        }

        /**
         * Whether this token can stand in an argument that the engine works out when the model
         * loads. A table lookup, an fn call or a parameter may or may not, so the engine is left to
         * report it.
         */
        private boolean mayBeKnownAtLoad(Token token) {
            return switch (token.type) {
                case NUMBER, OPERATOR, LPAREN, RPAREN, COMMA, TABLE_REF, FN_REF -> true;
                case IDENT -> {
                    String name = Name.fold(token.value);
                    yield ExpressionLanguage.isPureFunction(name) || ExpressionLanguage.reservedTier(name) == null
                            && !localsReadingTheModel.contains(Name.of(name));
                }
                default -> false;
            };
        }

        /** One-token lookahead (statement-shape decisions: 'name =', 'assert('). */
        private Token peek() throws ParseException {
            return peekAt(0);
        }

        /** N-token lookahead; peekAt(0) is the token after `current`. Only
         *  the signed-literal check needs depth 1. */
        private Token peekAt(int i) throws ParseException {
            while (lookaheadBuffer.size() <= i) {
                lookaheadBuffer.add(tokenizer.nextToken());
            }
            return lookaheadBuffer.get(i);
        }

        private void expect(TokenType type, List<String> errors) throws ParseException {
            if (current.type != type) {
                throw new ParseException("Expected " + type + " but got " + current.type + " ('" + current.value + "')");
            }
            advance();
        }

        private static final String NO_RESULT_MSG =
            "Program has no result value: the final line must be a bare expression without ';' (its value is the block's value)";

        // Program := '{' Statement* ResultExpression '}'
        // Statement := IDENT '=' Expression ';' | 'assert' '(' Expression ')' ';'
        void parseProgram(List<String> errors) throws ParseException {
            if (current.type != TokenType.LBRACE) {
                errors.add("A program block must start with '{'");
                return;
            }
            advance();
            if (programLocals == null) {
                programLocals = new HashSet<>();
            }

            while (true) {
                if (current.type == TokenType.EOF) {
                    errors.add("Unclosed program block: missing '}'");
                    return;
                }
                if (current.type == TokenType.RBRACE) {
                    // '}' with no bare final expression (empty block, or the
                    // last statement was terminated/an assignment/an assert).
                    errors.add(NO_RESULT_MSG);
                    advance();
                    return;
                }

                // assert(cond); - statement form only
                if (current.type == TokenType.IDENT && current.value.equalsIgnoreCase("assert")
                        && peek().type == TokenType.LPAREN) {
                    advance(); // assert
                    advance(); // (
                    parseExpression(errors);
                    if (current.type != TokenType.RPAREN) {
                        errors.add("Expected ')' after assert condition");
                        return;
                    }
                    advance();
                    if (!consumeStatementTerminator(errors, "assert(...)")) {
                        return;
                    }
                    continue;
                }

                // name = expression; - local assignment (bare names only). nan and inf
                // are numbers, and the guard below reports them as reserved.
                if ((current.type == TokenType.IDENT || ExpressionLanguage.numberWord(current.value) != null)
                        && peek().type == TokenType.OPERATOR
                        && peek().value.equals("=")) {
                    String name = current.value;
                    String lower = Name.fold(name);
                    // The language owns the bare names: a local may not shadow ANY
                    // reserved tier — builtin, stateful builtin, or keyword. Name
                    // the tier exactly as the engine's local-assignment guard does
                    // (src/functions/parser.rs, reserved_name_kind).
                    String tier = ExpressionLanguage.reservedTier(lower);
                    if (tier != null) {
                        errors.add("Cannot use " + tier + " name '" + lower + "' as a local variable");
                    }
                    advance(); // name
                    advance(); // =
                    int before = tokensReadingTheModel;
                    parseExpression(errors);
                    programLocals.add(Name.of(name));
                    if (tokensReadingTheModel == before) {
                        localsReadingTheModel.remove(Name.of(name));
                    } else {
                        localsReadingTheModel.add(Name.of(name));
                    }
                    if (!consumeStatementTerminator(errors, "assignment to '" + name + "'")) {
                        return;
                    }
                    continue;
                }

                // dotted = ... - assigning to a model reference
                if (isReferenceToken(current.type) && peek().type == TokenType.OPERATOR
                        && peek().value.equals("=")) {
                    errors.add("Cannot assign to '" + current.value
                            + "': dotted names are model references; local variables are bare names");
                    advance();
                    advance();
                    parseExpression(errors);
                    if (!consumeStatementTerminator(errors, "assignment")) {
                        return;
                    }
                    continue;
                }

                // Otherwise: the final (result) expression, which must be bare.
                parseExpression(errors);
                if (current.type == TokenType.RBRACE) {
                    advance();
                    return; // the block's value
                }
                if (current.type == TokenType.SEMICOLON) {
                    advance();
                    if (current.type == TokenType.RBRACE) {
                        errors.add(NO_RESULT_MSG);
                        advance();
                        return;
                    }
                    errors.add("Statement has no effect: expected 'name = expression;', 'assert(...);', or the final result expression (no ';')");
                    // Callers guard their trailing-token check with errors.isEmpty(),
                    // so leaving tokens unconsumed here cannot stack a second error.
                    return;
                }
                if (current.type == TokenType.EOF) {
                    // Block ended mid-result-expression: the common typo is a
                    // missing closing brace, so say that, not "unexpected ''".
                    errors.add("Unclosed program block: missing '}'");
                    return;
                }
                errors.add("Unexpected token in program: '" + current.value + "'");
                return;
            }
        }

        /** After a statement: ';' continues; '}' means the modeller terminated
         *  the final line (the no-result error); anything else is malformed. */
        private boolean consumeStatementTerminator(List<String> errors, String what) throws ParseException {
            if (current.type == TokenType.SEMICOLON) {
                advance();
                return true;
            }
            if (current.type == TokenType.RBRACE) {
                errors.add(NO_RESULT_MSG);
                advance();
                return false;
            }
            errors.add("Expected ';' after " + what);
            return false;
        }

        private static boolean isReferenceToken(TokenType t) {
            return t == TokenType.DATA_REF || t == TokenType.CONST_REF || t == TokenType.NODE_REF
                    || t == TokenType.THIS_REF || t == TokenType.SIM_REF || t == TokenType.VAR_REF
                    || t == TokenType.ACC_REF || t == TokenType.RAS_REF
                    || t == TokenType.TABLE_REF || t == TokenType.FN_REF;
        }

        // Expression := OrExpression
        void parseExpression(List<String> errors) throws ParseException {
            parseOrExpression(errors);
        }

        // OrExpression := AndExpression ( '||' AndExpression )*
        private void parseOrExpression(List<String> errors) throws ParseException {
            parseAndExpression(errors);

            while (current.type == TokenType.OPERATOR &&
                   (current.value.equals("||") || current.value.equals("|"))) {

                // Logical OR is '||'; single '|' is invalid syntax
                if (current.value.equals("|")) {
                    errors.add("Invalid operator '|' - use '||' for logical OR");
                }

                advance();
                parseAndExpression(errors);
            }
        }

        // AndExpression := ComparisonExpression ( '&&' ComparisonExpression )*
        private void parseAndExpression(List<String> errors) throws ParseException {
            parseComparisonExpression(errors);

            while (current.type == TokenType.OPERATOR &&
                   (current.value.equals("&&") || current.value.equals("&"))) {

                // Logical AND is '&&'; single '&' is invalid syntax
                if (current.value.equals("&")) {
                    errors.add("Invalid operator '&' - use '&&' for logical AND");
                }

                advance();
                parseComparisonExpression(errors);
            }
        }

        // ComparisonExpression := AdditiveExpression ( ('==' | '!=' | '<' | '<=' | '>' | '>=') AdditiveExpression )*
        private void parseComparisonExpression(List<String> errors) throws ParseException {
            parseAdditiveExpression(errors);

            while (current.type == TokenType.OPERATOR &&
                   isComparisonOp(current.value)) {

                // Check for single = (common mistake)
                if (current.value.equals("=")) {
                    errors.add("Invalid operator '=' - use '==' for equality comparison");
                    advance();
                    parseAdditiveExpression(errors);
                    continue;
                }

                advance();
                parseAdditiveExpression(errors);
            }
        }

        private boolean isComparisonOp(String op) {
            return op.equals("==") || op.equals("!=") || op.equals("<") ||
                   op.equals("<=") || op.equals(">") || op.equals(">=") || op.equals("=");
        }

        // AdditiveExpression := MultiplicativeExpression ( ('+' | '-') MultiplicativeExpression )*
        private void parseAdditiveExpression(List<String> errors) throws ParseException {
            parseMultiplicativeExpression(errors);

            while (current.type == TokenType.OPERATOR &&
                   (current.value.equals("+") || current.value.equals("-"))) {
                advance();
                parseMultiplicativeExpression(errors);
            }
        }

        // MultiplicativeExpression := PowerExpression ( ('*' | '/' | '%') PowerExpression )*
        private void parseMultiplicativeExpression(List<String> errors) throws ParseException {
            parsePowerExpression(errors);

            while (current.type == TokenType.OPERATOR &&
                   (current.value.equals("*") || current.value.equals("/") || current.value.equals("%"))) {

                // Division by a zero constant is intentionally not flagged: writing "x / 0" to
                // manufacture a NaN (e.g. to mark values for omission in later statistical analysis)
                // is a legitimate modelling idiom, not a mistake.
                advance();

                parsePowerExpression(errors);
            }
        }

        // PowerExpression := UnaryExpression ( ('^' | '**') UnaryExpression )*
        private void parsePowerExpression(List<String> errors) throws ParseException {
            parseUnaryExpression(errors);

            while (current.type == TokenType.OPERATOR &&
                   (current.value.equals("^") || current.value.equals("**"))) {
                advance();
                parseUnaryExpression(errors);
            }
        }

        // UnaryExpression := ('+' | '-' | '!')? PrimaryExpression
        private void parseUnaryExpression(List<String> errors) throws ParseException {
            if (current.type == TokenType.OPERATOR &&
                (current.value.equals("+") || current.value.equals("-") || current.value.equals("!"))) {
                advance();
            }
            parsePrimaryExpression(errors);
        }

        // PrimaryExpression := Number | DataRef | ConstRef | NodeRef | FunctionCall | '(' Expression ')'
        private void parsePrimaryExpression(List<String> errors) throws ParseException {
            if (current.type == TokenType.NUMBER) {
                advance();
            } else if (current.type == TokenType.DATA_REF) {
                validateDataReference(current.value, errors);
                advance();
            } else if (current.type == TokenType.CONST_REF) {
                validateConstantReference(current.value, errors);
                advance();
            } else if (current.type == TokenType.NODE_REF) {
                validateNodeReference(current.value, errors);
                advance();
            } else if (current.type == TokenType.SIM_REF) {
                validateSimReference(current.value, errors);
                advance();
            } else if (current.type == TokenType.THIS_REF) {
                validateThisRef(current.value, errors);
                advance();
            } else if (current.type == TokenType.TABLE_REF) {
                // Table lookup call: table.<name>(args)
                parseTableCall(errors);
            } else if (current.type == TokenType.FN_REF) {
                // User-defined function call: fn.<name>(args)
                parseFnCall(errors);
            } else if (current.type == TokenType.VAR_REF) {
                validateVarReference(current.value, errors);
                advance();
            } else if (current.type == TokenType.ACC_REF) {
                validateAccReference(current.value, errors);
                advance();
            } else if (current.type == TokenType.RAS_REF) {
                validateRasReference(current.value, errors);
                advance();
            } else if (current.type == TokenType.IDENT) {
                // Function call - or, inside a program/fn body, a bare local
                if (peek().type == TokenType.LPAREN) {
                    parseFunctionCall(errors);
                } else if (programLocals != null) {
                    if (!programLocals.contains(Name.of(current.value))) {
                        errors.add("Local variable '" + current.value
                                + "' is used before it is assigned (locals must be assigned above their first use; model references need a namespace prefix like data. or node.)");
                    }
                    advance();
                } else {
                    // Plain-expression context: a bare identifier can only be a
                    // (mis)spelled function call.
                    parseFunctionCall(errors);
                }
            } else if (current.type == TokenType.LPAREN) {
                advance();
                parseExpression(errors);
                expect(TokenType.RPAREN, errors);
            } else {
                throw new ParseException("Expected number, data reference, constant reference, node reference, this reference, sim reference, table lookup, function, or '(' but got " + current.type);
            }
        }

        // TableCall := TABLE_REF '(' ArgumentList ')'
        private void parseTableCall(List<String> errors) throws ParseException {
            String tableRef = current.value; // e.g. "table.rating"

            // Malformed reference checks BEFORE advancing - advance() can throw
            // on the character that made the reference malformed (e.g. the second
            // dot of "table..rating"), and the specific message must land first.
            // A null tableName suppresses the existence/arity checks below.
            String tableName = null;
            if (tableRef.contains("..")) {
                errors.add("Malformed table reference: '" + tableRef + "' (consecutive dots)");
            } else if (tableRef.endsWith(".")) {
                errors.add("Incomplete table reference: '" + tableRef + "'");
            } else {
                tableName = tableRef.substring(6); // "table.".length() == 6
                if (tableName.contains(".")) {
                    errors.add("Invalid table reference: '" + tableRef + "' (table names cannot contain dots)");
                    tableName = null;
                }
            }
            advance();

            // A table reference is only meaningful as a call - a bare reference
            // has no value (the engine rejects it at model load too).
            if (current.type != TokenType.LPAREN) {
                errors.add("Table reference '" + tableRef + "' must be called with arguments, e.g. "
                        + tableRef + "(x)");
                return;
            }
            advance(); // consume '('

            int argCount = 0;
            if (current.type != TokenType.RPAREN) {
                argCount = parseArgumentList(null, errors);
            }
            expect(TokenType.RPAREN, errors);

            // Validate existence and arity against the model when available
            if (tableName != null && context.getModel() != null) {
                INIModelParser.Section tableSection =
                        context.getModel().getSections().get("table." + tableName);
                if (tableSection == null) {
                    errors.add("Unknown table: '" + tableRef + "' (no [table." + Name.fold(tableName)
                            + "] section is defined)");
                } else {
                    int expectedArgs = tableArity(tableSection);
                    if (argCount != expectedArgs) {
                        errors.add(expectedArgs == 1
                                ? "1D lookup table '" + tableRef + "' expects 1 argument, but got " + argCount
                                : "2D lookup table '" + tableRef + "' expects 2 arguments (column key, row key), but got " + argCount);
                    }
                }
            }
        }

        /**
         * Argument count implied by a [table.*] section: n_cols > 2 means a 2D
         * table (column key + row key), otherwise 1D. Mirrors the engine's rule.
         */
        private int tableArity(INIModelParser.Section tableSection) {
            INIModelParser.Property nCols = tableSection.getProperties().get("n_cols");
            if (nCols != null) {
                try {
                    if (Integer.parseInt(nCols.getValue().trim()) > 2) {
                        return 2;
                    }
                } catch (NumberFormatException ignored) {
                    // Invalid n_cols is reported by the table section validator;
                    // fall through to the 1D default here.
                }
            }
            return 1;
        }

        // FnCall := FN_REF '(' ArgumentList? ')'
        private void parseFnCall(List<String> errors) throws ParseException {
            String fnRef = current.value; // e.g. "fn.net_demand"

            String fnName = null;
            if (fnRef.endsWith(".")) {
                errors.add("Incomplete function reference: '" + fnRef + "'");
            } else {
                fnName = fnRef.substring(3); // "fn.".length() == 3
                if (fnName.contains(".")) {
                    errors.add("Invalid function reference: '" + fnRef + "' (function names cannot contain dots)");
                    fnName = null;
                }
            }
            advance();

            if (current.type != TokenType.LPAREN) {
                errors.add("Function reference '" + fnRef + "' must be called with parentheses, e.g. "
                        + fnRef + "(...)");
                return;
            }
            advance(); // consume '('

            // The function may not use an argument that reads the model, so the call may
            // still come to a number.
            int before = tokensReadingTheModel;
            int argCount = 0;
            if (current.type != TokenType.RPAREN) {
                argCount = parseArgumentList(null, errors);
            }
            expect(TokenType.RPAREN, errors);
            tokensReadingTheModel = before;

            // Validate existence and arity against the shared [fn] registry.
            if (fnName != null && context.getModel() != null) {
                Integer expectedArgs = context.getFnRegistry().arity(fnName);
                if (expectedArgs == null) {
                    errors.add("Unknown function '" + fnRef + "' (no matching definition in the [fn] section)");
                } else if (argCount != expectedArgs) {
                    errors.add("Function '" + fnRef + "' expects " + expectedArgs
                            + " argument" + (expectedArgs == 1 ? "" : "s") + ", but got " + argCount);
                }
            }
        }

        // An account reference is a plain series reference:
        // acc.<account or group>.<field>, optionally with the offset bracket
        // syntax. The name may be an account or an account group (the acc.
        // namespace is flat), so the field set accepted is the union; the
        // engine resolves which it is at load. Forward offsets are rejected
        // (account state is computed during the run).
        private void validateAccReference(String accRef, List<String> errors) {
            String refWithoutBrackets = accRef.replaceFirst("\\[.*?\\]$", "");

            if (refWithoutBrackets.endsWith(".")) {
                errors.add("Malformed account reference: '" + accRef + "' (trailing dot)");
                return;
            }
            String[] segments = refWithoutBrackets.split("\\.");
            if (segments.length != 3) {
                errors.add("Invalid account reference: '" + accRef
                        + "' (expected acc.<account or group>.<field>, e.g. acc.smith.opening_balance)");
                return;
            }
            // A name that matches an [acc.<name>] section header is a group, so
            // the aggregate field set applies; anything else is an account name.
            boolean isGroup = context.getModel() != null
                    && context.getModel().getSections().contains("acc." + segments[1]);
            java.util.Set<String> allowed = isGroup ? ACCOUNT_GROUP_FIELDS : ACCOUNT_FIELDS;

            if (!allowed.contains(Name.fold(segments[2]))) {
                java.util.List<String> known = new java.util.ArrayList<>(allowed);
                java.util.Collections.sort(known);
                errors.add("Unknown field for " + (isGroup ? "account group" : "account") + ": '"
                        + accRef + "' (expected one of: " + String.join(", ", known) + ")");
                return;
            }
            rejectForwardOffset(accRef, errors);
        }

        // A RAS reference is a plain series reference: ras.<name>.<field>.
        private void validateRasReference(String rasRef, List<String> errors) {
            String refWithoutBrackets = rasRef.replaceFirst("\\[.*?\\]$", "");

            if (refWithoutBrackets.endsWith(".")) {
                errors.add("Malformed RAS reference: '" + rasRef + "' (trailing dot)");
                return;
            }
            String[] segments = refWithoutBrackets.split("\\.");
            if (segments.length != 3) {
                errors.add("Invalid RAS reference: '" + rasRef
                        + "' (expected ras.<name>.<field>, e.g. ras.gs_rollover.fired)");
                return;
            }
            if (!RAS_FIELDS.contains(Name.fold(segments[2]))) {
                java.util.List<String> known = new java.util.ArrayList<>(RAS_FIELDS);
                java.util.Collections.sort(known);
                errors.add("Unknown RAS field: '" + rasRef + "' (expected one of: "
                        + String.join(", ", known) + ")");
                return;
            }
            rejectForwardOffset(rasRef, errors);
        }

        // Computed series have no future values, so a positive offset is an error.
        private void rejectForwardOffset(String ref, List<String> errors) {
            int bracket = ref.indexOf('[');
            if (bracket < 0) {
                return;
            }
            String inside = ref.substring(bracket + 1, ref.length() - 1).trim();
            int comma = inside.indexOf(',');
            String offsetPart = (comma >= 0 ? inside.substring(0, comma) : inside).trim();
            try {
                if (Integer.parseInt(offsetPart) > 0) {
                    errors.add("Forward lookup not supported for computed series: '" + ref + "'");
                }
            } catch (NumberFormatException ignored) {
                // Non-integer offsets are caught by the engine's offset grammar.
            }
        }

        // A var reference is a plain series reference: var.<block>.<key>,
        // optionally with the offset bracket syntax. Forward offsets are
        // rejected (var values are computed during the run).
        private void validateVarReference(String varRef, List<String> errors) {
            String refWithoutBrackets = varRef.replaceFirst("\\[.*?\\]$", "");

            if (refWithoutBrackets.endsWith(".")) {
                errors.add("Malformed var reference: '" + varRef + "' (trailing dot)");
                return;
            }
            String[] segments = refWithoutBrackets.split("\\.");
            if (segments.length != 3) {
                errors.add("Invalid var reference: '" + varRef
                        + "' (expected var.<block>.<name>, e.g. var.accounting.headroom)");
                return;
            }

            // Forward offsets: computed series have no future values.
            int bracket = varRef.indexOf('[');
            if (bracket >= 0) {
                String inside = varRef.substring(bracket + 1, varRef.length() - 1).trim();
                int comma = inside.indexOf(',');
                String offsetPart = (comma >= 0 ? inside.substring(0, comma) : inside).trim();
                try {
                    if (Integer.parseInt(offsetPart) > 0) {
                        errors.add("Forward lookup not supported for computed series: '" + varRef + "'");
                    }
                } catch (NumberFormatException ignored) {
                    // Non-integer offsets are caught by the engine's offset grammar.
                }
            }

            // Validate against the model when available: the block section and key.
            // Shared with the [outputs] path (ValidationUtils.checkVarReference):
            // case-insensitive on block and key, and the 'phase' key is excluded.
            if (context.getModel() != null) {
                String sectionName = "var." + Name.fold(segments[1]);
                switch (ValidationUtils.checkVarReference(segments[1], segments[2], context.getModel())) {
                    case UNKNOWN_BLOCK -> errors.add("Unknown var block: '" + varRef
                            + "' (no [" + sectionName + "] section is defined)");
                    case UNKNOWN_KEY -> errors.add("Unknown var: '" + varRef
                            + "' (no '" + segments[2] + "' in [" + sectionName + "])");
                    case OK -> { /* resolved */ }
                }
            }
        }

        // FunctionCall := IDENT '(' ArgumentList? ')'
        private void parseFunctionCall(List<String> errors) throws ParseException {
            String funcName = Name.fold(current.value);

            // assert is a statement, not a function - it only appears at
            // statement position inside a { } block.
            if (funcName.equals("assert")) {
                errors.add("'assert' is a statement, not a function: write it as its own line inside a { } block, e.g. assert(x > 0);");
            } else if (!KNOWN_FUNCTIONS.containsKey(funcName)) {
                errors.add("Unknown function: '" + funcName + "'" + suggestFunction(funcName));
            }

            advance();
            expect(TokenType.LPAREN, errors);

            List<ConstantArg> argLiterals = new ArrayList<>();
            int argCount = 0;
            if (current.type != TokenType.RPAREN) {
                argCount = parseArgumentList(argLiterals, errors);
            }

            expect(TokenType.RPAREN, errors);

            // Validate argument count (negative = variadic with minimum of -value)
            if (KNOWN_FUNCTIONS.containsKey(funcName)) {
                int expectedCount = KNOWN_FUNCTIONS.get(funcName);
                if (expectedCount >= 0 && argCount != expectedCount) {
                    errors.add("Function '" + funcName + "' expects " + expectedCount +
                               " argument" + (expectedCount == 1 ? "" : "s") + ", but got " + argCount);
                } else if (expectedCount < 0 && argCount < -expectedCount) {
                    int minimum = -expectedCount;
                    errors.add("Function '" + funcName + "' expects at least " + minimum +
                               " argument" + (minimum == 1 ? "" : "s") + ", but got " + argCount);
                }
            }

            // moving_*(x, n, default): the window (arg 2) and default (arg 3) must
            // be known at load — the engine sizes and pre-fills the window state
            // at model load. The window must be a positive
            // integer. *_since functions carry no such constraint.
            if (ExpressionLanguage.isMovingWindowFunction(funcName) && argCount == 3) {
                Double window = argLiterals.get(1).value();
                if (!argLiterals.get(1).isConstant()) {
                    errors.add(funcName + "'s window (2nd argument) must be known when the model loads,"
                            + " so it cannot read const.*, data or results");
                } else if (window != null && !isPositiveInteger(window)) {
                    errors.add(funcName + "'s window (2nd argument) must be a positive integer, but got "
                            + trimNumber(window));
                }
                if (!argLiterals.get(2).isConstant()) {
                    errors.add(funcName + "'s default (3rd argument) must be known when the model loads,"
                            + " so it cannot read const.*, data or results");
                }
            }

            // moving_*_years(x, n, wy_month): argument order mirrors
            // moving_*(x, n, default) — the window length is always the 2nd
            // argument. n must be a positive integer and wy_month an integer
            // in [1, 12], both known at load. Mirrors the
            // engine's lower_stateful_call validation.
            if (ExpressionLanguage.isAnnualWindowFunction(funcName) && argCount == 3) {
                Double nYears = argLiterals.get(1).value();
                if (!argLiterals.get(1).isConstant()) {
                    errors.add(funcName + "'s window length (2nd argument) must be known when the model loads,"
                            + " so it cannot read const.*, data or results");
                } else if (nYears != null && !isPositiveInteger(nYears)) {
                    errors.add(funcName + "'s window length (2nd argument) must be a positive"
                            + " integer, but got " + trimNumber(nYears));
                }
                Double wyMonth = argLiterals.get(2).value();
                if (!argLiterals.get(2).isConstant()) {
                    errors.add(funcName + "'s water year month (3rd argument) must be known when the model loads,"
                            + " so it cannot read const.*, data or results");
                } else if (wyMonth != null && (wyMonth != Math.floor(wyMonth) || wyMonth < 1 || wyMonth > 12)) {
                    errors.add(funcName + "'s water year month (3rd argument) must be an"
                            + " integer between 1 and 12, but got " + trimNumber(wyMonth));
                }
            }

            // moving_*_months / moving_*_days (x, n): n must be a positive
            // integer known at load — same rule as n_years above, minus
            // the wy_month check (no anchor for these two families).
            if (ExpressionLanguage.isPeriodicWindowFunction(funcName) && argCount == 2) {
                Double n = argLiterals.get(1).value();
                if (!argLiterals.get(1).isConstant()) {
                    errors.add(funcName + "'s window length (2nd argument) must be known when the model loads,"
                            + " so it cannot read const.*, data or results");
                } else if (n != null && !isPositiveInteger(n)) {
                    errors.add(funcName + "'s window length (2nd argument) must be a positive"
                            + " integer, but got " + trimNumber(n));
                }
            }
        }

        /** As the engine's window check, which also refuses nan and inf. */
        private static boolean isPositiveInteger(double v) {
            return v >= 1 && v == Math.floor(v) && !Double.isInfinite(v);
        }

        /** Render a literal argument value without a needless trailing ".0". */
        private static String trimNumber(double v) {
            if (v == Math.floor(v) && !Double.isInfinite(v)) {
                return Long.toString((long) v);
            }
            return Double.toString(v);
        }

        // ArgumentList := Expression ( ',' Expression )*
        //
        // When outLiterals is non-null it is filled with one entry per argument.
        // A fresh list is captured per call site, so nested calls don't clobber it.
        private int parseArgumentList(List<ConstantArg> outLiterals, List<String> errors) throws ParseException {
            int count = 1;
            parseArgument(outLiterals, errors);
            while (current.type == TokenType.COMMA) {
                advance();
                parseArgument(outLiterals, errors);
                count++;
            }

            return count;
        }

        /**
         * What the engine knows of an argument when the model loads. It is constant if the
         * linter sees nothing in it that reads the model. The value is given only for a bare literal; the
         * linter does no arithmetic, so otherwise it is null and the engine checks it.
         */
        private record ConstantArg(boolean isConstant, Double value) {}

        private void parseArgument(List<ConstantArg> outLiterals, List<String> errors) throws ParseException {
            Double value = outLiterals != null ? bareLiteralValue() : null;
            int before = tokensReadingTheModel;
            parseExpression(errors);
            if (outLiterals != null) {
                outLiterals.add(new ConstantArg(tokensReadingTheModel == before, value));
            }
        }

        /**
         * If the current token starts a (possibly signed) numeric literal
         * argument — an optional leading '+'/'-' then a single NUMBER token
         * immediately at the argument boundary (',' or ')') — return its
         * value; otherwise null. The engine folds unary +/- over a numeric
         * literal at parse (parser.rs, July 2026), so a signed literal IS a
         * load-time Constant and a moving_* default of -1 is legal.
         */
        private Double bareLiteralValue() throws ParseException {
            double sign = 1.0;
            int offset = 0;
            if (current.type == TokenType.OPERATOR
                    && (current.value.equals("-") || current.value.equals("+"))) {
                // Peek only reaches one token ahead, so a signed literal is
                // judged when the sign token is current and the NUMBER next.
                if (peek().type != TokenType.NUMBER) {
                    return null;
                }
                sign = current.value.equals("-") ? -1.0 : 1.0;
                offset = 1;
            }
            Token numberToken = offset == 0 ? current : peek();
            if (numberToken.type != TokenType.NUMBER) {
                return null;
            }
            // The literal must be the WHOLE argument: the token after the
            // number is the argument boundary (',' or ')'). For a signed
            // literal that's two tokens ahead of `current`.
            TokenType next = peekAt(offset).type;
            if (next == TokenType.COMMA || next == TokenType.RPAREN) {
                ExpressionLanguage.NumberWord word = ExpressionLanguage.numberWord(numberToken.value);
                if (word != null) {
                    return sign * word.value();
                }
                try {
                    return sign * Double.parseDouble(numberToken.value);
                } catch (NumberFormatException ignored) {
                    return null;
                }
            }
            return null;
        }

        private void validateDataReference(String dataRef, List<String> errors) {
            // Strip optional square brackets for validation
            String refWithoutBrackets = dataRef.replaceFirst("\\[.*?\\]$", "");

            // Check for malformed data references
            if (refWithoutBrackets.contains("..")) {
                errors.add("Malformed data reference: '" + dataRef + "' (consecutive dots)");
            }
            if (refWithoutBrackets.endsWith(".")) {
                errors.add("Malformed data reference: '" + dataRef + "' (trailing dot)");
            }
            if (refWithoutBrackets.equals("data") || refWithoutBrackets.equals("data.")) {
                errors.add("Incomplete data reference: '" + dataRef + "'");
            }
        }

        private void validateConstantReference(String constRef, List<String> errors) {
            // Check for malformed constant references
            if (constRef.contains("..")) {
                errors.add("Malformed constant reference: '" + constRef + "' (consecutive dots)");
            }
            if (constRef.endsWith(".")) {
                errors.add("Malformed constant reference: '" + constRef + "' (trailing dot)");
            }
            if (constRef.equals("const") || constRef.equals("const.")) {
                errors.add("Incomplete constant reference: '" + constRef + "'");
            }
        }

        private void validateNodeReference(String nodeRef, List<String> errors) {
            // Strip optional square brackets for validation
            String refWithoutBrackets = nodeRef.replaceFirst("\\[.*?\\]$", "");

            // Check for malformed node references
            if (refWithoutBrackets.contains("..")) {
                errors.add("Malformed node reference: '" + nodeRef + "' (consecutive dots)");
                return;
            }
            if (refWithoutBrackets.endsWith(".")) {
                errors.add("Malformed node reference: '" + nodeRef + "' (trailing dot)");
                return;
            }
            if (refWithoutBrackets.equals("node") || refWithoutBrackets.equals("node.")) {
                errors.add("Incomplete node reference: '" + nodeRef + "'");
                return;
            }

            // Validate against model if available
            if (context.hasModelAndSchema()) {
                String error = ValidationUtils.validateNodeReference(refWithoutBrackets, context.getModel(), context.getSchema());
                if (error != null) {
                    errors.add(error);
                }
            }
        }

        private void validateSimReference(String simRef, List<String> errors) {
            // Check if the sim reference is one of the known variables
            if (!KNOWN_SIM_VARIABLES.contains(IniSyntax.fold(simRef))) {
                errors.add("Unknown sim variable: '" + simRef + "'. Valid options are: sim.year, sim.month, sim.day, sim.day_of_year, sim.step, sim.new_day, sim.new_month, sim.new_year");
            }
        }

        private void validateThisRef(String writtenRef, List<String> errors) {
            String thisRef = IniSyntax.fold(writtenRef);
            // Strip optional square brackets for validation
            String refWithoutBrackets = thisRef.replaceFirst("\\[.*?\\]$", "");

            // Bare 'this' — the var-definition self-reference (ADR-0006
            // §2.8: the enclosing definition). Valid only in a var definition,
            // and only with an offset: the var's current value is unwritten.
            if (refWithoutBrackets.equals("this")) {
                if (allowBareThis) {
                    if (thisRef.equals("this")) {
                        errors.add("a var's self-reference reads its own history and needs an offset, "
                                + "e.g. this[-1, 0] (its current value is not written yet)");
                    }
                    return;
                }
                errors.add("Incomplete this reference: '" + thisRef + "'");
                return;
            }
            if (refWithoutBrackets.equals("this.")) {
                errors.add("Incomplete this reference: '" + thisRef + "'");
                return;
            }

            // Dotted 'this.x' inside a var definition: a var's 'this' is its
            // own series and takes no field.
            if (allowBareThis) {
                errors.add("'this' in a var definition is the var's own series and takes no field"
                        + " - write this[-1, 0]");
                return;
            }

            // Inside a [fn] body, 'this.' is late-bound to the calling node:
            // nothing can be checked until a call site exists.
            if (allowLateThis) {
                return;
            }

            // Extract the output property (everything after "this.")
            String outputProperty = refWithoutBrackets.substring(5); // "this.".length() == 5

            // Check if we have current node context
            if (!context.hasCurrentNode()) {
                errors.add("Cannot use 'this' reference outside of node context: '" + thisRef + "'");
                return;
            }

            // Get allowed outputs for current node type
            Set<String> allowedOutputs = context.getCurrentNodeAllowedOutputs();

            // If no schema or node type definition, we can't validate further
            if (allowedOutputs.isEmpty()) {
                return; // No validation possible - allow it
            }

            // Check if the output property is allowed
            if (!allowedOutputs.contains(outputProperty)) {
                String nodeType = context.getCurrentNodeType();
                errors.add("Output property '" + outputProperty + "' is not allowed for node type '" + nodeType +
                          "'. Allowed outputs: " + allowedOutputs);
            }
        }

        private String suggestFunction(String funcName) {
            // Common typos and suggestions. 'avg' and 'log' are deliberately
            // not functions - the engine's spellings are 'mean' (the specific
            // statistic, not the family) and the explicit 'ln'/'log10'.
            Map<String, String> suggestions = Map.ofEntries(
                Map.entry("maximum", "max"),
                Map.entry("minimum", "min"),
                Map.entry("average", "mean"),
                Map.entry("avg", "mean"),
                Map.entry("square_root", "sqrt"),
                Map.entry("logarithm", "ln"),
                Map.entry("log", "ln"),
                Map.entry("power", "pow"),
                // Temporal functions: 'moving' (fixed window), never 'running'
                // (cumulative-since-start, which is sum_since's job); windows
                // are step-based, not day-based.
                Map.entry("running_mean", "moving_mean"),
                Map.entry("running_sum", "moving_sum"),
                Map.entry("rolling_mean", "moving_mean"),
                Map.entry("rolling_sum", "moving_sum"),
                Map.entry("days_since", "steps_since"),
                // Infilling a missing value is 'infill'; it substitutes, so
                // no spelling promising to skip or drop the gap is offered.
                Map.entry("skip_nan", "infill"),
                Map.entry("nan_to_zero", "infill"),
                Map.entry("fillna", "infill"),
                Map.entry("coalesce", "infill"),
                // Sample-and-hold is 'latch': one short verb, no aliases.
                Map.entry("sample_hold", "latch"),
                Map.entry("sample_and_hold", "latch"),
                Map.entry("hold", "latch")
            );

            if (suggestions.containsKey(funcName)) {
                return " (did you mean '" + suggestions.get(funcName) + "'?)";
            }

            return "";
        }
    }

    // ==================== Exception ====================

    static class ParseException extends Exception {
        ParseException(String message) {
            super(message);
        }
    }
}
