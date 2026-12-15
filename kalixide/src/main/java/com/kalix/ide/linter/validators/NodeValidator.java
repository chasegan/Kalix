package com.kalix.ide.linter.validators;

import com.kalix.ide.linter.parsing.INIModelParser;
import com.kalix.ide.linter.LinterSchema;
import com.kalix.ide.linter.model.ValidationContext;
import com.kalix.ide.linter.model.ValidationResult;
import com.kalix.ide.linter.model.ValidationRule;
import com.kalix.ide.linter.schema.DataType;
import com.kalix.ide.linter.schema.NodeTypeDefinition;
import com.kalix.ide.linter.schema.ParameterDefinition;
import com.kalix.ide.linter.utils.ValidationUtils;
import com.kalix.ide.utils.Name;

import java.util.ArrayList;
import java.util.Comparator;
import java.util.List;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/**
 * Validates individual nodes including their type, required parameters, and parameter formats.
 */
public class NodeValidator implements ValidationStrategy {

    private final FunctionExpressionValidator functionValidator = new FunctionExpressionValidator();

    @Override
    public void validate(INIModelParser.ParsedModel model, LinterSchema schema, ValidationResult result, java.io.File baseDirectory) {
        for (INIModelParser.NodeSection node : model.getNodes().values()) {
            validateNode(node, model, schema, result);
        }
    }

    @Override
    public String getDescription() {
        return "Node type and parameter validation";
    }

    private void validateNode(INIModelParser.NodeSection node, INIModelParser.ParsedModel model, LinterSchema schema, ValidationResult result) {
        String nodeType = node.getNodeType();
        if (nodeType == null) {
            result.addIssue(node.getStartLine(),
                          "Node missing required 'type' parameter: " + node.getNodeName(),
                          ValidationRule.Severity.ERROR, "missing_node_type");
            return;
        }

        NodeTypeDefinition typeDef = schema.getNodeType(nodeType);
        if (typeDef == null) {
            INIModelParser.Property typeProp = node.getProperties().get("type");
            int lineNumber = typeProp != null ? typeProp.getLineNumber() : node.getStartLine();
            result.addIssue(lineNumber,
                          "Unknown node type: " + nodeType,
                          ValidationRule.Severity.ERROR, "unknown_node_type");
            return;
        }

        // Check required parameters
        for (String requiredParam : typeDef.requiredParams) {
            if (!node.getProperties().contains(requiredParam)) {
                result.addIssue(node.getStartLine(),
                              "Node '" + node.getNodeName() + "' missing required parameter: " + requiredParam,
                              ValidationRule.Severity.ERROR, "missing_required_param");
            }
        }

        for (List<String> group : typeDef.exclusiveParams) {
            validateExclusiveParams(node, group, schema, result);
        }
        for (NodeTypeDefinition.OverriddenParams overridden : typeDef.overriddenParams) {
            validateOverriddenParams(node, overridden, schema, result);
        }
        for (NodeTypeDefinition.RequiresOneOf requires : typeDef.requiresOneOf) {
            validateRequiresOneOf(node, requires, schema, result);
        }

        // Validate parameter types and formats
        for (INIModelParser.Property prop : node.getProperties().values()) {
            validateNodeProperty(node, prop, typeDef, model, schema, result);
        }
    }

