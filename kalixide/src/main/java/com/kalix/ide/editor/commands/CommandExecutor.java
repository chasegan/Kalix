package com.kalix.ide.editor.commands;

import com.kalix.ide.linter.parsing.IniSyntax;
import com.kalix.ide.linter.parsing.INIModelParser;
import com.kalix.ide.linter.parsing.IniContinuation;
import com.kalix.ide.linter.utils.ValidationUtils;
import com.kalix.ide.model.NodeInsertionPoint;
import com.kalix.ide.model.SectionSplice;
import com.kalix.ide.model.NodeSectionLocator;
import com.kalix.ide.utils.DialogUtils;
import com.kalix.ide.utils.EngineNames;
import com.kalix.ide.utils.Name;
import org.fife.ui.rsyntaxtextarea.RSyntaxTextArea;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import javax.swing.JFrame;
import javax.swing.SwingUtilities;
import java.util.ArrayList;
import java.util.Collection;
import java.util.Comparator;
import java.util.HashSet;
import java.util.List;
import java.util.Locale;
import java.util.Set;
import java.util.function.IntConsumer;
import java.util.function.Supplier;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/**
 * Executes editor commands and provides high-level operations.
 * All operations work with RSyntaxTextArea's built-in undo system.
 */
public class CommandExecutor {

    private static final Logger logger = LoggerFactory.getLogger(CommandExecutor.class);

    // An alias the engine reads unchanged in a data.<alias>. reference (a leading digit is fine)
    private static final Pattern ALIAS = Pattern.compile("[A-Za-z0-9_]+");
    private static final String ALIAS_RULE = "use letters, digits and underscores";

    private final RSyntaxTextArea editor;
    private final JFrame parentFrame;
    private final java.util.function.Consumer<java.util.List<com.kalix.ide.editor.EnhancedTextEditor.LineReplacement>> replacementApplier;

    public CommandExecutor(RSyntaxTextArea editor, JFrame parentFrame,
                          java.util.function.Consumer<java.util.List<com.kalix.ide.editor.EnhancedTextEditor.LineReplacement>> replacementApplier) {
        this.editor = editor;
        this.parentFrame = parentFrame;
        this.replacementApplier = replacementApplier;
    }

    /**
     * Renames a node throughout the document.
     * Finds all legitimate references and renames them atomically (single undo).
     * This includes: node headers, downstream references, output references,
     * and node references within function expressions.
     *
     * @param oldName       The current node name
     * @param newName       The new node name
     * @param parsedModel   The parsed model for finding references
     * @return true if rename was successful, false if cancelled or failed
     */
    public boolean renameNode(String oldName, String newName, INIModelParser.ParsedModel parsedModel) {
        String trimmed = newName == null ? "" : newName.trim();
        return applyRename("rename node", "node '" + oldName + "'",
            () -> {
                if (trimmed.isEmpty()) {
                    return "New name cannot be empty";
                }
                if (!EngineNames.isValidNodeName(trimmed)) {
                    return EngineNames.NODE_NAME_RULE;
                }
                // A change of case alone is a rename of the same node, not a clash.
                Name renamed = Name.of(trimmed);
                boolean taken = parsedModel.getAllNodeSections().stream()
                    .map(INIModelParser.NodeSection::getNodeName)
                    .anyMatch(name -> name.equals(renamed) && !name.equals(Name.of(oldName)));
                if (taken) {
                    return "A node named '" + trimmed + "' already exists";
                }
                return null;
            },
            () -> findNodeReferences(editor.getText(), oldName, trimmed, parsedModel),
            count -> logger.info("Renamed node '{}' to '{}' ({} references updated)", oldName, trimmed, count));
    }

    /**
     * Renames an input file path throughout the document.
     * Finds all legitimate references and renames them atomically (single undo).
     * This includes: the file path in [data], and all data.{alias}.* references
     * in property values and output references.
     *
     * @param oldPath     The current input file path
     * @param newPath     The new input file path
     * @param parsedModel The parsed model for finding references
     * @return true if rename was successful, false if cancelled or failed
     */
    public boolean renameInputFile(String oldPath, String newPath, INIModelParser.ParsedModel parsedModel) {
        String trimmed = newPath == null ? "" : newPath.trim();
        return applyRename("rename input file", "input file '" + oldPath + "'",
            () -> {
                if (trimmed.isEmpty()) {
                    return "New path cannot be empty";
                }
                // Paths are compared ignoring case, as the engine compares [data] entries.
                boolean taken = parsedModel.getInputFileLineNumbers().keySet().stream()
                    .anyMatch(path -> path.equalsIgnoreCase(trimmed) && !path.equalsIgnoreCase(oldPath));
                if (taken) {
                    return "Input file '" + trimmed + "' already exists";
                }
                return null;
            },
            () -> findInputFileReferences(editor.getText(), oldPath, trimmed, parsedModel),
            count -> {
                String oldFileSanitised = EngineNames.sanitizeFileName(oldPath);
                String newFileSanitised = EngineNames.sanitizeFileName(trimmed);
                logger.info("Renamed input file '{}' to '{}' (alias: {} -> {}, {} references updated)",
                    oldPath, trimmed, oldFileSanitised, newFileSanitised, count);
            });
    }

    /**
     * Renames an input file alias throughout the document.
     * Finds all legitimate references and renames them atomically (single undo).
     * This includes: the file path in [data], and all data.{alias}.* references
     * in property values and output references.
     *
     * <p>The alias is a name the modeller defines: letters, digits and underscores, as
     * the engine reads it in a {@code data.<alias>.} reference, and it is written as typed, in the declaration and in every reference. It is
     * compared ignoring case, so a change of case alone conforms every spelling.</p>
     *
     * @param oldAlias    The current input file alias
     * @param newAlias    The new input file alias
     * @param parsedModel The parsed model for finding references
     * @return the alias as written, or null if the rename was refused or failed
     */
    public String renameInputFileAlias(String oldAlias, String newAlias, INIModelParser.ParsedModel parsedModel) {
        String trimmed = newAlias == null ? "" : newAlias.trim();
        boolean renamed = applyRename("rename input file", "input file '" + oldAlias + "'",
            () -> {
                if (trimmed.isEmpty()) {
                    return "New alias cannot be empty";
                }
                if (!ALIAS.matcher(trimmed).matches()) {
                    return "'" + trimmed + "' is not a valid alias (" + ALIAS_RULE + ")";
                }
                if (aliasTaken(EngineNames.sanitize(trimmed), oldAlias, parsedModel)) {
                    return "An input named '" + trimmed + "' already exists (names are not case sensitive)";
                }
                return null;
            },
            () -> findInputFileAliasReferences(editor.getText(), oldAlias, trimmed, parsedModel),
            count -> logger.info("Renamed input file alias '{}' to '{}' ({} references updated)",
                        oldAlias, trimmed, count));
        return renamed ? trimmed : null;
    }

