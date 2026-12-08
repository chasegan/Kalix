package com.kalix.ide.linter.parsing;

import com.kalix.ide.utils.ClusterKey;
import com.kalix.ide.utils.EngineNames;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;

/**
 * Parses INI model files into structured sections for validation.
 *
 * <p>Comment and header recognition come from {@link IniSyntax}, the IDE's single
 * copy of the engine's line grammar: every line is split into code and
 * {@code #} comment first, so a comment can never masquerade as a header, a
 * property, or a list item, and a header may carry a trailing comment.</p>
 *
 * <p>This parser runs on every lint pass and again for editor context queries,
 * so the per-line work is plain string scanning, no regular expressions: a
 * line is a header if its code starts with {@code [}, a property if it has an
 * {@code =} after a non-empty key, and a list item otherwise.</p>
 */
public class INIModelParser {

    /** Rule name for a line that begins with {@code ;} — not a comment in Kalix. */
    public static final String RULE_SEMICOLON_COMMENT = "semicolon_comment";
    /** Rule name for a line that begins with {@code [} but is not a complete header. */
    public static final String RULE_MALFORMED_SECTION_HEADER = "malformed_section_header";
    /** Rule name for a {@code #@} line that is not {@code key = value} (ADR-0010 §2). */
    public static final String RULE_ANNOTATION_MALFORMED = "annotation_malformed";
    /** Rule name for an annotation with no section header below it (ADR-0010 §3). */
    public static final String RULE_ANNOTATION_MISPLACED = "annotation_misplaced";
    /** Rule name for a bare annotation key Kalix does not know (ADR-0010 §4). */
    public static final String RULE_ANNOTATION_UNKNOWN_KEY = "annotation_unknown_key";
    /** Rule name for a known key on a section it means nothing to. */
    public static final String RULE_ANNOTATION_NO_EFFECT = "annotation_no_effect";
    /** Rule name for a second {@code #@cluster} line above one node; the last one counts. */
    public static final String RULE_ANNOTATION_DUPLICATE_CLUSTER = "annotation_duplicate_cluster";
    /** Rule name for a {@code #@cluster} value that breaks the node-name rule (ADR-0010 §6.2). */
    public static final String RULE_ANNOTATION_INVALID_CLUSTER = "annotation_invalid_cluster";
    /** Rule name for a cluster spelled differently, in capitalisation only, from its first mention. */
    public static final String RULE_ANNOTATION_MIXED_CASE_CLUSTER = "annotation_mixed_case_cluster";

    /**
     * A lexical problem found while parsing: something the engine would reject (or
     * silently misread) before any schema rule applies. Reported by
     * {@code ModelLinter} under {@code ruleName}, so the schema can set its severity.
     */
    public record SyntaxIssue(int lineNumber, String message, String ruleName) {
    }

    /**
     * One bare entry of a list section ({@code [data]} file paths, {@code [outputs]}
     * references) with the line it was written on. Unlike the text-keyed line
     * maps, the entry lists keep every occurrence, so a duplicated entry can be
     * reported (or renamed) on each of its lines.
     */
    public record ListEntry(String text, int lineNumber) {
    }

    public static class ParsedModel {
        private final List<SyntaxIssue> syntaxIssues = new ArrayList<>();
        private final Map<String, Section> sections = new FoldedKeyMap<>();
        private final List<String> inputFiles = new ArrayList<>();
        private final List<ListEntry> inputFileEntries = new ArrayList<>();
        private final List<String> outputReferences = new ArrayList<>();
        private final List<ListEntry> outputReferenceEntries = new ArrayList<>();
        private final Map<String, Integer> outputReferenceLineNumbers = new LinkedHashMap<>(); // Track line numbers for output refs
        private final Map<String, Integer> inputFileLineNumbers = new LinkedHashMap<>(); // Track line numbers for input files
        private final Map<String, String> inputFileAliases = new LinkedHashMap<>();
        private final Map<String, Integer> inputFileAliasLineNumbers = new LinkedHashMap<>();
        private final Map<String, NodeSection> nodes = new FoldedKeyMap<>();
        private final List<NodeSection> allNodeSections = new ArrayList<>(); // Track all nodes including duplicates
        private final List<Section> allSections = new ArrayList<>(); // Every section header in document order, repeats included

