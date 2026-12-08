package com.kalix.ide.linter.validators;

import com.kalix.ide.linter.parsing.INIModelParser;
import com.kalix.ide.linter.parsing.IniSyntax;
import com.kalix.ide.linter.LinterSchema;
import com.kalix.ide.linter.model.ValidationResult;
import com.kalix.ide.linter.model.ValidationRule;
import com.kalix.ide.utils.EngineNames;
import com.kalix.ide.utils.NameMap;

import java.util.ArrayList;
import java.util.Comparator;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;

/**
 * Validates what must be unique, as the engine refuses it: node names (ignoring case),
 * section headers, and keys within a section. Each node name must also follow the
 * engine's name rule.
 */
public class UniqueNameValidator implements ValidationStrategy {

    @Override
    public void validate(INIModelParser.ParsedModel model, LinterSchema schema, ValidationResult result, java.io.File baseDirectory) {
        checkSectionHeaders(model, schema, result);
        checkKeys(model, schema, result);
        checkOutputSpellings(model, schema, result);
        ValidationRule formatRule = schema.getValidationRule("node_name_format");
        if (formatRule != null && formatRule.isEnabled()) {
            for (INIModelParser.NodeSection node : model.getAllNodeSections()) {
                if (!EngineNames.isValidNodeName(node.getNodeName().written())) {
                    result.addIssue(node.getStartLine(),
                                  EngineNames.NODE_NAME_RULE + ": " + node.getNodeName(),
                                  formatRule.getSeverity(), "node_name_format");
                }
            }
        }

        ValidationRule rule = schema.getValidationRule("unique_node_names");
        if (rule == null || !rule.isEnabled()) return;

        Map<String, List<Integer>> duplicates = INIModelParser.findDuplicateNodes(model);
        for (Map.Entry<String, List<Integer>> entry : duplicates.entrySet()) {
            String nodeName = entry.getKey();
            List<Integer> lineNumbers = entry.getValue();

            for (Integer lineNumber : lineNumbers) {
                result.addIssue(lineNumber,
                              "Duplicate node name: " + nodeName + " (node names are not case sensitive)",
                              rule.getSeverity(), "duplicate_node_name");
            }
        }
    }

    /**
     * A section header may appear only once; the engine refuses a repeat, which would
     * otherwise replace the earlier section. Node sections are left to the node rule,
     * which also catches a repeat that differs only in case.
     */
    private static void checkSectionHeaders(INIModelParser.ParsedModel model, LinterSchema schema, ValidationResult result) {
        ValidationRule rule = schema.getValidationRule("unique_section_headers");
        if (rule == null || !rule.isEnabled()) return;

        NameMap<INIModelParser.Section> first = new NameMap<>();
        for (INIModelParser.Section section : model.getAllSections()) {
            if (section instanceof INIModelParser.NodeSection) continue;
            INIModelParser.Section earlier = first.putIfAbsent(section.getName(), section);
            if (earlier != null) {
                String written = section.getName().written();
                String also = written.equals(earlier.getName().written())
                    ? "also defined on line " + earlier.getStartLine()
                    : "also defined as [" + earlier.getName() + "] on line " + earlier.getStartLine()
                        + "; section names are not case sensitive";
                result.addIssue(section.getStartLine(),
                              "Duplicate section [" + written + "] (" + also + ")",
                              rule.getSeverity(), "duplicate_section");
            }
        }
    }

    /**
     * A key may appear only once in a section, and a bare entry once in {@code [data]}, in
     * any case, since the engine matches keys ignoring case; the engine refuses a repeat,
     * which would otherwise replace the earlier value. A repeated {@code [outputs]} entry
     * is kept once by the engine and is not reported.
     */
    private static void checkKeys(INIModelParser.ParsedModel model, LinterSchema schema, ValidationResult result) {
        ValidationRule rule = schema.getValidationRule("unique_keys");
        if (rule == null || !rule.isEnabled()) return;

        for (INIModelParser.Section section : model.getAllSections()) {
            if (section.getName().is("data")) continue;
            NameMap<Integer> firstLine = new NameMap<>();
            for (INIModelParser.Property property : section.getAllProperties()) {
                Integer earlier = firstLine.putIfAbsent(property.getKey(), property.getLineNumber());
                if (earlier != null) {
                    result.addIssue(property.getLineNumber(),
                                  "Duplicate key '" + property.getKey() + "' in [" + section.getName()
                                      + "] (also defined on line " + earlier + ")",
                                  rule.getSeverity(), "duplicate_key");
                }
            }
        }
        // An aliased [data] line is keyed by its alias, so one file may be listed under
        // two aliases; a bare path is keyed by itself, so it clashes with an alias of its name.
        // Both kinds go through one map in line order, so the later line is the one reported.
        Set<Integer> aliasLines = new HashSet<>();
        List<INIModelParser.ListEntry> dataKeys = new ArrayList<>();
        for (INIModelParser.Section section : model.getAllSections()) {
            if (!section.getName().is("data")) continue;
            for (INIModelParser.Property property : section.getAllProperties()) {
                aliasLines.add(property.getLineNumber());
                dataKeys.add(new INIModelParser.ListEntry(property.getKey().written(), property.getLineNumber()));
            }
        }
        model.getInputFileEntries().stream()
            .filter(entry -> !aliasLines.contains(entry.lineNumber()))
            .forEach(dataKeys::add);
        dataKeys.sort(Comparator.comparingInt(INIModelParser.ListEntry::lineNumber));
        checkEntries(dataKeys, "data", rule, result);
    }

    /**
     * An {@code [outputs]} entry that repeats an earlier one in another case is recorded
     * once by the engine, under the first spelling; an exact repeat is harmless.
     */
    private static void checkOutputSpellings(INIModelParser.ParsedModel model, LinterSchema schema, ValidationResult result) {
        ValidationRule rule = schema.getValidationRule("output_case_duplicate");
        if (rule != null && !rule.isEnabled()) return;
        ValidationRule.Severity severity = rule != null ? rule.getSeverity() : ValidationRule.Severity.WARNING;

        Map<String, INIModelParser.ListEntry> first = new HashMap<>();
        for (INIModelParser.ListEntry entry : model.getOutputReferenceEntries()) {
            INIModelParser.ListEntry earlier = first.putIfAbsent(IniSyntax.fold(entry.text()), entry);
            if (earlier != null && !earlier.text().equals(entry.text())) {
                result.addIssue(entry.lineNumber(),
                              "'" + entry.text() + "' repeats '" + earlier.text() + "' (line " + earlier.lineNumber()
                                  + ") in another case; it is recorded once, as '" + earlier.text() + "'",
                              severity, "output_case_duplicate");
            }
        }
    }

    private static void checkEntries(List<INIModelParser.ListEntry> entries, String section,
                                     ValidationRule rule, ValidationResult result) {
        Map<String, Integer> firstLine = new HashMap<>();
        for (INIModelParser.ListEntry entry : entries) {
            Integer earlier = firstLine.putIfAbsent(IniSyntax.fold(entry.text()), entry.lineNumber());
            if (earlier != null) {
                result.addIssue(entry.lineNumber(),
                              "Duplicate entry '" + entry.text() + "' in [" + section + "] (also listed on line " + earlier + ")",
                              rule.getSeverity(), "duplicate_key");
            }
        }
    }

    @Override
    public String getDescription() {
        return "Unique node name, section header and key validation";
    }
}