    /**
     * Whether another input already has the source name {@code newKey}: another alias, or
     * a file the engine names after its file name. The aliased file itself is no clash.
     */
    private static boolean aliasTaken(String newKey, String oldAlias, INIModelParser.ParsedModel parsedModel) {
        String oldKey = EngineNames.sanitize(oldAlias);
        if (newKey.equals(oldKey)) {
            return false;
        }
        if (parsedModel.getInputFileAliases().containsKey(newKey)) {
            return true;
        }
        String ownPath = parsedModel.getInputFileAliases().get(oldKey);
        for (String path : parsedModel.getInputFiles()) {
            if (!path.isEmpty() && !path.equalsIgnoreCase(ownPath) && EngineNames.sanitizeFileName(path).equals(newKey)) {
                return true;
            }
        }
        return false;
    }

    /**
     * Renames an input file to use a new alias throughout the document.
     * Finds all legitimate references and renames them atomically (single undo).
     * This includes: the file path in [data], and all data.{alias}.* references
     * in property values and output references.
     *
     * <p>As in {@link #renameInputFileAlias}, the alias takes letters, digits and underscores
     * and is written as typed; it is compared ignoring case.</p>
     *
     * @param oldPath    The current input file path
     * @param newAlias    The new input file alias
     * @param parsedModel The parsed model for finding references
     * @return true if rename was successful, false if cancelled or failed
     */
    public boolean addInputFileAlias(String oldPath, String newAlias, INIModelParser.ParsedModel parsedModel) {
        String trimmed = newAlias == null ? "" : newAlias.trim();
        return applyRename("rename input file", "input file '" + oldPath + "'",
            () -> {
                if (trimmed.isEmpty()) {
                    return "New alias cannot be empty";
                }
                if (!ALIAS.matcher(trimmed).matches()) {
                    return "'" + trimmed + "' is not a valid alias (" + ALIAS_RULE + ")";
                }
                if (aliasTakenForFile(EngineNames.sanitize(trimmed), oldPath, parsedModel)) {
                    return "An input named '" + trimmed + "' already exists (names are not case sensitive)";
                }
                return null;
            },
            () -> findInputFileReferencesAddAlias(editor.getText(), oldPath, trimmed, parsedModel),
            count -> logger.info("Added alias '{}' to input file '{}' ({} references updated)",
                        trimmed, oldPath, count));
    }

    /**
     * Whether another input already has the source name {@code newKey}: an alias, or another
     * file the engine names after its file name. The file being aliased is no clash.
     */
    private static boolean aliasTakenForFile(String newKey, String ownPath, INIModelParser.ParsedModel parsedModel) {
        if (parsedModel.getInputFileAliases().containsKey(newKey)) {
            return true;
        }
        for (String path : parsedModel.getInputFiles()) {
            if (!path.isEmpty() && !path.equalsIgnoreCase(ownPath) && EngineNames.sanitizeFileName(path).equals(newKey)) {
                return true;
            }
        }
        return false;
    }

    /**
     * Shared skeleton for the rename operations: validate, find references, apply atomically as a
     * single undo, and log — with uniform "no references" / failure error dialogs. Only the three
     * variable steps are supplied by each caller.
     *
     * @param renameVerb   phrase for the failure dialog ("Failed to &lt;renameVerb&gt;") and error log
     * @param noRefEntity  entity phrase for the "No references found for &lt;noRefEntity&gt;" dialog
     * @param validate     returns an error message to show and abort, or {@code null} to proceed
     * @param finder       produces the range-anchored replacements (called only if validation passed)
     * @param logSuccess   logs the successful rename, given the number of references updated
     * @return true if the rename was applied, false if it was rejected or failed
     */
    private boolean applyRename(String renameVerb, String noRefEntity,
                                Supplier<String> validate,
                                Supplier<List<TextReplacement>> finder,
                                IntConsumer logSuccess) {
        try {
            String error = validate.get();
            if (error != null) {
                showError(error);
                return false;
            }

            List<TextReplacement> replacements = finder.get();
            if (replacements.isEmpty()) {
                showError("No references found for " + noRefEntity);
                return false;
            }

            // Apply all replacements as a single atomic undo operation.
            applyReplacements(replacements);

            logSuccess.accept(replacements.size());
            return true;

        } catch (Exception e) {
            logger.error("Error during {}", renameVerb, e);
            showError("Failed to " + renameVerb + ": " + e.getMessage());
            return false;
        }
    }

