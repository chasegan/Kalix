package com.kalix.ide.linter.validators;

import com.kalix.ide.linter.parsing.INIModelParser;
import com.kalix.ide.linter.LinterSchema;
import com.kalix.ide.linter.model.ValidationResult;
import com.kalix.ide.linter.model.ValidationRule;
import com.kalix.ide.linter.schema.SectionDefinition;
import com.kalix.ide.linter.utils.ValidationUtils;

import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.regex.Pattern;

/**
 * Validates required sections and section properties based on schema definitions.
 */
public class SectionValidator implements ValidationStrategy {

    /** Sections the engine reads by name, folded. */
    private static final Set<String> KNOWN_SECTIONS = Set.of("kalix", "data", "const", "fn", "outputs");
    /** Prefixes of the sections the engine reads by kind; a bare [var] and [fn.*] are left to their validators. */
    private static final List<String> KNOWN_PREFIXES =
        List.of("node.", "var.", "table.", "crop.", "acc.", "ras.", "fn.");
    /** The keys [kalix] takes. */
    private static final Set<String> KALIX_KEYS = Set.of("start", "end", "version");

    private static final String CONST_PREFIX = "const.";
    private static final Pattern CONSTANT_NAME = Pattern.compile("[A-Za-z][A-Za-z0-9_.]*(?<!\\.)");

    /** Prefixes whose empty name no other validator reports. */
    private static final List<String> NAMED_PREFIXES = List.of("node.", "acc.", "ras.");
    /** Sections (by name or prefix) of key = value lines, where the engine refuses a line with no key or value. */
    private static final Set<String> KEYED_SECTIONS = Set.of("fn", "const");
    // Not var.: the engine reads a bare key there as an empty expression
    private static final List<String> KEYED_PREFIXES = List.of("node.", "table.", "crop.", "acc.", "ras.");

    @Override
    public void validate(INIModelParser.ParsedModel model, LinterSchema schema, ValidationResult result, java.io.File baseDirectory) {
        validateSections(model, schema, result);
        validateNames(model, schema, result);
        validateEmptyNames(model, schema, result);
        validateBareLines(model, schema, result);
        validateConstantNames(model, schema, result);
        validateConstantValues(model, schema, result);
    }

    /**
     * A constant's key is written bare: the engine refuses the const. prefix, which belongs
     * to a reference. The key must also pass the engine's is_valid_variable_name.
     */
    private static void validateConstantNames(INIModelParser.ParsedModel model, LinterSchema schema, ValidationResult result) {
        INIModelParser.Section section = model.getSections().get("const");
        if (section == null) {
            return;
        }
        ValidationRule prefixRule = schema.getValidationRule("prefixed_constant_key");
        ValidationRule nameRule = schema.getValidationRule("invalid_constant_name");
        for (INIModelParser.Property property : section.getAllProperties()) {
            String key = property.getKey().toString();
            if (property.getKey().folded().startsWith(CONST_PREFIX)) {
                if (prefixRule == null || prefixRule.isEnabled()) {
                    result.addIssue(property.getLineNumber(),
                        "A [const] key is written without 'const.': write '"
                            + key.substring(CONST_PREFIX.length()).trim() + "', not '" + key + "'",
                        prefixRule != null ? prefixRule.getSeverity() : ValidationRule.Severity.ERROR, "prefixed_constant_key");
                }
            } else if (!CONSTANT_NAME.matcher(key).matches() && (nameRule == null || nameRule.isEnabled())) {
                result.addIssue(property.getLineNumber(),
                    "Invalid constant name '" + key + "' (start with a letter;"
                        + " use letters, digits, underscores and dots, not ending in a dot)",
                    nameRule != null ? nameRule.getSeverity() : ValidationRule.Severity.ERROR, "invalid_constant_name");
            }
        }
    }