    /** Report a node that gives more than one parameter of an exclusive group, on the last one given. */
    private void validateExclusiveParams(INIModelParser.NodeSection node, List<String> group,
                                         LinterSchema schema, ValidationResult result) {
        ValidationRule rule = schema.getValidationRule("exclusive_params");
        if (rule != null && !rule.isEnabled()) {
            return;
        }
        List<INIModelParser.Property> present = new ArrayList<>();
        for (String param : group) {
            INIModelParser.Property prop = node.getProperties().get(param);
            if (prop != null) {
                present.add(prop);
            }
        }
        if (present.size() < 2) {
            return;
        }
        present.sort(Comparator.comparingInt(INIModelParser.Property::getLineNumber));
        ValidationRule.Severity severity = (rule != null) ? rule.getSeverity() : ValidationRule.Severity.ERROR;
        List<String> names = present.stream().map(prop -> prop.getKey().written()).toList();
        // "both" only reads right for two; a group of three or more may all be given.
        String clash = names.size() == 2
                ? "cannot have both " + names.get(0) + " and " + names.get(1)
                : "can have only one of " + String.join(", ", names.subList(0, names.size() - 1))
                        + " and " + names.get(names.size() - 1);
        result.addIssue(present.get(present.size() - 1).getLineNumber(),
                      "Node '" + node.getNodeName() + "' " + clash,
                      severity, "exclusive_params");
    }

    /** Report each given parameter that a true boolean parameter makes ineffective, on its own line. */
    private void validateOverriddenParams(INIModelParser.NodeSection node, NodeTypeDefinition.OverriddenParams overridden,
                                          LinterSchema schema, ValidationResult result) {
        ValidationRule rule = schema.getValidationRule("overridden_params");
        if (rule != null && !rule.isEnabled()) {
            return;
        }
        INIModelParser.Property flag = node.getProperties().get(overridden.whenTrue());
        if (flag == null || !isTrue(flag.getValue())) {
            return;
        }
        ValidationRule.Severity severity = (rule != null) ? rule.getSeverity() : ValidationRule.Severity.WARNING;
        for (String param : overridden.params()) {
            INIModelParser.Property prop = node.getProperties().get(param);
            if (prop != null) {
                result.addIssue(prop.getLineNumber(),
                              "Node '" + node.getNodeName() + "': " + param + " has no effect because "
                                      + overridden.whenTrue() + " = true",
                              severity, "overridden_params");
            }
        }
    }

    /** Report a parameter given without any of the parameters it needs, on its own line. */
    private void validateRequiresOneOf(INIModelParser.NodeSection node, NodeTypeDefinition.RequiresOneOf requires,
                                       LinterSchema schema, ValidationResult result) {
        ValidationRule rule = schema.getValidationRule("requires_one_of");
        if (rule != null && !rule.isEnabled()) {
            return;
        }
        INIModelParser.Property prop = node.getProperties().get(requires.param());
        if (prop == null || requires.oneOf().stream().anyMatch(p -> node.getProperties().contains(p))) {
            return;
        }
        ValidationRule.Severity severity = (rule != null) ? rule.getSeverity() : ValidationRule.Severity.ERROR;
        result.addIssue(prop.getLineNumber(),
                      "Node '" + node.getNodeName() + "': " + requires.param() + " needs "
                              + String.join(" or ", requires.oneOf()),
                      severity, "requires_one_of");
    }


    private static final Pattern DS_KEY = Pattern.compile("ds_([+-]?)(\\d+)(_.*)?");

    /**
     * The key a {@code ds_N...} key should be written as when its number has a sign or
     * leading zeros ({@code ds_01_outlet} gives {@code ds_1_outlet}), else null.
     */
    static String canonicalDsKey(String key) {
        Matcher m = DS_KEY.matcher(key);
        if (!m.matches()) {
            return null;
        }
        String digits = m.group(2);
        if (m.group(1).isEmpty() && (digits.length() == 1 || digits.charAt(0) != '0')) {
            return null;
        }
        String number = digits.replaceFirst("^0+(?=.)", "");
        return "ds_" + number + (m.group(3) != null ? m.group(3) : "");
    }

    /** Whether a boolean value is true; a flag such as order_through is plain true or false. */
    private static boolean isTrue(String value) {
        return "true".equalsIgnoreCase(value.trim());
    }