    /**
     * Finds all legitimate references to a node, each anchored to the exact column
     * range of the match so that replacement cannot touch look-alike text elsewhere
     * on the line (keys, comments, other names sharing a substring).
     *
     * @param text        The current document text
     * @param oldName     The node to find references for
     * @param newName     The new name to replace with
     * @param parsedModel The parsed model
     * @return List of range-anchored text replacements to perform
     */
    List<TextReplacement> findNodeReferences(String text, String oldName, String newName,
                                             INIModelParser.ParsedModel parsedModel) {
        List<TextReplacement> replacements = new ArrayList<>();
        String[] lines = text.split("\n", -1);

        // Names match ignoring case, as the engine resolves them, so every spelling of the
        // name is renamed; only the name is replaced, never a prefix or key around it.

        // 1. Rename the node section header: [node.OldName] -> [node.NewName]
        NodeSectionLocator.NodeSection header = NodeSectionLocator.find(text, oldName);
        int nameAt = header != null ? NodeSectionLocator.headerNameOffset(text, header) : -1;
        if (nameAt >= 0) {
            int lineIndex = lineIndexOf(text, nameAt);
            replacements.add(new TextReplacement(lineIndex + 1, nameAt - lineStartOf(text, nameAt),
                header.nodeName(), newName));
        } else {
            logger.warn("Node section 'node.{}' not found in the text", oldName);
        }

        // 2. Downstream links (ds_1, ds_2, ...) and regulated pathways name the node bare
        Pattern bareName = Pattern.compile("(?<![A-Za-z0-9_.])" + Pattern.quote(oldName) + "(?![A-Za-z0-9_.])",
            Pattern.CASE_INSENSITIVE);
        Name oldNode = Name.of(oldName);
        for (INIModelParser.NodeSection section : parsedModel.getAllNodeSections()) {
            for (INIModelParser.Property prop : section.getAllProperties()) {
                if (ValidationUtils.isDsNodeParam(prop.getKey().folded())) {
                    if (Name.of(prop.getValue().trim()).equals(oldNode)) {
                        addValueSpanReplacement(replacements, lines, prop, oldNode, newName);
                    }
                } else if (prop.getKey().is(REGULATED_KEY) && bareName.matcher(prop.getValue()).find()) {
                    addValueMatches(replacements, lines, prop, bareName, newName);
                }
            }
        }

        // 3. Output references: node.NodeName.property, stored apart from section properties
        Pattern nodeRefPattern = Pattern.compile("(?<=\\bnode\\.)" + Pattern.quote(oldName) + "(?=\\.)",
            Pattern.CASE_INSENSITIVE);
        for (INIModelParser.ListEntry outputRef : parsedModel.getOutputReferenceEntries()) {
            // Match: node.OldName.anything (every occurrence, each on its own line)
            if (nodeRefPattern.matcher(outputRef.text()).find()) {
                addPatternMatches(replacements, lines, outputRef.lineNumber(), 0, nodeRefPattern, newName);
            }
        }

        // 4. node.NodeName.property in expressions: node, [var.*], [ras.*] and [fn] values
        for (INIModelParser.Section section : parsedModel.getAllSections()) {
            if (section.getName().is("data")) continue;

            for (INIModelParser.Property prop : section.getAllProperties()) {
                if (nodeRefPattern.matcher(prop.getValue()).find()) {
                    addValueMatches(replacements, lines, prop, nodeRefPattern, newName);
                }
            }
        }

        return replacements;
    }

    private static final String REGULATED_KEY = "regulated";

    /** The 0-based index of the line holding {@code offset}. */
    private static int lineIndexOf(String text, int offset) {
        int count = 0;
        for (int i = 0; i < offset; i++) {
            if (text.charAt(i) == '\n') {
                count++;
            }
        }
        return count;
    }

    /** The offset at which the line holding {@code offset} starts. */
    private static int lineStartOf(String text, int offset) {
        return text.lastIndexOf('\n', offset - 1) + 1;
    }

    /**
     * Finds all legitimate references to an input file.
     *
     * @param text        The current document text
     * @param oldPath     The old file path
     * @param newPath     The new file path
     * @param parsedModel The parsed model
     * @return List of range-anchored text replacements to perform
     */
    List<TextReplacement> findInputFileReferences(String text, String oldPath, String newPath,
                                                  INIModelParser.ParsedModel parsedModel) {
        List<TextReplacement> replacements = new ArrayList<>();
        String[] lines = text.split("\n", -1);
        String oldPathSanitised = EngineNames.sanitizeFileName(oldPath);
        String newPathSanitised = EngineNames.sanitizeFileName(newPath);

        // 1. Replace the input file path in [data] section
        addInputsLinePathReplacement(replacements, lines, parsedModel, oldPath, newPath);

        // 2 & 3. Rewrite data.{name}.* references in property values and output references
        addDataReferenceReplacements(replacements, lines, parsedModel, oldPathSanitised, newPathSanitised);

        return replacements;
    }

    /**
     * Finds all references to an input file, converting it to aliased form.
     *
     * @param text        The current document text
     * @param oldPath     The old file path
     * @param newAlias    The new alias (already engine-sanitised)
     * @param parsedModel The parsed model
     * @return List of range-anchored text replacements to perform
     */
    List<TextReplacement> findInputFileReferencesAddAlias(String text, String oldPath, String newAlias,
                                                          INIModelParser.ParsedModel parsedModel) {
        List<TextReplacement> replacements = new ArrayList<>();
        String[] lines = text.split("\n", -1);
        String oldPathSanitised = EngineNames.sanitizeFileName(oldPath);

        // 1. Replace the input file path in [data] section with alias = path format
        addInputsLinePathReplacement(replacements, lines, parsedModel, oldPath, newAlias + " = " + oldPath);

        // 2 & 3. Rewrite data.{name}.* references in property values and output references
        addDataReferenceReplacements(replacements, lines, parsedModel, oldPathSanitised, newAlias);

        return replacements;
    }

    /**
     * Finds all legitimate references to an input file alias.
     *
     * @param text        The current document text
     * @param oldAlias    The old file alias
     * @param newAlias    The new file alias
     * @param parsedModel The parsed model
     * @return List of range-anchored text replacements to perform
     */
    List<TextReplacement> findInputFileAliasReferences(String text, String oldAlias, String newAlias,
                                                       INIModelParser.ParsedModel parsedModel) {
        List<TextReplacement> replacements = new ArrayList<>();
        String[] lines = text.split("\n", -1);
        String oldAliasSanitised = EngineNames.sanitize(oldAlias);

        // 1. Replace the alias key on its "alias = path" line in the [data] section.
        // Anchored to the key position so a path that happens to contain the alias
        // text is never rewritten.
        Integer inputLineNumber = parsedModel.getInputFileAliasLineNumbers().get(oldAliasSanitised);
        String aliasLine = inputLineNumber != null ? lineAt(lines, inputLineNumber) : null;
        if (aliasLine != null) {
            Matcher keyMatcher = Pattern.compile("^\\s*(" + Pattern.quote(oldAlias) + ")\\s*=", Pattern.CASE_INSENSITIVE)
                .matcher(aliasLine);
            if (keyMatcher.find()) {
                replacements.add(new TextReplacement(
                        inputLineNumber,
                        keyMatcher.start(1),
                        keyMatcher.group(1),
                        newAlias
                ));
            } else {
                logger.warn("Alias key '{}' not found on line {}", oldAlias, inputLineNumber);
            }
        } else {
            logger.warn("Input file alias '{}' not found in parsed model", oldAlias);
        }

        // 2 & 3. Rewrite data.{alias}.* references, written as the alias is
        addDataReferenceReplacements(replacements, lines, parsedModel, oldAliasSanitised, newAlias);

        return replacements;
    }