        public List<SyntaxIssue> getSyntaxIssues() { return syntaxIssues; }
        /** Sections by folded name: a lookup in any case finds the section. */
        public Map<String, Section> getSections() { return sections; }
        public List<String> getInputFiles() { return inputFiles; }
        /** Every {@code [data]} file path with its line, in document order, duplicates included. */
        public List<ListEntry> getInputFileEntries() { return inputFileEntries; }
        public List<String> getOutputReferences() { return outputReferences; }
        /** Every {@code [outputs]} reference with its line, in document order, duplicates included. */
        public List<ListEntry> getOutputReferenceEntries() { return outputReferenceEntries; }
        /** Line of the LAST occurrence of each output reference; see {@link #getOutputReferenceEntries()}. */
        public Map<String, Integer> getOutputReferenceLineNumbers() { return outputReferenceLineNumbers; }
        /** Line of the LAST occurrence of each input file path; see {@link #getInputFileEntries()}. */
        public Map<String, Integer> getInputFileLineNumbers() { return inputFileLineNumbers; }
        /** Input file paths by alias, keyed as the engine names the source ({@link EngineNames#sanitize}). */
        public Map<String, String> getInputFileAliases() { return inputFileAliases; }
        /** Alias lines, keyed as {@link #getInputFileAliases()}. */
        public Map<String, Integer> getInputFileAliasLineNumbers() { return inputFileAliasLineNumbers; }
        /** Node sections by folded node name: a lookup in any case finds the node. */
        public Map<String, NodeSection> getNodes() { return nodes; }
        public List<NodeSection> getAllNodeSections() { return allNodeSections; }
        /** Every section in document order, repeated headers included; {@link #getSections()} keeps the last of a repeat. */
        public List<Section> getAllSections() { return allSections; }
    }

    public static class Section {
        private final String writtenName;
        private final String name;
        private final int startLine;
        private int endLine;
        private final Map<String, Property> properties = new FoldedKeyMap<>();
        private final List<Property> allProperties = new ArrayList<>();
        private final List<ListEntry> bareLines = new ArrayList<>();

        public Section(String writtenName, int startLine) {
            this.writtenName = writtenName;
            this.name = IniSyntax.fold(writtenName);
            this.startLine = startLine;
            this.endLine = startLine; // Will be updated as we parse
        }

        /** The folded name the engine matches the header by, e.g. {@code node.dam}. */
        public String getName() { return name; }
        /** The name as written between the brackets, trimmed, e.g. {@code Node.Dam}. */
        public String getWrittenName() { return writtenName; }
        ///  startLine is the line number of the start of the section
        public int getStartLine() { return startLine; }
        ///  endLine is the line number of the end of the section
        public int getEndLine() { return endLine; }
        /** Properties by folded key; a repeated key, in any case, resolves to its LAST occurrence. */
        public Map<String, Property> getProperties() { return properties; }
        /** Every property in document order, repeated keys included. */
        public List<Property> getAllProperties() { return allProperties; }
        /** Lines with no {@code =}, outside [data] and [outputs], which the engine reads as keys with no value. */
        public List<ListEntry> getBareLines() { return bareLines; }

        public void updateEndLine(int lineNumber) {
            this.endLine = lineNumber;
        }

        public void addProperty(String key, String value, int lineNumber) {
            addProperty(key, value, lineNumber, lineNumber);
        }

        /** A property whose value runs on continuation lines to {@code lastLineNumber}. */
        public void addProperty(String key, String value, int lineNumber, int lastLineNumber) {
            Property property = new Property(key, value, lineNumber, lastLineNumber);
            properties.put(key, property);
            allProperties.add(property);
        }
    }

