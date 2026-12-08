package com.kalix.ide.linter.parsing;

import com.kalix.ide.language.ExpressionLanguage;

import java.util.HashMap;
import java.util.HashSet;
import java.util.Map;
import java.util.Set;

/**
 * The {@code [data]} lines that declare an input and read no file. The engine tells a
 * declaration from a file path by the line alone, never by what is on disk
 * (ADR-0021, amendment 2026-12-08): a line with no path that can be a name (a letter,
 * then letters, digits and underscores, in any case) is a declaration, written bare
 * ({@code rain}) or with an empty value ({@code rain =}). This is the one place the
 * IDE states that rule.
 */
public final class DeclaredInputs {

    private DeclaredInputs() {
    }

    /** Each declared input's name as written, by the 1-based line that declares it. */
    public static Map<Integer, String> byLine(INIModelParser.ParsedModel model) {
        Set<Integer> aliasedPathLines = new HashSet<>();
        Map<Integer, String> emptyAliases = new HashMap<>();
        INIModelParser.Section data = model.getSections().get("data");
        if (data != null) {
            for (INIModelParser.Property property : data.getAllProperties()) {
                if (property.getValue().isEmpty()) {
                    emptyAliases.put(property.getLineNumber(), property.getKey().written());
                } else {
                    aliasedPathLines.add(property.getLineNumber());
                }
            }
        }
        Map<Integer, String> declared = new HashMap<>();
        for (INIModelParser.ListEntry entry : model.getInputFileEntries()) {
            int line = entry.lineNumber();
            if (aliasedPathLines.contains(line)) {
                continue; // "alias = path" is a path, whatever the path looks like
            }
            String name = entry.text().isEmpty() ? emptyAliases.get(line) : entry.text();
            if (name != null && ExpressionLanguage.isBareName(name)) {
                declared.put(line, name);
            }
        }
        return declared;
    }
}