    /**
     * Adds the replacement of an input file path on its [data] line, anchored to
     * the exact position of the path text (searched backwards so the path portion of
     * an "alias = path" line is matched, never the alias).
     */
    private void addInputsLinePathReplacement(List<TextReplacement> replacements, String[] lines,
                                              INIModelParser.ParsedModel parsedModel,
                                              String oldPath, String newText) {
        Integer inputLineNumber = parsedModel.getInputFileLineNumbers().get(oldPath);
        String inputLine = inputLineNumber != null ? lineAt(lines, inputLineNumber) : null;
        if (inputLine == null) {
            logger.warn("Input file path '{}' not found in parsed model", oldPath);
            return;
        }
        int end = commentStartColumn(inputLine);
        int column = inputLine.lastIndexOf(oldPath, end - oldPath.length());
        if (column >= 0) {
            replacements.add(new TextReplacement(inputLineNumber, column, oldPath, newText));
        } else {
            logger.warn("Input file path '{}' not found on line {}", oldPath, inputLineNumber);
        }
    }

    /**
     * Adds range-anchored replacements for every {@code data.<oldName>.} reference in
     * node property values and output references.
     */
    private void addDataReferenceReplacements(List<TextReplacement> replacements, String[] lines,
                                              INIModelParser.ParsedModel parsedModel,
                                              String oldNameSanitised, String newName) {
        // In any case, as the engine resolves it; only the name is replaced.
        Pattern dataRefPattern = Pattern.compile("(?<=\\bdata\\.)" + Pattern.quote(oldNameSanitised) + "(?=\\.)",
            Pattern.CASE_INSENSITIVE);

        // Property values (e.g., data.patterns_csv.by_name.pattern_1 in node, var, ras and fn expressions)
        for (INIModelParser.Section section : parsedModel.getAllSections()) {
            if (section.getName().is("data")) continue;

            for (INIModelParser.Property prop : section.getAllProperties()) {
                // Check if this property value contains a reference to the old name
                if (dataRefPattern.matcher(prop.getValue()).find()) {
                    addValueMatches(replacements, lines, prop, dataRefPattern, newName);
                }
            }
        }

        // Output references: data.{name}.*
        for (INIModelParser.ListEntry outputRef : parsedModel.getOutputReferenceEntries()) {
            if (dataRefPattern.matcher(outputRef.text()).find()) {
                addPatternMatches(replacements, lines, outputRef.lineNumber(), 0, dataRefPattern, newName);
            }
        }
    }

    /**
     * Adds a replacement for a property whose entire (trimmed) value is the old name
     * in any case (e.g. {@code ds_1 = oldName}), anchored to the value span: after the first
     * {@code =} (or on a continuation line), before any inline comment, whitespace-trimmed.
     * The key and any comment are untouchable by construction.
     */
    private void addValueSpanReplacement(List<TextReplacement> replacements, String[] lines,
                                         INIModelParser.Property prop, Name oldName, String newName) {
        for (int lineNumber = prop.getLineNumber(); lineNumber <= prop.getLastLineNumber(); lineNumber++) {
            String line = lineAt(lines, lineNumber);
            int from = valueStartColumn(line, lineNumber == prop.getLineNumber());
            if (from < 0) {
                return;
            }
            int end = commentStartColumn(line);
            while (from < end && IniSyntax.isWhiteSpace(line.charAt(from))) {
                from++;
            }
            while (end > from && IniSyntax.isWhiteSpace(line.charAt(end - 1))) {
                end--;
            }
            if (from < end) {
                String value = line.substring(from, end);
                if (Name.of(value).equals(oldName)) {
                    replacements.add(new TextReplacement(lineNumber, from, value, newName));
                }
                return;
            }
        }
    }

    /**
     * Adds one range-anchored replacement per match of {@code pattern} in a property's
     * value: after the first {@code =}, then every continuation line, each up to any
     * inline comment.
     */
    private void addValueMatches(List<TextReplacement> replacements, String[] lines,
                                 INIModelParser.Property prop, Pattern pattern, String newText) {
        for (int lineNumber = prop.getLineNumber(); lineNumber <= prop.getLastLineNumber(); lineNumber++) {
            int from = valueStartColumn(lineAt(lines, lineNumber), lineNumber == prop.getLineNumber());
            if (from < 0) {
                return;
            }
            addPatternMatches(replacements, lines, lineNumber, from, pattern, newText);
        }
    }

    /** Where a value starts on its line: after the first {@code =} on the key line; -1 if none. */
    private static int valueStartColumn(String line, boolean keyLine) {
        if (line == null) {
            return -1;
        }
        if (!keyLine) {
            return 0;
        }
        int eq = line.indexOf('=');
        return eq < 0 ? -1 : eq + 1;
    }

    /**
     * Adds one range-anchored replacement per match of {@code pattern} on the given
     * line, from column {@code from} up to any inline comment.
     */
    private void addPatternMatches(List<TextReplacement> replacements, String[] lines, int lineNumber,
                                   int from, Pattern pattern, String newText) {
        String line = lineAt(lines, lineNumber);
        if (line == null) {
            return;
        }
        int end = commentStartColumn(line);
        if (from >= end) {
            return;
        }
        Matcher matcher = pattern.matcher(line).region(from, end);
        while (matcher.find()) {
            replacements.add(new TextReplacement(lineNumber, matcher.start(), matcher.group(), newText));
        }
    }