    public static class NodeSection extends Section {
        private final String nodeName;
        private String nodeType;

        public NodeSection(String sectionName, String nodeName, int startLine) {
            super(sectionName, startLine);
            this.nodeName = nodeName;
        }

        public String getNodeName() { return nodeName; }
        public String getNodeType() { return nodeType; }
        public void setNodeType(String nodeType) { this.nodeType = nodeType; }
    }

    public static class Property {
        private final String writtenKey;
        private final String key;
        private final String value;
        private final int lineNumber;
        private final int lastLineNumber;

        public Property(String writtenKey, String value, int lineNumber) {
            this(writtenKey, value, lineNumber, lineNumber);
        }

        public Property(String writtenKey, String value, int lineNumber, int lastLineNumber) {
            this.writtenKey = writtenKey;
            this.key = IniSyntax.fold(writtenKey);
            this.value = value;
            this.lineNumber = lineNumber;
            this.lastLineNumber = lastLineNumber;
        }

        /** The folded key the engine matches by, e.g. {@code ds_1}. */
        public String getKey() { return key; }
        /** The key as written, e.g. {@code DS_1}. */
        public String getWrittenKey() { return writtenKey; }
        public String getValue() { return value; }
        public int getLineNumber() { return lineNumber; }
        /** The last line of the value, past any continuation lines. */
        public int getLastLineNumber() { return lastLineNumber; }
    }

    /**
     * Parse INI content into structured model.
     */
    public static ParsedModel parse(String content) {
        ParsedModel model = new ParsedModel();
        String[] lines = IniSyntax.splitLines(content);
        Section currentSection = null;
        // Annotations waiting for the header they attach to (ADR-0010 §3).
        List<PendingAnnotation> pending = new ArrayList<>();
        Map<ClusterKey, PendingAnnotation> firstClusterMentions = new HashMap<>();

        for (int i = 0; i < lines.length; i++) {
            int lineNumber = i + 1;

            // An annotation is a comment to the engine but not to the linter: it is
            // checked against the key registry when its header arrives.
            if (IniSyntax.isAnnotationLine(lines[i])) {
                IniSyntax.Annotation annotation = IniSyntax.annotation(lines[i]);
                if (annotation == null) {
                    model.getSyntaxIssues().add(new SyntaxIssue(lineNumber,
                        "Malformed annotation: expected '#@key = value'", RULE_ANNOTATION_MALFORMED));
                } else {
                    pending.add(new PendingAnnotation(annotation, lineNumber));
                }
                continue;
            }

            // Code only: the inline '#' comment (if any) is gone from here on.
            String line = IniSyntax.trim(IniSyntax.stripComment(lines[i]));

            // Skip empty lines and comment-only lines
            if (line.isEmpty()) {
                continue;
            }
            char first = line.charAt(0);

            // Check for section header. A malformed one ('[node.a', or text after
            // ']') is an engine error, and it still closes the previous section.
            if (first == '[') {
                String sectionName = IniSyntax.sectionName(line);
                checkAnnotations(pending, sectionName, firstClusterMentions, model);
                if (sectionName == null) {
                    model.getSyntaxIssues().add(new SyntaxIssue(lineNumber,
                        "Malformed section header: expected '[name]' with only a '#' comment after it",
                        RULE_MALFORMED_SECTION_HEADER));
                    currentSection = null;
                    continue;
                }
                currentSection = createSection(sectionName, lineNumber, model);
                continue;
            }

            // Any other code line orphans the annotations above it.
            reportMisplaced(pending, model);

            // ';' is not a comment marker in Kalix (it terminates statements in
            // expression blocks). A line starting with one is a mistake the engine
            // would swallow as a list item; flag it and read no meaning into it.
            if (first == ';') {
                model.getSyntaxIssues().add(new SyntaxIssue(lineNumber,
                    "';' does not start a comment in Kalix models; use '#'",
                    RULE_SEMICOLON_COMMENT));
                continue;
            }

            // Lines before the first section header mean nothing to the linter
            // (the engine rejects them; the missing header is the thing to fix).
            if (currentSection == null) {
                continue;
            }

            if ("data".equals(currentSection.getName())) {
                i = parseDataEntry(lines, i, line, lineNumber, currentSection, model);
                continue;
            }

            // Key-value pair: a non-empty key before the first '='. (The line is
            // trimmed, so any '=' past position 0 leaves a non-empty key.)
            int equals = line.indexOf('=');
            if (equals > 0) {
                String key = IniSyntax.trim(line.substring(0, equals));
                LineContinuationResult continuation = collectContinuationLines(lines, i, line.substring(equals + 1));
                String value = continuation.combinedValue;
                i = continuation.lastLineIndex; // Skip processed continuation lines

                currentSection.addProperty(key, value, lineNumber, i + 1);
                currentSection.updateEndLine(i + 1);

                if (currentSection instanceof NodeSection node && "type".equals(IniSyntax.fold(key))) {
                    node.setNodeType(value);
                }
                continue;
            }

            // A bare line: an output reference in [outputs], kept on its section elsewhere.
            // The engine never continues a bare line, so an indented one is its own entry.
            if ("outputs".equals(currentSection.getName())) {
                model.getOutputReferences().add(line);
                model.getOutputReferenceEntries().add(new ListEntry(line, lineNumber));
                model.getOutputReferenceLineNumbers().put(line, lineNumber);
                currentSection.updateEndLine(i + 1);
            } else {
                currentSection.getBareLines().add(new ListEntry(line, lineNumber));
            }
        }

        reportMisplaced(pending, model);
        return model;
    }