    private void validateNodeProperty(INIModelParser.NodeSection node, INIModelParser.Property prop,
                                    NodeTypeDefinition typeDef, INIModelParser.ParsedModel model,
                                    LinterSchema schema, ValidationResult result) {

        String paramName = prop.getKey().folded();

        String dsKey = canonicalDsKey(paramName);
        if (dsKey != null) {
            ValidationRule rule = schema.getValidationRule("ds_index_format");
            if (rule == null || rule.isEnabled()) {
                result.addIssue(prop.getLineNumber(),
                              "Write '" + prop.getKey() + "' as '" + dsKey + "': a link number has no sign or leading zeros",
                              rule != null ? rule.getSeverity() : ValidationRule.Severity.ERROR, "ds_index_format");
            }
            return;
        }

        // Check if parameter is allowed for this node type
        if (!typeDef.getAllowedParams().contains(paramName)) {
            result.addIssue(prop.getLineNumber(),
                          "Unknown parameter '" + prop.getKey() + "' for node type '" + typeDef.name + "'",
                          ValidationRule.Severity.WARNING, "unknown_parameter");
            return;
        }

        // Get parameter definition to check type
        ParameterDefinition paramDef = typeDef.getParameterDefinition(paramName);
        if (paramDef == null) {
            // Parameter not defined in schema - downstream params are validated by ReferenceValidator
            return;
        }

        // Validate based on parameter type from schema
        switch (paramDef.type) {
            case "function_expression":
                validateFunctionExpression(node, prop, model, schema, result);
                break;
            case "number":
                validateNumber(prop, result, paramDef);
                break;
            case "integer":
                Integer min = paramDef.min != null ? paramDef.min.intValue() : null;
                Integer max = paramDef.max != null ? paramDef.max.intValue() : null;
                validateInteger(prop, schema, result, min, max);
                break;
            case "coordinates":
                validateCoordinates(prop, schema, result);
                break;
            case "number_sequence":
                validateNumberSequenceWithCount(prop, typeDef, result);
                break;
            case "string":
                if (paramDef.compiledPattern != null) {
                    validateStringPattern(prop, paramDef.compiledPattern, result);
                }
                if (paramDef.list) {
                    validateListParts(prop, result);
                }
                if ("regulated".equals(paramName)) {
                    validateRegulated(node, prop, result);
                }
                break;
            case "boolean":
                validateBoolean(prop, schema, result);
                break;
            case "literal":
                // Literal values are validated during parsing
                break;
            case "downstream_reference":
                // Downstream references are validated by ReferenceValidator
                break;
            default:
                // Unknown parameter type - skip validation
                break;
        }
    }

    private void validateFunctionExpression(INIModelParser.NodeSection node, INIModelParser.Property prop,
                                          INIModelParser.ParsedModel model, LinterSchema schema,
                                          ValidationResult result) {
        // Build context with current node for 'this' reference validation
        ValidationContext context = ValidationContext.builder()
            .model(model)
            .schema(schema)
            .currentNode(node)
            .build();

        // Validate with full context
        List<String> errors = functionValidator.validate(prop.getValue(), context);

        for (String error : errors) {
            // Severity by convention: a message the validator prefixes with "Warning:" is surfaced
            // as a warning, everything else as an error. (No function-expression warnings are emitted
            // at present, but the convention stays so future ones need no plumbing here.)
            ValidationRule.Severity severity = error.toLowerCase().startsWith("warning")
                ? ValidationRule.Severity.WARNING
                : ValidationRule.Severity.ERROR;

            result.addIssue(prop.getLineNumber(), error, severity, "function_expression_error");
        }
    }

    // Helper validation methods extracted from ModelLinter
    private void validateCoordinates(INIModelParser.Property prop, LinterSchema schema, ValidationResult result) {
        // Honour the schema's coordinate_format rule: skip when disabled, report
        // with its configured severity (default ERROR if a custom schema omits it).
        ValidationRule rule = schema.getValidationRule("coordinate_format");
        if (rule != null && !rule.isEnabled()) {
            return;
        }
        ValidationRule.Severity severity = (rule != null) ? rule.getSeverity() : ValidationRule.Severity.ERROR;

        DataType coordType = schema.getDataType("coordinates");
        if (coordType != null && !coordType.matches(prop.getValue())) {
            result.addIssue(prop.getLineNumber(),
                          "Invalid coordinate format. Expected: 'X, Y' (two comma-separated numbers)",
                          severity, "coordinate_format");
        }
    }