    /**
     * Returns the raw text of a 1-based line number, or {@code null} if out of range.
     */
    private static String lineAt(String[] lines, int lineNumber) {
        int index = lineNumber - 1;
        return (index >= 0 && index < lines.length) ? lines[index] : null;
    }

    /**
     * Returns the column where an inline comment ({@code #}) starts on
     * the line, or the line length if there is none. Mirrors
     * {@code INIModelParser.removeComments}, so ranges computed here address the same
     * region the parser read values from.
     */
    private static int commentStartColumn(String line) {
        int at = IniSyntax.commentStart(line);
        return at < 0 ? line.length() : at;
    }

    /**
     * Converts range-anchored {@link TextReplacement}s to editor
     * {@link com.kalix.ide.editor.EnhancedTextEditor.LineReplacement}s and applies
     * them as a single atomic undo operation.
     */
    private void applyReplacements(List<TextReplacement> replacements) {
        List<com.kalix.ide.editor.EnhancedTextEditor.LineReplacement> lineReplacements = new ArrayList<>();
        for (TextReplacement replacement : replacements) {
            lineReplacements.add(new com.kalix.ide.editor.EnhancedTextEditor.LineReplacement(
                    replacement.getLineNumber(),
                    replacement.getStartColumn(),
                    replacement.getOldText(),
                    replacement.getNewText()
            ));
        }
        replacementApplier.accept(lineReplacements);
    }

    /**
     * Inserts text at the current cursor position.
     *
     * @param text The text to insert
     */
    public void insertTextAtCursor(String text) {
        try {
            int caretPos = editor.getCaretPosition();
            editor.insert(text, caretPos);
            logger.debug("Inserted {} characters at position {}", text.length(), caretPos);
        } catch (Exception e) {
            logger.error("Error inserting text at cursor", e);
            showError("Failed to insert text: " + e.getMessage());
        }
    }

    /**
     * Inserts a new node template from a map right-click: the node's {@code loc} is the
     * clicked world location, while its <em>section</em> goes below the last selected
     * node (or at the bottom when nothing is selected). Text position is the logical
     * calculation sequence, not a geographic statement, so the two are independent.
     *
     * @param nodeType          The template key (e.g. "gr4j", "storage")
     * @param worldX            The map x-coordinate to insert into the template's {@code loc}
     * @param worldY            The map y-coordinate to insert into the template's {@code loc}
     * @param selectedNodeNames The currently selected nodes (may be empty or null)
     * @return true if the template was inserted, false on failure
     */
    public String insertNodeTemplateAtLocation(String nodeType, double worldX, double worldY,
                                                java.util.Collection<String> selectedNodeNames,
                                                com.kalix.ide.model.ModelLink spliceLink) {
        try {
            if (spliceLink != null) {
                return insertNodeIntoLink(nodeType, worldX, worldY, spliceLink);
            }
            String text = editor.getText();
            String uniqueName = uniqueNodeName(nodeType, text);
            String templateText = buildTemplateText(nodeType, uniqueName, worldX, worldY);

            // A single selected node auto-links to the new one: the first free ds_N in the
            // upstream node's section gets the new node's name. Computed before any edit;
            // both edits land in one atomic block below.
            String autoLinkFrom = selectedNodeNames != null && selectedNodeNames.size() == 1
                ? selectedNodeNames.iterator().next() : null;
            TextEdit dsEdit = autoLinkFrom != null
                ? dsLineInsertion(text, autoLinkFrom, uniqueName) : null;
            if (autoLinkFrom != null && dsEdit == null) {
                // Stale selection (node no longer in the text): insert without the link.
                logger.warn("Auto-link skipped: no section found for selected node '{}'", autoLinkFrom);
            }

            editor.beginAtomicEdit();
            try {
                if (dsEdit != null) {
                    applyEdit(dsEdit);
                }
                // Recompute on the post-ds text so the splice offsets are current.
                String current = editor.getText();
                applySplice(current, NodeInsertionPoint.forSelection(current, selectedNodeNames), templateText);
            } finally {
                editor.endAtomicEdit();
            }
            logger.info("Inserted node template '{}' as '{}' at ({}, {}){}", nodeType, uniqueName,
                worldX, worldY, dsEdit != null ? " linked from '" + autoLinkFrom + "'" : "");
            return uniqueName;
        } catch (Exception e) {
            logger.error("Error inserting node template", e);
            showError("Failed to insert node template: " + e.getMessage());
            return null;
        }
    }

    /**
     * Inserts a new node <em>into</em> the selected link, atomically: the upstream node's
     * {@code ds_N} that pointed at the old downstream node is re-pointed at the new node,
     * and the new node's template gains its own {@code ds_1} (first free) to the old
     * downstream — so the new node now sits on the flow path the link described. The new
     * section lands below the upstream node's.
     *
     * @return the new node's name, or null if the link's {@code ds_} property could not be
     *         found (in which case nothing was changed)
     */
    private String insertNodeIntoLink(String nodeType, double worldX, double worldY,
                                      com.kalix.ide.model.ModelLink link) throws Exception {
        String upstream = link.getUpstreamTerminus();
        String downstream = link.getDownstreamTerminus();
        String text = editor.getText();
        String uniqueName = uniqueNodeName(nodeType, text);

        TextEdit reassign = dsValueReassignment(text, upstream, downstream, uniqueName);
        if (reassign == null) {
            showError("Cannot insert into this link: no ds_ property from '" + upstream
                + "' to '" + downstream + "' was found.");
            return null;
        }

        String body = buildTemplateText(nodeType, uniqueName, worldX, worldY);
        String templateText = body + "\nds_" + firstFreeDsIndex(body) + " = " + downstream;

        editor.beginAtomicEdit();
        try {
            applyEdit(reassign);
            // Recompute on the post-reassignment text so the splice offsets are current.
            String current = editor.getText();
            applySplice(current,
                NodeInsertionPoint.forSelection(current, java.util.List.of(upstream)), templateText);
        } finally {
            editor.endAtomicEdit();
        }
        logger.info("Inserted node '{}' into link {} -> {}", uniqueName, upstream, downstream);
        return uniqueName;
    }