    /**
     * One {@code [data]} entry, which takes one of two forms:
     * <ol>
     *   <li>{@code alias = ./path/to/file.csv} — recorded as an alias, an input file,
     *       and a section property (so a repeated alias is a duplicate key like
     *       any other, per {@code UniqueNameValidator});</li>
     *   <li>{@code ./path/to/file.csv} — a direct file path.</li>
     * </ol>
     * The aliased form may continue onto indented lines, as any {@code key = value}
     * does; the engine never continues a bare path, so an indented line after one is
     * an entry of its own.
     *
     * @return the index of the last line consumed (the entry's last continuation line)
     */
    private static int parseDataEntry(String[] lines, int index, String line, int lineNumber,
                                      Section section, ParsedModel model) {
        LineContinuationResult continuation = line.indexOf('=') > 0
            ? collectContinuationLines(lines, index, line)
            : new LineContinuationResult(line, index);
        String fullLine = continuation.combinedValue;

        int equals = fullLine.indexOf('=');
        if (equals > 0) {
            String alias = IniSyntax.trim(fullLine.substring(0, equals));
            String filePath = IniSyntax.trim(fullLine.substring(equals + 1));

            section.addProperty(alias, filePath, lineNumber);
            String source = EngineNames.sanitize(alias);
            model.getInputFileAliases().put(source, filePath);
            model.getInputFileAliasLineNumbers().put(source, lineNumber);
            model.getInputFiles().add(filePath);
            model.getInputFileEntries().add(new ListEntry(filePath, lineNumber));
            model.getInputFileLineNumbers().put(filePath, lineNumber);
        } else {
            // Direct file path (no alias)
            model.getInputFiles().add(fullLine);
            model.getInputFileEntries().add(new ListEntry(fullLine, lineNumber));
            model.getInputFileLineNumbers().put(fullLine, lineNumber);
        }

        section.updateEndLine(continuation.lastLineIndex + 1);
        return continuation.lastLineIndex;
    }

    /**
     * Helper class to return both the combined value and the last processed line index.
     */
    private static class LineContinuationResult {
        final String combinedValue;
        final int lastLineIndex;

        LineContinuationResult(String combinedValue, int lastLineIndex) {
            this.combinedValue = combinedValue;
            this.lastLineIndex = lastLineIndex;
        }
    }

