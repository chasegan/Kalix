package com.kalix.ide.linter.validators;

import com.kalix.ide.io.KalixPath;
import com.kalix.ide.io.KalixPathResolutionException;
import com.kalix.ide.io.pixie.PixieFormat;
import com.kalix.ide.linter.parsing.DeclaredInputs;
import com.kalix.ide.linter.parsing.INIModelParser;
import com.kalix.ide.linter.LinterSchema;
import com.kalix.ide.linter.model.ValidationResult;
import com.kalix.ide.linter.model.ValidationRule;
import com.kalix.ide.utils.EngineNames;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.Map;

/**
 * Validates file existence for input files referenced in the model.
 *
 * <p>The old Pixie pair ({@code .pxt} and {@code .pxb}) gets its own message. The engine
 * refuses it at load time (see {@code TimeseriesInput::read_source}), so the modeller sees
 * it in the editor and not as a failed run.</p>
 */
public class FileValidator implements ValidationStrategy {

    private final Map<String, Long> fileExistenceCache = new HashMap<>();
    private static final long CACHE_TIMEOUT_MILLIS = 5000;

    @Override
    public void validate(INIModelParser.ParsedModel model, LinterSchema schema, ValidationResult result, java.io.File baseDirectory) {
        ValidationRule rule = schema.getValidationRule("file_paths");
        if (rule == null || !rule.isEnabled()) return;

        Map<Integer, String> declared = DeclaredInputs.byLine(model);
        Map<Integer, String> emptyAliases = emptyAliases(model);

        // Every entry on its own line: a path listed twice that does not exist
        // is wrong on both lines.
        for (INIModelParser.ListEntry entry : model.getInputFileEntries()) {
            int lineNumber = entry.lineNumber();
            String bareForm = entry.text().isEmpty() ? emptyAliases.get(lineNumber) : null;
            String filePath = bareForm != null ? bareForm : entry.text();
            if (PixieFormat.isOldPixieName(filePath)) {
                // Reported instead of "does not exist": the file is usually there,
                // and its format is what the engine will refuse.
                result.addIssue(lineNumber, PixieFormat.oldPixieNotSupported(filePath),
                              rule.getSeverity(), "old_pixie_format");
                continue;
            }

            if (declared.containsKey(lineNumber)) {
                // A declared input reads no file, whatever is on disk, so there is
                // nothing to check. The editor says so in a hover tip.
                continue;
            } else if (!fileExists(filePath, baseDirectory)) {
                result.addIssue(lineNumber,
                              "Input file does not exist: " + filePath,
                              rule.getSeverity(), "file_not_found");
            }
        }
        checkInputNames(model, schema, baseDirectory, result);
    }

    /** "alias =" with no path, by line: the engine reads it as the bare line "alias". */
    private static Map<Integer, String> emptyAliases(INIModelParser.ParsedModel model) {
        Map<Integer, String> byLine = new HashMap<>();
        INIModelParser.Section data = model.getSections().get("data");
        if (data != null) {
            for (INIModelParser.Property property : data.getAllProperties()) {
                if (property.getValue().isEmpty()) {
                    byLine.put(property.getLineNumber(), property.getKey().written());
                }
            }
        }
        return byLine;
    }