    /**
     * Links two existing nodes as one atomic edit; see {@link #linkEdit}. Whether the link
     * is sensible (self-link, duplicate, loop) is the caller's concern. Definition order is
     * not repaired: a target defined above its source is left for the linter (per
     * ADR-0005 §2.1).
     *
     * @return false if the upstream node has no section, in which case nothing changed
     */
    public boolean addLink(String upstream, String downstream, int maxOutlet) {
        try {
            TextEdit edit = linkEdit(editor.getText(), upstream, downstream, maxOutlet);
            if (edit == null) {
                logger.warn("Link skipped: no section found for upstream node '{}'", upstream);
                return false;
            }
            editor.beginAtomicEdit();
            try {
                applyEdit(edit);
            } finally {
                editor.endAtomicEdit();
            }
            logger.info("Linked {} -> {}", upstream, downstream);
            return true;
        } catch (Exception e) {
            logger.error("Error adding link", e);
            showError("Failed to add link: " + e.getMessage());
            return false;
        }
    }

    /**
     * Puts the nodes in a cluster, moving them from any they were in (the map's {@code Add to}).
     *
     * @return false if the name is invalid (reported) or nothing needed changing
     */
    public boolean addToCluster(Collection<String> nodes, String cluster) {
        String name = cluster == null ? "" : cluster.trim();
        return applyClusterEdit(ClusterEdits.nameError(name), () -> ClusterEdits.add(editor.getText(), nodes, name));
    }

    /**
     * Puts the nodes in the cluster named {@code typed} (the map's {@code Create cluster…}).
     *
     * @return false if the name is invalid (reported) or nothing needed changing
     */
    public boolean createCluster(Collection<String> nodes, String typed) {
        String name = typed == null ? "" : typed.trim();
        return applyClusterEdit(ClusterEdits.nameError(name), () -> ClusterEdits.create(editor.getText(), nodes, name));
    }

    /**
     * Takes the nodes out of their clusters.
     *
     * @return false if nothing needed changing
     */
    public boolean removeFromCluster(Collection<String> nodes) {
        return applyClusterEdit(null, () -> ClusterEdits.remove(editor.getText(), nodes));
    }

    /**
     * Renames a cluster; renaming to an existing name merges the two.
     *
     * @return false if the name is invalid (reported) or nothing needed changing
     */
    public boolean renameCluster(String oldName, String newName) {
        String name = newName == null ? "" : newName.trim();
        return applyClusterEdit(ClusterEdits.nameError(name), () -> ClusterEdits.rename(editor.getText(), oldName, name));
    }

    /**
     * Takes every member out of the named clusters; the nodes stay.
     *
     * @return false if nothing needed changing
     */
    public boolean disbandClusters(Collection<String> clusters) {
        return applyClusterEdit(null, () -> ClusterEdits.disband(editor.getText(), clusters));
    }

    /**
     * The one place cluster edits are applied: back to front, so earlier offsets stay
     * valid, as one atomic edit, so one undo restores the text. An edit with nothing to
     * do leaves no undo step.
     *
     * @param nameError what is wrong with the name to report and refuse, or {@code null}
     * @param finder    computes the edits against the current text
     */
    private boolean applyClusterEdit(String nameError, Supplier<List<TextEdit>> finder) {
        if (nameError != null) {
            showError(nameError);
            return false;
        }
        try {
            List<TextEdit> edits = new ArrayList<>(finder.get());
            if (edits.isEmpty()) {
                return false;
            }
            edits.sort(Comparator.comparingInt(TextEdit::start).reversed());
            editor.beginAtomicEdit();
            try {
                for (TextEdit edit : edits) {
                    applyEdit(edit);
                }
            } finally {
                editor.endAtomicEdit();
            }
            return true;
        } catch (Exception e) {
            logger.error("Error editing clusters", e);
            showError("Failed to edit clusters: " + e.getMessage());
            return false;
        }
    }

    /**
     * Inserts a new node template from the text-editor context menu: the section goes
     * relative to the caret (see {@link NodeInsertionPoint}), at the given world
     * location — typically the centre of the map view, since a text-editor invocation
     * knows no click location.
     *
     * @param nodeType The template key (e.g. "gr4j", "storage")
     * @param worldX   The map x-coordinate to insert into the template's {@code loc}
     * @param worldY   The map y-coordinate to insert into the template's {@code loc}
     * @return true if the template was inserted, false on failure
     */
    public String insertNodeTemplateNearCursor(String nodeType, double worldX, double worldY) {
        try {
            String text = editor.getText();
            String uniqueName = uniqueNodeName(nodeType, text);
            String templateText = buildTemplateText(nodeType, uniqueName, worldX, worldY);
            editor.beginAtomicEdit();
            try {
                applySplice(text, NodeInsertionPoint.forAnchor(text, editor.getCaretPosition()), templateText);
            } finally {
                editor.endAtomicEdit();
            }
            logger.info("Inserted node template '{}' as '{}' at ({}, {})", nodeType, uniqueName, worldX, worldY);
            return uniqueName;
        } catch (Exception e) {
            logger.error("Error inserting node template", e);
            showError("Failed to insert node template: " + e.getMessage());
            return null;
        }
    }

    /**
     * Picks a unique node name for a newly-inserted template: {@code <id>_1}, or the
     * next free {@code <id>_N}. The numeral is always present, so the first node of a
     * type looks like its siblings rather than being the odd one out.
     *
     * <p>Existing names come from the shared section grammar, not from the linter's
     * parser: this is text surgery, and the text is the only thing that is definitely
     * up to date.</p>
     */
    static String uniqueNodeName(String templateId, String text) {
        Set<Name> taken = new HashSet<>();
        for (NodeSectionLocator.NodeSection section : NodeSectionLocator.findAll(text)) {
            taken.add(Name.of(section.nodeName()));
        }
        int suffix = 1;
        String candidate = templateId + "_" + suffix;
        while (taken.contains(Name.of(candidate))) {
            suffix++;
            candidate = templateId + "_" + suffix;
        }
        return candidate;
    }