    /** A constant's value is a plain number: the engine evaluates no expression here. */
    private static void validateConstantValues(INIModelParser.ParsedModel model, LinterSchema schema, ValidationResult result) {
        INIModelParser.Section section = model.getSections().get("const");
        ValidationRule rule = schema.getValidationRule("invalid_constant_value");
        if (section == null || (rule != null && !rule.isEnabled())) {
            return;
        }
        ValidationRule.Severity severity = rule != null ? rule.getSeverity() : ValidationRule.Severity.ERROR;
        for (INIModelParser.Property property : section.getAllProperties()) {
            if (ValidationUtils.parseNumber(property.getValue()) == null) {
                result.addIssue(property.getLineNumber(),
                    "Value for constant '" + property.getKey() + "': '" + property.getValue() + "' is not a number",
                    severity, "invalid_constant_value");
            }
        }
    }

    /** [node.], [acc.] and [ras.] name nothing; the engine refuses them. */
    private static void validateEmptyNames(INIModelParser.ParsedModel model, LinterSchema schema, ValidationResult result) {
        ValidationRule rule = schema.getValidationRule("empty_section_name");
        if (rule != null && !rule.isEnabled()) {
            return;
        }
        for (INIModelParser.Section section : model.getAllSections()) {
            if (NAMED_PREFIXES.contains(section.getName().folded())) {
                result.addIssue(section.getStartLine(),
                    "[" + section.getName() + "] has no name after the dot",
                    rule != null ? rule.getSeverity() : ValidationRule.Severity.ERROR, "empty_section_name");
            }
        }
    }

    /** A line with no '=' (or nothing before it) in a section of key = value lines. */
    private static void validateBareLines(INIModelParser.ParsedModel model, LinterSchema schema, ValidationResult result) {
        ValidationRule rule = schema.getValidationRule("bare_line");
        if (rule != null && !rule.isEnabled()) {
            return;
        }
        ValidationRule.Severity severity = rule != null ? rule.getSeverity() : ValidationRule.Severity.ERROR;
        for (INIModelParser.Section section : model.getAllSections()) {
            String name = section.getName().folded();
            if (!KEYED_SECTIONS.contains(name) && KEYED_PREFIXES.stream().noneMatch(name::startsWith)) {
                continue;
            }
            for (INIModelParser.ListEntry bare : section.getBareLines()) {
                String message = bare.text().startsWith("=")
                    ? "No key before '=' in '" + bare.text() + "'"
                    : "'" + bare.text() + "' has no value (write it as key = value)";
                result.addIssue(bare.lineNumber(), message, severity, "bare_line");
            }
        }
    }

    /**
     * Only the section names and [kalix] keys: what the engine refuses even in a model
     * with no other content, so these still run where the rest of the linter does not.
     */
    public static void validateNames(INIModelParser.ParsedModel model, LinterSchema schema, ValidationResult result) {
        validateKnownSections(model, schema, result);
        validateKalixKeys(model, schema, result);
    }

    /**
     * A section the engine does not know is an error at load, matched ignoring case.
     * Only a model is checked: a file with no [kalix] section is already reported as
     * missing it, and may be another kind of file (an optimisation config).
     */
    private static void validateKnownSections(INIModelParser.ParsedModel model, LinterSchema schema, ValidationResult result) {
        ValidationRule rule = schema.getValidationRule("unknown_section");
        if ((rule != null && !rule.isEnabled()) || !model.getSections().contains("kalix")) {
            return;
        }
        ValidationRule.Severity severity = rule != null ? rule.getSeverity() : ValidationRule.Severity.ERROR;
        for (INIModelParser.Section section : model.getAllSections()) {
            String name = section.getName().folded();
            if (isKnownSection(name)) {
                continue;
            }
            String message = name.equals("inputs")
                ? "The [inputs] section was renamed to [data]; rename the header"
                : "Unknown section [" + section.getName() + "]";
            result.addIssue(section.getStartLine(), message, severity, "unknown_section");
        }
    }