    /**
     * Warns when inputs from two different files have the same source name once sanitised:
     * a file's name, or its alias (an aliased file answers to both). The engine refuses a
     * reference that resolves to both, so the later line is marked.
     */
    private void checkInputNames(INIModelParser.ParsedModel model, LinterSchema schema,
                                 java.io.File baseDirectory, ValidationResult result) {
        ValidationRule rule = schema.getValidationRule("input_name_collision");
        if (rule != null && !rule.isEnabled()) {
            return;
        }
        // Read per line: two aliases that sanitise alike share one key in the parsed model
        Map<Integer, String> aliasByLine = new HashMap<>();
        INIModelParser.Section data = model.getSections().get("data");
        if (data != null) {
            for (INIModelParser.Property property : data.getAllProperties()) {
                aliasByLine.put(property.getLineNumber(), EngineNames.sanitize(property.getKey().written()));
            }
        }
        Map<Integer, String> declared = DeclaredInputs.byLine(model);
        Map<Integer, String> emptyAliases = emptyAliases(model);
        Map<String, SourceName> firstByName = new HashMap<>();
        for (INIModelParser.ListEntry raw : model.getInputFileEntries()) {
            String bareForm = raw.text().isEmpty() ? emptyAliases.get(raw.lineNumber()) : null;
            INIModelParser.ListEntry entry = bareForm != null ? new INIModelParser.ListEntry(bareForm, raw.lineNumber()) : raw;
            String path = entry.text();
            // An aliased file's own name is one nobody need use: two of those may collide
            String alias = bareForm != null ? null : aliasByLine.get(entry.lineNumber());
            if (path.isEmpty() || declared.containsKey(entry.lineNumber()) || !fileExists(path, baseDirectory)) {
                continue; // a declaration, or a missing file reported above
            }
            Map<String, Boolean> names = new LinkedHashMap<>();
            if (alias != null) {
                names.put(alias, false);
            }
            names.putIfAbsent(EngineNames.sanitizeFileName(path), alias != null);
            for (Map.Entry<String, Boolean> named : names.entrySet()) {
                String name = named.getKey();
                SourceName first = firstByName.putIfAbsent(name, new SourceName(entry, named.getValue()));
                if (first != null && !(first.unused() && named.getValue())
                        && !sameFile(first.entry().text(), path, baseDirectory)) {
                    result.addIssue(entry.lineNumber(),
                                  "Inputs on lines " + first.entry().lineNumber() + " and " + entry.lineNumber()
                                      + " are both named '" + name + "' once sanitised; a data." + name
                                      + " reference to them is ambiguous",
                                  rule != null ? rule.getSeverity() : ValidationRule.Severity.WARNING,
                                  "input_name_collision");
                    break;
                }
            }
        }
    }

    private record SourceName(INIModelParser.ListEntry entry, boolean unused) {
    }

    /** Whether two [data] paths name one file, as the engine compares them. */
    private static boolean sameFile(String a, String b, java.io.File baseDirectory) {
        try {
            Path contextDir = baseDirectory != null ? baseDirectory.toPath() : Paths.get(".");
            return Files.isSameFile(KalixPath.parse(a).resolve(contextDir), KalixPath.parse(b).resolve(contextDir));
        } catch (IllegalArgumentException | KalixPathResolutionException | IOException e) {
            return a.equals(b);
        }
    }

    @Override
    public String getDescription() {
        return "Input file existence validation";
    }

    private boolean fileExists(String filePath, java.io.File baseDirectory) {
        // Create cache key that includes base directory
        String cacheKey = (baseDirectory != null ? baseDirectory.getAbsolutePath() + ":" : "") + filePath;

        // Use cache to avoid repeated file system calls
        long now = System.currentTimeMillis();
        Long lastCheck = fileExistenceCache.get(cacheKey);

        if (lastCheck != null && (now - lastCheck) < CACHE_TIMEOUT_MILLIS) {
            return true; // Assume it still exists within cache timeout
        }

        // Resolve the path using KalixPath (supports absolute, relative, and trailhead paths)
        try {
            Path contextDir = baseDirectory != null ? baseDirectory.toPath() : Paths.get(".");
            Path resolved = KalixPath.parse(filePath).resolve(contextDir);
            boolean exists = Files.exists(resolved) && !Files.isDirectory(resolved); // as the engine's is_file()
            if (exists) {
                fileExistenceCache.put(cacheKey, now);
            } else {
                fileExistenceCache.remove(cacheKey);
            }
            return exists;
        } catch (IllegalArgumentException | KalixPathResolutionException e) {
            fileExistenceCache.remove(cacheKey);
            return false;
        }
    }
}