    /**
     * Builds the INI text for a node template: a generated {@code [node.<uniqueName>]}
     * header followed by the template's body lines, with the {@code %%X%%}/{@code %%Y%%}
     * coordinate placeholders substituted.
     *
     * <p>The header is generated rather than rewritten, so no template carries a
     * placeholder header line that can drift, and no regex replacement string can trip
     * over a {@code $} or {@code \} in a node name.</p>
     */
    private String buildTemplateText(String templateId, String uniqueName, double x, double y) {
        NodeTemplateCatalog.NodeTemplate template = NodeTemplateCatalog.byId(templateId);
        if (template == null || template.lines().isEmpty()) {
            throw new IllegalArgumentException("Unknown node template: " + templateId);
        }
        String body = String.join("\n", template.lines())
            .replace("%%X%%", String.format(Locale.ROOT, "%.2f", x))
            .replace("%%Y%%", String.format(Locale.ROOT, "%.2f", y));
        return "[node." + uniqueName + "]\n" + body + carriedSections(template, editor.getText());
    }

    /**
     * The sections a template carries that {@code text} does not already declare, as
     * INI text to follow the node (empty when there are none to add). A section counts
     * as present when a header line names it, in any case and with any indentation, so
     * a second field reuses the crops the first one brought.
     */
    static String carriedSections(NodeTemplateCatalog.NodeTemplate template, String text) {
        StringBuilder out = new StringBuilder();
        for (NodeTemplateCatalog.CarriedSection section : template.sections()) {
            java.util.regex.Pattern header = java.util.regex.Pattern.compile(
                "^\\s*\\[\\s*" + java.util.regex.Pattern.quote(section.name()) + "\\s*\\]",
                java.util.regex.Pattern.MULTILINE | java.util.regex.Pattern.CASE_INSENSITIVE);
            if (text != null && header.matcher(text).find()) {
                continue;
            }
            out.append("\n\n[").append(section.name()).append("]\n").append(String.join("\n", section.lines()));
        }
        return out.toString();
    }

    /**
     * One text edit: {@code [start, end)} replaced by {@code replacement} (a pure insertion
     * when {@code start == end}). Offsets address the text the edit was computed from —
     * callers apply each edit before computing the next, inside one atomic block.
     */
    record TextEdit(int start, int end, String replacement) {
    }

    /** Applies one edit to the document. Caller owns the atomic-edit block. */
    private void applyEdit(TextEdit edit) throws javax.swing.text.BadLocationException {
        javax.swing.text.Document doc = editor.getDocument();
        doc.remove(edit.start(), edit.end() - edit.start());
        doc.insertString(edit.start(), edit.replacement(), null);
    }

    /**
     * Computes {@link SectionSplice} for {@code text} and applies it to the document
     * (which must currently hold {@code text}). Caller owns the atomic-edit block.
     */
    private void applySplice(String text, int offset, String block) throws javax.swing.text.BadLocationException {
        SectionSplice.Splice splice = SectionSplice.compute(text, offset, block);
        javax.swing.text.Document doc = editor.getDocument();
        doc.remove(splice.start(), splice.end() - splice.start());
        doc.insertString(splice.start(), splice.text(), null);
    }

    // --- ds_N link-specifier text surgery (auto-link on insert) ---

    /** Matches a {@code ds_N = ...} property line, key in any case, capturing N. */
    private static final Pattern DS_KEY_PATTERN = Pattern.compile(
        "^S*ds_(\\d+)S*=".replace("S", IniSyntax.WHITE_SPACE_CLASS), Pattern.CASE_INSENSITIVE);

    /**
     * The first free {@code ds_N} index (from 1) among the given lines — a node section's
     * text, or a template body. Only real {@code ds_N =} property lines count; a "ds_2"
     * inside a comment or table row does not.
     */
    static int firstFreeDsIndex(String lines) {
        java.util.Set<Integer> used = new java.util.HashSet<>();
        for (String line : lines.split("\n", -1)) {
            java.util.regex.Matcher m = DS_KEY_PATTERN.matcher(line);
            if (m.find()) {
                used.add(Integer.parseInt(m.group(1)));
            }
        }
        int n = 1;
        while (used.contains(n)) {
            n++;
        }
        return n;
    }

    /**
     * Computes the insertion of a new {@code ds_N = targetName} line (first free N) at the
     * end of {@code nodeName}'s section content — the conventional position for downstream
     * links. Returns null when the node has no section in the text.
     */
    static TextEdit dsLineInsertion(String text, String nodeName, String targetName) {
        NodeSectionLocator.NodeSection section = NodeSectionLocator.find(text, nodeName);
        if (section == null) {
            return null;
        }
        return dsLineInsertion(text, section,
            firstFreeDsIndex(text.substring(section.start(), section.contentEnd())), targetName);
    }

    private static TextEdit dsLineInsertion(String text, NodeSectionLocator.NodeSection section,
                                            int n, String targetName) {
        int at = section.contentEnd();
        String line = "ds_" + n + " = " + targetName + "\n";
        if (at > 0 && text.charAt(at - 1) != '\n') {
            line = "\n" + line; // section ends at EOF without a trailing newline
        }
        return new TextEdit(at, at, line);
    }

    /**
     * Computes the exact value-range replacement that re-points {@code upstreamNode}'s
     * {@code ds_N = oldTarget} property at {@code newTarget}. Range-anchored to the value
     * only, so keys and same-line comments cannot be touched. Returns null when no such
     * property exists (e.g. a link not backed by a ds specifier) — the caller must then
     * change nothing.
     */
    static TextEdit dsValueReassignment(String text, String upstreamNode, String oldTarget, String newTarget) {
        Name upstream = Name.of(upstreamNode);
        Name target = Name.of(oldTarget);
        for (NodeSectionLocator.DsReference ref : NodeSectionLocator.findDsReferences(text)) {
            if (!Name.of(ref.sourceNode()).equals(upstream) || !Name.of(ref.target()).equals(target)) {
                continue;
            }
            TextEdit edit = dsValueEdit(text.substring(ref.lineStart(), ref.lineEnd()), ref.lineStart(),
                ref.target(), newTarget);
            if (edit != null) {
                return edit;
            }
        }
        return null;
    }