    private void validateNumber(INIModelParser.Property prop, ValidationResult result, ParameterDefinition paramDef) {
        Double value = ValidationUtils.parseNumber(prop.getValue());
        if (value == null) {
            result.addIssue(prop.getLineNumber(),
                          "Invalid number format: " + prop.getValue(),
                          ValidationRule.Severity.ERROR, "invalid_number");
            return;
        }
        if (isRefused(value, paramDef)) {
            result.addIssue(prop.getLineNumber(),
                          "'" + prop.getKey() + "' cannot be " + prop.getValue(),
                          ValidationRule.Severity.ERROR, "value_out_of_range");
            return;
        }

        // Check bounds if specified
        if (paramDef.min != null && value < paramDef.min) {
            result.addIssue(prop.getLineNumber(),
                          "Value must be >= " + paramDef.min + ": " + prop.getValue(),
                          ValidationRule.Severity.ERROR, "value_out_of_range");
        }
        if (paramDef.max != null && value > paramDef.max) {
            result.addIssue(prop.getLineNumber(),
                          "Value must be <= " + paramDef.max + ": " + prop.getValue(),
                          ValidationRule.Severity.ERROR, "value_out_of_range");
        }
    }

    /** Whether the engine refuses this nan or infinity for this parameter. */
    private static boolean isRefused(double value, ParameterDefinition paramDef) {
        return (paramDef.finite && !Double.isFinite(value)) || (paramDef.notNan && Double.isNaN(value));
    }

    /** The sequence's values, or null if it is empty or one of its parts is not a number. */
    private static List<Double> parseSequence(String text) {
        List<Double> values = new ArrayList<>();
        try {
            for (String part : ValidationUtils.splitList(text)) {
                Double value = ValidationUtils.parseNumber(part);
                if (value == null) {
                    return null;
                }
                values.add(value);
            }
        } catch (IllegalArgumentException e) {
            return null;
        }
        return values.isEmpty() ? null : values;
    }

    private void validateNumberSequenceWithCount(INIModelParser.Property prop, NodeTypeDefinition typeDef,
                                               ValidationResult result) {
        ParameterDefinition paramDef = typeDef.getParameterDefinition(prop.getKey().folded());

        // First validate the format
        List<Double> values = parseSequence(prop.getValue());
        if (values == null) {
            result.addIssue(prop.getLineNumber(),
                          "Invalid number sequence format. Expected comma-separated numbers",
                          ValidationRule.Severity.ERROR, "invalid_number_sequence");
        } else if (paramDef != null) {
            for (int i = 0; i < values.size(); i++) {
                if (isRefused(values.get(i), paramDef)) {
                    result.addIssue(prop.getLineNumber(),
                                  "Value " + (i + 1) + " of '" + prop.getKey() + "' must be a finite number",
                                  ValidationRule.Severity.ERROR, "value_out_of_range");
                }
            }
        }

        if (paramDef == null || paramDef.count == null) {
            return; // No count constraint specified
        }

        int actualCount = countSequenceValues(prop.getValue());
        int expectedCount = paramDef.count;

        if (actualCount != expectedCount) {
            result.addIssue(prop.getLineNumber(),
                          String.format("Parameter '%s' expects %d values but got %d",
                                      prop.getKey(), expectedCount, actualCount),
                          ValidationRule.Severity.ERROR, "incorrect_parameter_count");
        }
    }