    /**
     * Collect continuation lines and concatenate them to the initial value.
     * A continuation line is non-empty and starts with whitespace (the rule
     * {@link IniContinuation} documents). Comments are stripped from every
     * line, including the initial value, per {@link IniSyntax}.
     */
    private static LineContinuationResult collectContinuationLines(String[] lines, int startIndex, String initialValue) {
        StringBuilder combinedValue = new StringBuilder(IniSyntax.trim(IniSyntax.stripComment(initialValue)));
        int currentIndex = startIndex;

        // Look ahead for continuation lines
        for (int i = startIndex + 1; i < lines.length; i++) {
            String nextLine = lines[i];

            if (IniContinuation.isContinuationLine(nextLine)) {
                // This is a continuation line - remove comments and append it (trimmed)
                String continuationContent = IniSyntax.trim(IniSyntax.stripComment(nextLine));
                if (!continuationContent.isEmpty()) {
                    // Add a space before appending to maintain separation
                    int length = combinedValue.length();
                    if (length > 0 && combinedValue.charAt(length - 1) != ' ') {
                        combinedValue.append(' ');
                    }
                    combinedValue.append(continuationContent);
                }
                currentIndex = i; // Update the last processed line
            } else {
                // Not a continuation line - stop processing
                break;
            }
        }

        return new LineContinuationResult(combinedValue.toString(), currentIndex);
    }

    private static final String NODE_SECTION_PREFIX = "node.";

    /** An annotation and its line, held until the next header says what it applies to. */
    private record PendingAnnotation(IniSyntax.Annotation annotation, int lineNumber) {
    }

    /**
     * Checks the annotations above a header against the key registry: a bare key
     * Kalix does not know is a warning, as is a known key on a section it means
     * nothing to. For {@code cluster}, an invalid name and every line after the first
     * are warnings (the last line counts), and so is a last valid line spelled, in
     * capitalisation only, unlike the cluster's first mention in
     * {@code firstClusterMentions}. A dotted key belongs to another tool and is never
     * checked. {@code sectionName} is {@code null} for a malformed header, which still
     * consumes the annotations but cannot say what they apply to.
     */
    private static void checkAnnotations(List<PendingAnnotation> pending, String sectionName,
                                         Map<ClusterKey, PendingAnnotation> firstClusterMentions, ParsedModel model) {
        int earlierCluster = 0;
        PendingAnnotation mention = null;
        for (PendingAnnotation p : pending) {
            String key = p.annotation().key();
            if (AnnotationKey.isToolKey(key)) {
                continue;
            }
            AnnotationKey known = AnnotationKey.of(key);
            if (known == null) {
                AnnotationKey lowercase = AnnotationKey.of(key.toLowerCase());
                model.getSyntaxIssues().add(new SyntaxIssue(p.lineNumber(),
                    lowercase != null
                        ? "Unknown annotation '" + key + "'; annotation keys are lowercase: '" + lowercase.key() + "'"
                        : "Unknown annotation '" + key + "'",
                    RULE_ANNOTATION_UNKNOWN_KEY));
            } else if (sectionName != null && !known.appliesTo(IniSyntax.fold(sectionName))) {
                model.getSyntaxIssues().add(new SyntaxIssue(p.lineNumber(),
                    "'" + key + "' has no effect on [" + sectionName + "]", RULE_ANNOTATION_NO_EFFECT));
            } else if (known == AnnotationKey.CLUSTER) {
                String invalid = known.valueError(p.annotation().value());
                if (invalid != null) {
                    model.getSyntaxIssues().add(new SyntaxIssue(p.lineNumber(), invalid,
                        RULE_ANNOTATION_INVALID_CLUSTER));
                }
                mention = invalid == null ? p : null;
                if (earlierCluster > 0) {
                    String on = sectionName == null ? "" : " on [" + sectionName + "]";
                    model.getSyntaxIssues().add(new SyntaxIssue(p.lineNumber(),
                        "Duplicate annotation '" + key + "'" + on + " (also on line "
                            + earlierCluster + "); the last one counts",
                        RULE_ANNOTATION_DUPLICATE_CLUSTER));
                }
                earlierCluster = p.lineNumber();
            }
        }
        if (mention != null) {
            String spelling = mention.annotation().value();
            PendingAnnotation first = firstClusterMentions.putIfAbsent(new ClusterKey(spelling), mention);
            if (first != null && !first.annotation().value().equals(spelling)) {
                model.getSyntaxIssues().add(new SyntaxIssue(mention.lineNumber(),
                    "Cluster spelled '" + spelling + "' here and '" + first.annotation().value()
                        + "' on line " + first.lineNumber() + "; they are one cluster",
                    RULE_ANNOTATION_MIXED_CASE_CLUSTER));
            }
        }
        pending.clear();
    }