    /**
     * Computes the link from {@code upstream} to {@code downstream}: a new {@code ds_N}
     * line at the first free N while that is within {@code maxOutlet}; once every allowed
     * outlet is taken, {@code ds_maxOutlet} is re-pointed at {@code downstream} instead,
     * replacing the link it held. With {@code maxOutlet} of 0 (type unknown) a new line
     * is always added. Returns null when the node has no section in the text.
     */
    static TextEdit linkEdit(String text, String upstream, String downstream, int maxOutlet) {
        NodeSectionLocator.NodeSection section = NodeSectionLocator.find(text, upstream);
        if (section == null) {
            return null;
        }
        String body = text.substring(section.start(), section.contentEnd());
        int n = firstFreeDsIndex(body);
        if (maxOutlet > 0 && n > maxOutlet) {
            // Scanning the section alone keeps other nodes' ds lines out of it.
            for (NodeSectionLocator.DsReference ref : NodeSectionLocator.findDsReferences(body)) {
                String line = body.substring(ref.lineStart(), ref.lineEnd());
                java.util.regex.Matcher key = DS_KEY_PATTERN.matcher(line);
                if (key.find() && key.group(1).equals(String.valueOf(maxOutlet))) {
                    TextEdit edit = dsValueEdit(line, section.start() + ref.lineStart(), ref.target(), downstream);
                    if (edit != null) {
                        return edit;
                    }
                }
            }
            // ds_maxOutlet has no value to re-point (e.g. "ds_1 ="): add a new line, beyond
            // the type's limit, and leave it for the linter to flag.
        }
        return dsLineInsertion(text, section, n, downstream);
    }

    /**
     * The exact value-range replacement of {@code oldTarget} on one {@code ds_N} line that
     * starts at {@code lineStart}. Range-anchored to the value only, so keys and same-line
     * comments cannot be touched. Null if the target does not sit where expected.
     */
    private static TextEdit dsValueEdit(String line, int lineStart, String oldTarget, String newTarget) {
        int eq = line.indexOf('=');
        if (eq < 0) {
            return null;
        }
        int valueStart = eq + 1;
        while (valueStart < line.length() && IniSyntax.isWhiteSpace(line.charAt(valueStart))) {
            valueStart++;
        }
        if (!line.startsWith(oldTarget, valueStart)) {
            return null; // defensive: the reference's target must sit exactly here
        }
        return new TextEdit(lineStart + valueStart, lineStart + valueStart + oldTarget.length(), newTarget);
    }

    /**
     * Replaces a property value in the document, handling multi-line values.
     * The property format is: key = value (possibly with continuation lines)
     *
     * @param propertyKey The property key (e.g., "params", "dimensions")
     * @param oldValue The current property value (as returned by parser, continuation lines joined)
     * @param newValue The new property value to set
     * @param propertyLineNumber The 1-based line number where the property starts
     * @return true if replacement was successful
     */
    public boolean replacePropertyValue(String propertyKey, String oldValue, String newValue, int propertyLineNumber) {
        try {
            String text = editor.getText();
            String[] lines = text.split("\n", -1);
            int lineIndex = propertyLineNumber - 1; // Convert to 0-based

            if (lineIndex < 0 || lineIndex >= lines.length) {
                logger.warn("Invalid property line number: {}", propertyLineNumber);
                return false;
            }

            // Find the start position of the property line
            int startPos = 0;
            for (int i = 0; i < lineIndex; i++) {
                startPos += lines[i].length() + 1; // +1 for newline
            }

            // Find the end of the property value (including continuation lines)
            int endLineIndex = lineIndex;
            for (int i = lineIndex + 1; i < lines.length; i++) {
                String nextLine = lines[i];
                // Continuation line: non-empty and starts with whitespace
                if (IniContinuation.isContinuationLine(nextLine)) {
                    endLineIndex = i;
                } else {
                    break;
                }
            }

            // Calculate end position (end of the last continuation line)
            int endPos = startPos;
            for (int i = lineIndex; i <= endLineIndex; i++) {
                endPos += lines[i].length();
                if (i < endLineIndex) {
                    endPos += 1; // newline between lines
                }
            }

            // Build the new property text
            String newPropertyText = propertyKey + " = " + newValue;

            // Perform the replacement as an atomic edit
            editor.beginAtomicEdit();
            try {
                javax.swing.text.Document doc = editor.getDocument();
                doc.remove(startPos, endPos - startPos);
                doc.insertString(startPos, newPropertyText, null);
            } finally {
                editor.endAtomicEdit();
            }

            logger.debug("Replaced property {} value (lines {}-{})", propertyKey, propertyLineNumber, endLineIndex + 1);
            return true;

        } catch (Exception e) {
            logger.error("Error replacing property value", e);
            showError("Failed to update property: " + e.getMessage());
            return false;
        }
    }

    /**
     * Shows an error dialog.
     */
    private void showError(String message) {
        SwingUtilities.invokeLater(() -> {
            DialogUtils.showError(
                parentFrame,
                message,
                "Error");
        });
    }

    /**
     * Represents a range-anchored text replacement: on line {@code lineNumber},
     * {@code oldText} beginning at column {@code startColumn} is replaced by
     * {@code newText}.
     */
    static class TextReplacement {
        private final int lineNumber;
        private final int startColumn; // 0-based column of oldText within the line
        private final String oldText;
        private final String newText;

        public TextReplacement(int lineNumber, int startColumn, String oldText, String newText) {
            this.lineNumber = lineNumber;
            this.startColumn = startColumn;
            this.oldText = oldText;
            this.newText = newText;
        }

        public int getLineNumber() {
            return lineNumber;
        }

        public int getStartColumn() {
            return startColumn;
        }

        public String getOldText() {
            return oldText;
        }

        public String getNewText() {
            return newText;
        }
    }
}
