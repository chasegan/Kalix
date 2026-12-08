package com.kalix.ide.linter.validators;

import com.kalix.ide.io.CompressedCsvHeaderReader;
import com.kalix.ide.io.CsvHeaderReader;
import com.kalix.ide.io.DataSourceHeaderReader;
import com.kalix.ide.io.EngineCsvHeader;
import com.kalix.ide.io.KalixPath;
import com.kalix.ide.io.KalixPathResolutionException;
import com.kalix.ide.io.PixieHeaderReader;
import com.kalix.ide.io.SourceResCsvHeaderReader;
import com.kalix.ide.io.pixie.PixieFormat;
import com.kalix.ide.language.ExpressionLanguage;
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
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;

/**
 * Validates file existence for input files referenced in the model.
 *
 * <p>The old Pixie pair ({@code .pxt} and {@code .pxb}) gets its own message. The engine
 * refuses it at load time (see {@code TimeseriesInput::read_source}), so the modeller sees
 * it in the editor and not as a failed run.</p>
 */
public class FileValidator implements ValidationStrategy {

    // ".res.csv" before ".csv", as in InputDataRegistry.
    private static final List<DataSourceHeaderReader> HEADER_READERS = List.of(
        new SourceResCsvHeaderReader(), new CompressedCsvHeaderReader(),
        new CsvHeaderReader(), new PixieHeaderReader());

    private final Map<String, Long> fileExistenceCache = new HashMap<>();
    private final Map<Path, ColumnCheck> columnCache = new HashMap<>();
    private final long cacheTimeout;

    public FileValidator() {
        this(5000);
    }

    /** A validator that trusts a file check for {@code cacheTimeoutMillis} before checking again. */
    FileValidator(long cacheTimeoutMillis) {
        this.cacheTimeout = cacheTimeoutMillis;
    }

    @Override
    public void validate(INIModelParser.ParsedModel model, LinterSchema schema, ValidationResult result, java.io.File baseDirectory) {
        ValidationRule rule = schema.getValidationRule("file_paths");
        if (rule == null || !rule.isEnabled()) return;

        // An aliased line ("alias = path") is a path; only a bare line can be a declaration
        Set<Integer> aliasLines = aliasedPathLines(model);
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

            if (!aliasLines.contains(lineNumber) && ExpressionLanguage.isBareName(filePath)) {
                // The engine reads a bare line that can be a name as a declared input,
                // whatever is on disk
                ValidationRule note = schema.getValidationRule("declared_input");
                if (note == null || note.isEnabled()) {
                    result.addIssue(lineNumber,
                                  "'" + filePath + "' declares an input to be supplied before a run; to read a file"
                                      + " of that name, write './" + filePath + "'",
                                  note != null ? note.getSeverity() : ValidationRule.Severity.NOTE, "declared_input");
                }
            } else if (!fileExists(filePath, baseDirectory)) {
                result.addIssue(lineNumber,
                              "Input file does not exist: " + filePath,
                              rule.getSeverity(), "file_not_found");
            } else {
                checkColumnNames(filePath, lineNumber, schema, baseDirectory, result);
            }
        }
        checkInputNames(model, schema, baseDirectory, result);
    }

    /** "alias =" with no path, by line: the engine reads it as the bare line "alias". */
    /**
     * The lines that give a path an alias ({@code alias = path}). Read from the lines
     * themselves: two aliases that sanitise alike share one entry in the parsed
     * model's alias map, which would lose the earlier line.
     */
    private static Set<Integer> aliasedPathLines(INIModelParser.ParsedModel model) {
        Set<Integer> lines = new HashSet<>();
        INIModelParser.Section data = model.getSections().get("data");
        if (data != null) {
            for (INIModelParser.Property property : data.getAllProperties()) {
                if (!property.getValue().isEmpty()) {
                    lines.add(property.getLineNumber());
                }
            }
        }
        return lines;
    }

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
        Map<Integer, String> emptyAliases = emptyAliases(model);
        Map<String, SourceName> firstByName = new HashMap<>();
        for (INIModelParser.ListEntry raw : model.getInputFileEntries()) {
            String bareForm = raw.text().isEmpty() ? emptyAliases.get(raw.lineNumber()) : null;
            INIModelParser.ListEntry entry = bareForm != null ? new INIModelParser.ListEntry(bareForm, raw.lineNumber()) : raw;
            String path = entry.text();
            // An aliased file's own name is one nobody need use: two of those may collide
            String alias = bareForm != null ? null : aliasByLine.get(entry.lineNumber());
            boolean declaration = alias == null && ExpressionLanguage.isBareName(path);
            if (path.isEmpty() || declaration || !fileExists(path, baseDirectory)) {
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

    /**
     * Warns when two columns of the file have the same name once sanitised (as
     * {@code Flow} and {@code FLOW} do): a reference to it is ambiguous, and the engine
     * refuses it. Headers are read once per file version, and the file is looked at
     * again only once the existence cache's timeout has passed.
     */
    private void checkColumnNames(String filePath, int lineNumber, LinterSchema schema,
                                  java.io.File baseDirectory, ValidationResult result) {
        ValidationRule rule = schema.getValidationRule("column_name_collision");
        if (rule != null && !rule.isEnabled()) {
            return;
        }
        String collision = columnCollision(filePath, baseDirectory);
        if (collision != null) {
            result.addIssue(lineNumber,
                          "Two columns of " + filePath + " are both named '" + collision
                              + "' once sanitised; a reference to it is ambiguous",
                          rule != null ? rule.getSeverity() : ValidationRule.Severity.WARNING,
                          "column_name_collision");
        }
    }

    /** The first sanitised column name the file holds twice, or null. */
    private String columnCollision(String filePath, java.io.File baseDirectory) {
        Path resolved;
        try {
            Path contextDir = baseDirectory != null ? baseDirectory.toPath() : Paths.get(".");
            resolved = KalixPath.parse(filePath).resolve(contextDir);
        } catch (IllegalArgumentException | KalixPathResolutionException e) {
            return null;
        }
        long now = System.currentTimeMillis();
        ColumnCheck cached = columnCache.get(resolved);
        if (cached != null && now - cached.checkedAt() < cacheTimeout) {
            return cached.collision();
        }
        long modified = resolved.toFile().lastModified();
        if (cached != null && cached.lastModified() == modified) {
            columnCache.put(resolved, new ColumnCheck(modified, cached.collision(), now));
            return cached.collision();
        }
        String collision = null;
        String fileName = resolved.getFileName() != null ? resolved.getFileName().toString() : filePath;
        for (DataSourceHeaderReader reader : HEADER_READERS) {
            // A file with no extension is plain CSV to the engine (ADR-0021 §2)
            if (reader.canRead(fileName) || (reader instanceof CsvHeaderReader && fileName.indexOf('.') < 0)) {
                try {
                    Set<String> seen = new HashSet<>();
                    // CSV names as the engine reads them: quotes honoured, none for a headerless file
                    List<String> names = reader instanceof CsvHeaderReader
                        ? EngineCsvHeader.columnNames(resolved.toFile())
                        : reader.readSeriesNames(resolved.toFile());
                    for (String name : names) {
                        if (!seen.add(name)) {
                            collision = name;
                            break;
                        }
                    }
                } catch (IOException | RuntimeException e) {
                    collision = null; // unreadable headers are the engine's to report
                }
                break;
            }
        }
        columnCache.put(resolved, new ColumnCheck(modified, collision, now));
        return collision;
    }

    private record ColumnCheck(long lastModified, String collision, long checkedAt) {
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

        if (lastCheck != null && (now - lastCheck) < cacheTimeout) {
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