    private static boolean isKnownSection(String name) {
        if (KNOWN_SECTIONS.contains(name) || name.equals("var")) {
            return true;
        }
        for (String prefix : KNOWN_PREFIXES) {
            if (name.startsWith(prefix)) {
                return true;
            }
        }
        return false;
    }

    /** [kalix] takes start, end and version, in any case; the engine refuses anything else. */
    private static void validateKalixKeys(INIModelParser.ParsedModel model, LinterSchema schema, ValidationResult result) {
        ValidationRule rule = schema.getValidationRule("unknown_kalix_key");
        if (rule != null && !rule.isEnabled()) {
            return;
        }
        ValidationRule.Severity severity = rule != null ? rule.getSeverity() : ValidationRule.Severity.ERROR;
        for (INIModelParser.Section section : model.getAllSections()) {
            if (!section.getName().is("kalix")) {
                continue;
            }
            for (INIModelParser.Property property : section.getAllProperties()) {
                if (!KALIX_KEYS.contains(property.getKey().folded())) {
                    result.addIssue(property.getLineNumber(),
                        "Unexpected property '" + property.getKey() + "' in [" + section.getName()
                            + "] (it takes start, end and version)",
                        severity, "unknown_kalix_key");
                }
            }
            // A line with no '=' is a key with no value to the engine, and no key it takes
            for (INIModelParser.ListEntry bare : section.getBareLines()) {
                result.addIssue(bare.lineNumber(),
                    "Unexpected line '" + bare.text() + "' in [" + section.getName()
                        + "] (it takes start, end and version, each as key = value)",
                    severity, "unknown_kalix_key");
            }
        }
    }

    @Override
    public String getDescription() {
        return "Section and property validation based on schema";
    }

    private void validateSections(INIModelParser.ParsedModel model, LinterSchema schema, ValidationResult result) {
        Map<String, SectionDefinition> sectionDefs = schema.getSections();

        for (SectionDefinition sectionDef : sectionDefs.values()) {
            INIModelParser.Section modelSection = model.getSections().get(sectionDef.name);

            // Check if required section is missing
            if (sectionDef.required && modelSection == null) {
                result.addIssue(1, "Missing required section: [" + sectionDef.name + "]",
                              ValidationRule.Severity.ERROR, "missing_section");
                continue;
            }

            // If section exists, validate its properties
            if (modelSection != null) {
                validateSectionProperties(modelSection, sectionDef, result);
            }
        }
    }

    private void validateSectionProperties(INIModelParser.Section modelSection,
                                           SectionDefinition sectionDef,
                                           ValidationResult result) {
        for (SectionDefinition.PropertyDefinition propDef : sectionDef.properties.values()) {
            INIModelParser.Property modelProp = modelSection.getProperties().get(propDef.name);

            // Check if required property is missing. Report on the line after the
            // section header, clamped to the section's actual line range so the
            // marker cannot point past EOF when the header is the last line.
            if (propDef.required && modelProp == null) {
                int reportLine = Math.min(modelSection.getStartLine() + 1, modelSection.getEndLine());
                result.addIssue(reportLine,
                              "Missing required property: " + propDef.name,
                              ValidationRule.Severity.ERROR, "missing_property_" + propDef.name);
                continue;
            }

            // If property exists, validate its format
            if (modelProp != null && propDef.pattern != null) {
                String value = modelProp.getValue();
                if (!Pattern.matches(propDef.pattern, value)) {
                    result.addIssue(modelProp.getLineNumber(),
                                  "Invalid " + propDef.name + " format",
                                  ValidationRule.Severity.ERROR, "invalid_" + propDef.name);
                }
            }

            // Special validation for version type
            if (modelProp != null && "version".equals(propDef.type)) {
                String value = modelProp.getValue();
                if (!ValidationUtils.isValidIniVersion(value)) {
                    result.addIssue(modelProp.getLineNumber(),
                                  "Invalid version format. Expected: X.Y.Z",
                                  ValidationRule.Severity.ERROR, "invalid_version");
                }
            }
        }
    }
}