    /**
     * The number of comma-separated values in a sequence, ignoring trailing commas
     * and whitespace: one more than the number of remaining commas. (An empty
     * sequence counts as one value, as the former split-based count did; the
     * format check above has already rejected it.)
     */
    static int countSequenceValues(String value) {
        int end = value.length();
        while (end > 0 && (value.charAt(end - 1) == ',' || Character.isWhitespace(value.charAt(end - 1)))) {
            end--;
        }
        int count = 1;
        for (int i = 0; i < end; i++) {
            if (value.charAt(i) == ',') {
                count++;
            }
        }
        return count;
    }

    private void validateInteger(INIModelParser.Property prop, LinterSchema schema, ValidationResult result,
                               Integer min, Integer max) {
        DataType integerType = schema.getDataType("integer");
        if (integerType != null && !integerType.matches(prop.getValue())) {
            result.addIssue(prop.getLineNumber(),
                          "Invalid integer format: " + prop.getValue(),
                          ValidationRule.Severity.ERROR, "invalid_integer");
            return;
        }

        // Check bounds if specified
        try {
            int value = Integer.parseInt(prop.getValue());
            if (min != null && value < min) {
                result.addIssue(prop.getLineNumber(),
                              "Value must be >= " + min + ": " + prop.getValue(),
                              ValidationRule.Severity.ERROR, "value_out_of_range");
            }
            if (max != null && value > max) {
                result.addIssue(prop.getLineNumber(),
                              "Value must be <= " + max + ": " + prop.getValue(),
                              ValidationRule.Severity.ERROR, "value_out_of_range");
            }
        } catch (NumberFormatException e) {
            // Already handled by pattern validation above
        }
    }

    private void validateBoolean(INIModelParser.Property prop, LinterSchema schema, ValidationResult result) {
        DataType booleanType = schema.getDataType("boolean");
        if (booleanType != null && !booleanType.matches(prop.getValue())) {
            result.addIssue(prop.getLineNumber(),
                          "Invalid boolean format: " + prop.getValue() + " (expected 'true' or 'false')",
                          ValidationRule.Severity.ERROR, "invalid_boolean");
        }
    }

    /** One or two upstream names, not the same name twice in any case, as the engine reads them. */
    private void validateRegulated(INIModelParser.NodeSection node, INIModelParser.Property prop, ValidationResult result) {
        List<String> names;
        try {
            names = ValidationUtils.splitList(prop.getValue());
        } catch (IllegalArgumentException e) {
            return; // the pattern reports it
        }
        if (names.size() > 2) {
            result.addIssue(prop.getLineNumber(), "'" + prop.getKey() + "' for node '" + node.getNodeName()
                + "' takes one or two upstream node names, got " + names.size(),
                ValidationRule.Severity.ERROR, "invalid_string_format");
        } else if (names.size() == 2 && Name.of(names.get(0)).equals(Name.of(names.get(1)))) {
            result.addIssue(prop.getLineNumber(), "'" + prop.getKey() + "' for node '" + node.getNodeName()
                + "' names '" + names.get(1) + "' twice (names are not case sensitive)",
                ValidationRule.Severity.ERROR, "invalid_string_format");
        }
    }

    private void validateListParts(INIModelParser.Property prop, ValidationResult result) {
        try {
            ValidationUtils.splitList(prop.getValue());
        } catch (IllegalArgumentException e) {
            result.addIssue(prop.getLineNumber(), "Invalid format for parameter '" + prop.getKey() + "': " + e.getMessage(),
                          ValidationRule.Severity.ERROR, "invalid_string_format");
        }
    }

    private void validateStringPattern(INIModelParser.Property prop, java.util.regex.Pattern pattern, ValidationResult result) {
        if (!pattern.matcher(prop.getValue()).matches()) {
            result.addIssue(prop.getLineNumber(),
                          "Invalid format for parameter '" + prop.getKey() + "': " + prop.getValue(),
                          ValidationRule.Severity.ERROR, "invalid_string_format");
        }
    }
}