    /** Reports every pending annotation as having no header to attach to. */
    private static void reportMisplaced(List<PendingAnnotation> pending, ParsedModel model) {
        for (PendingAnnotation p : pending) {
            model.getSyntaxIssues().add(new SyntaxIssue(p.lineNumber(),
                "Annotation must sit above a section header", RULE_ANNOTATION_MISPLACED));
        }
        pending.clear();
    }

    private static Section createSection(String sectionName, int lineNumber, ParsedModel model) {
        Section section;

        // A node section: "node.<name>", prefix in any case, with a non-empty name
        if (sectionName.length() > NODE_SECTION_PREFIX.length()
                && sectionName.regionMatches(true, 0, NODE_SECTION_PREFIX, 0, NODE_SECTION_PREFIX.length())) {
            String nodeName = sectionName.substring(NODE_SECTION_PREFIX.length());
            section = new NodeSection(sectionName, nodeName, lineNumber);

            // Add to all nodes list (preserves duplicates)
            model.getAllNodeSections().add((NodeSection) section);

            // Also add to nodes map (latest overwrites, but we keep the list for duplicate detection)
            model.getNodes().put(nodeName, (NodeSection) section);
        } else {
            section = new Section(sectionName, lineNumber);
        }

        model.getSections().put(sectionName, section);
        model.getAllSections().add(section);
        return section;
    }

    /**
     * Get all node names referenced in downstream parameters (ds_1, ds_2, ...;
     * per the shared rule, ds_1_outlet / ds_1_order values are not node names).
     */
    public static Set<String> getDownstreamReferences(ParsedModel model) {
        Set<String> references = new HashSet<>();

        for (NodeSection node : model.getNodes().values()) {
            for (Property prop : node.getProperties().values()) {
                if (com.kalix.ide.linter.utils.ValidationUtils.isDsNodeParam(prop.getKey())) {
                    references.add(prop.getValue());
                }
            }
        }

        return references;
    }

    /**
     * Check for duplicate node names, ignoring case as the engine does. Each duplicate
     * is reported under the spelling of its first definition.
     */
    public static Map<String, List<Integer>> findDuplicateNodes(ParsedModel model) {
        Map<String, List<Integer>> duplicates = new HashMap<>();
        Map<String, List<Integer>> nodeLines = new HashMap<>();
        Map<String, String> firstSpelling = new HashMap<>();

        // Collect all node sections including duplicates
        for (NodeSection node : model.getAllNodeSections()) {
            String key = EngineNames.nodeKey(node.getNodeName());
            firstSpelling.putIfAbsent(key, node.getNodeName());
            nodeLines.computeIfAbsent(key, k -> new ArrayList<>()).add(node.getStartLine());
        }

        // Find nodes that appear more than once
        for (Map.Entry<String, List<Integer>> entry : nodeLines.entrySet()) {
            if (entry.getValue().size() > 1) {
                duplicates.put(firstSpelling.get(entry.getKey()), entry.getValue());
            }
        }

        return duplicates;
    }
}
