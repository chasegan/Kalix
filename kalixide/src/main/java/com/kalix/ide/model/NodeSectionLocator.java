package com.kalix.ide.model;

import com.kalix.ide.linter.parsing.AnnotationKey;
import com.kalix.ide.linter.parsing.IniSyntax;
import com.kalix.ide.utils.EngineNames;

import java.util.ArrayList;
import java.util.List;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/**
 * The single INI-section grammar for locating node sections in model text.
 *
 * <p>Every feature that needs to find a node's section in the raw editor text
 * (map-drag coordinate write-back, cut/copy/paste, delete, scroll-to-node) must go
 * through this class rather than rolling its own regex. The grammar deliberately
 * mirrors {@link ModelParser} — the reference grammar — line by line:
 *
 * <ul>
 *   <li>Lines are trimmed before classification, so indented headers and properties
 *       are recognised exactly as the parser recognises them.</li>
 *   <li>Blank lines and comment lines ({@code #} first) are inert: they never
 *       open or close a section and never match as properties — a {@code [} or
 *       {@code loc =} inside a comment is just a comment. ({@code ;} is not a
 *       comment marker; see {@link IniSyntax}.)</li>
 *   <li>A node section opens at a line whose code is exactly {@code [node.<name>]}
 *       (a trailing {@code #} comment is allowed) and closes at the next line whose
 *       trimmed content starts with {@code [} (any section header), or at end of
 *       text. Trailing blank/comment lines before the next header belong to the
 *       section — except that an annotation line ({@code #@}, ADR-0010 §3) and
 *       everything after it belong to the header below, as they do in the parser,
 *       so a section's span begins at its first annotation.</li>
 *   <li>Property matches are line-anchored with inline {@code #} comments
 *       stripped, so {@code refloc = ...} or {@code # loc = ...} never match as a
 *       {@code loc} property.</li>
 *   <li>Duplicate node names resolve to the LAST section, matching the parser
 *       (later sections overwrite earlier ones in the model map). Duplicate
 *       {@code loc} lines within a section likewise resolve to the last.</li>
 *   <li>Headers, keys and node names match ignoring case, as in the parser.</li>
 * </ul>
 */
public final class NodeSectionLocator {

    private static final String NODE_PREFIX = "node.";

    /**
     * Matches a {@code loc} property on a RAW (untrimmed) line, tolerating leading and
     * trailing whitespace and an inline comment, so that the capture-group offsets are
     * valid offsets into the original text. Equivalent to trimming then applying
     * {@link ModelParser}'s LOC_PATTERN.
     */
    private static final Pattern LOC_LINE_PATTERN = Pattern.compile(
        "(?i)^S*locS*=S*([0-9.eE+-]+)(S*,S*)([0-9.eE+-]+)(?:S*,)?(?:S*#.*)?S*$"
            .replace("S", IniSyntax.WHITE_SPACE_CLASS));

    /** Matches a downstream-link property on a line's trimmed code, mirroring ModelParser. */
    private static final Pattern DS_LINE_PATTERN = Pattern.compile(
        "(?i)^ds_(\\d+)S*=S*(.+?)S*$".replace("S", IniSyntax.WHITE_SPACE_CLASS));

    private NodeSectionLocator() {
    }

    /**
     * The character span of a {@code loc} property's value within the whole text:
     * {@code [start, end)} covers the X coordinate through the Y coordinate, and
     * {@code separator} is the original text between them (comma plus whitespace),
     * preserved so a rewrite keeps the author's formatting.
     */
    public record LocValueSpan(int start, int end, String separator) {
    }

    /**
     * A located node section: {@code [start, end)} character offsets spanning the
     * header line through the last line before the next section header (or end of
     * text), and the section's {@code loc} value span, or {@code null} if the section
     * has no parseable {@code loc} line.
     *
     * <p>{@code start} is the section's first annotation line if it has any, else its
     * header line, so cutting a section takes its annotations with it. {@code end}
     * deliberately swallows the blank and comment lines that trail the section — up
     * to the next section's first annotation — so cutting a section takes its trailing
     * gap with it. {@code contentEnd} is the offset just past the section's last
     * <em>content</em> line (the last line that is neither blank nor a comment), which
     * is what <em>insertion</em> wants: a comment block sitting between two nodes
     * conventionally introduces the node below it, so new text belongs before that
     * block, not after it. The two coincide when nothing trails the section.</p>
     */
    public record NodeSection(String nodeName, int start, int end, int contentEnd, LocValueSpan locValue) {
        public int length() {
            return end - start;
        }
    }

    /**
     * A downstream-link property line ({@code ds_N = <target>}) inside a node section:
     * the owning section's node name, the referenced target node, and the whole-line
     * span {@code [lineStart, lineEnd)} including the trailing newline if present.
     */
    public record DsReference(String sourceNode, String target, int lineStart, int lineEnd) {
    }

    /**
     * An annotation line above a header: its value, and offsets into the whole text.
     * {@code [lineStart, contentEnd)} is the line without its terminator, and
     * {@code [lineStart, lineEnd)} the line with it.
     */
    public record AnnotationLine(String value, int lineStart, int contentEnd, int lineEnd) {
    }

    /** Where a section's header line starts, and one key's annotation lines above it, in file order. */
    public record HeaderBlock(int headerStart, List<AnnotationLine> lines) {
    }

    /**
     * The header and {@code key}'s annotations of a located section. A malformed
     * {@code #@} line is not an annotation, as in the parser.
     *
     * @param text    full model text, the text {@code section} was located in
     * @param section the located section
     * @param key     the annotation key to collect
     */
    public static HeaderBlock headerBlock(String text, NodeSection section, AnnotationKey key) {
        List<AnnotationLine> lines = new ArrayList<>();
        LineScanner scanner = new LineScanner(text);
        scanner.nextLineStart = section.start();
        while (scanner.next()) {
            if (!IniSyntax.stripComment(scanner.trimmed()).isEmpty()) {
                break; // A section's first code line is its header.
            }
            IniSyntax.Annotation annotation = IniSyntax.annotation(scanner.raw());
            if (annotation != null && AnnotationKey.of(annotation.key()) == key) {
                lines.add(new AnnotationLine(annotation.value(), scanner.lineStart, scanner.contentEnd,
                    scanner.nextLineStart));
            }
        }
        return new HeaderBlock(scanner.lineStart, lines);
    }

    /**
     * The value of a header block's last line, or {@code null} if it has no line or that
     * value isn't valid for {@code key}. This is how the parser reads a cluster; an empty
     * {@code aka} it reads differently, falling back to an earlier line.
     */
    public static String value(HeaderBlock block, AnnotationKey key) {
        if (block.lines().isEmpty()) {
            return null;
        }
        String value = block.lines().getLast().value();
        return key.isValidValue(value) ? value : null;
    }

    /**
     * Finds a node's section in the text. When several sections share the name, the
     * last one is returned, matching {@link ModelParser}'s last-wins resolution.
     *
     * @param text     full model text
     * @param nodeName the node name, in any case (the {@code <name>} in {@code [node.<name>]})
     * @return the located section, or {@code null} if not found
     */
    public static NodeSection find(String text, String nodeName) {
        if (text == null || nodeName == null) {
            return null;
        }

        // Last wins: scan forward and keep overwriting, rather than returning the
        // first match. Expressed over findAll so there is exactly one grammar.
        NodeSection result = null;
        String key = EngineNames.nodeKey(nodeName);
        for (NodeSection section : findAll(text)) {
            if (EngineNames.nodeKey(section.nodeName()).equals(key)) {
                result = section;
            }
        }
        return result;
    }

    /**
     * Lists every node section in the text, in document order.
     *
     * <p>Duplicate node names are all returned — unlike {@link #find}, which collapses
     * them to the last. Callers that care about the model's view of a name should
     * resolve last-wins themselves; callers that care about the <em>text</em> (where to
     * insert, what to renumber) usually want every occurrence.</p>
     *
     * @param text full model text
     * @return all node sections, in document order; empty if there are none
     */
    public static List<NodeSection> findAll(String text) {
        List<NodeSection> sections = new ArrayList<>();
        if (text == null) {
            return sections;
        }

        String openName = null;
        int openStart = -1;
        int openContentEnd = -1;
        LocValueSpan openLoc = null;

        // Start of the first annotation line since the last code line, or -1. The
        // next header's section begins there; a code line in between orphans it.
        int leadingStart = -1;

        LineScanner scanner = new LineScanner(text);
        while (scanner.next()) {
            String code = IniSyntax.stripComment(scanner.trimmed());
            if (code.isEmpty()) {
                // Inert: never opens or closes a section, and never extends its content.
                if (leadingStart < 0 && IniSyntax.isAnnotationLine(scanner.raw())) {
                    leadingStart = scanner.lineStart;
                }
                continue;
            }

            if (code.charAt(0) == '[') {
                // Any section header closes the open section, at the header's own
                // start or at the first annotation that introduces it.
                int boundary = leadingStart >= 0 ? leadingStart : scanner.lineStart;
                leadingStart = -1;
                if (openName != null) {
                    sections.add(new NodeSection(openName, openStart, boundary, openContentEnd, openLoc));
                }
                openName = nodeName(code);
                if (openName != null) {
                    openStart = boundary;
                    openContentEnd = scanner.nextLineStart; // the header is itself content
                    openLoc = null;
                }
                continue;
            }

            leadingStart = -1;

            if (openName != null) {
                openContentEnd = scanner.nextLineStart;
                Matcher loc = LOC_LINE_PATTERN.matcher(scanner.raw());
                if (loc.matches()) {
                    // Last loc line wins, matching the parser's overwrite behaviour.
                    openLoc = new LocValueSpan(
                        scanner.lineStart + loc.start(1),
                        scanner.lineStart + loc.end(3),
                        loc.group(2));
                }
            }
        }

        if (openName != null) {
            sections.add(new NodeSection(openName, openStart, text.length(), openContentEnd, openLoc));
        }
        return sections;
    }

    /**
     * Lists every downstream-link property line ({@code ds_N = <target>}) that sits
     * inside a node section, in document order. Lines outside any node section are
     * ignored (they mean nothing to the parser).
     *
     * @param text full model text
     * @return all in-section ds-references, with whole-line spans suitable for deletion
     */
    public static List<DsReference> findDsReferences(String text) {
        List<DsReference> references = new ArrayList<>();
        if (text == null) {
            return references;
        }

        String currentNode = null;

        LineScanner scanner = new LineScanner(text);
        while (scanner.next()) {
            String code = IniSyntax.stripComment(scanner.trimmed());
            if (code.isEmpty()) {
                continue;
            }

            if (code.charAt(0) == '[') {
                currentNode = nodeName(code);
                continue;
            }

            if (currentNode != null) {
                Matcher ds = DS_LINE_PATTERN.matcher(code);
                if (ds.matches()) {
                    references.add(new DsReference(
                        currentNode, ds.group(2), scanner.lineStart, scanner.nextLineStart));
                }
            }
        }

        return references;
    }

    /**
     * The offset in {@code text} of the node name in a section's header line, so a
     * rename can replace the name alone and keep the header's other text as written.
     *
     * @return the offset, or -1 if the section's header cannot be found
     */
    public static int headerNameOffset(String text, NodeSection section) {
        int lineStart = section.start();
        while (lineStart < text.length()) {
            int newline = text.indexOf('\n', lineStart);
            int lineEnd = newline < 0 ? text.length() : newline;
            String line = text.substring(lineStart, lineEnd);
            String code = IniSyntax.trim(IniSyntax.stripComment(line));
            if (!code.isEmpty() && code.charAt(0) == '[') {
                if (nodeName(code) == null) {
                    return -1;
                }
                // Skipped as IniSyntax.sectionName trims the name
                int at = line.indexOf('[') + 1;
                while (at < line.length() && IniSyntax.isWhiteSpace(line.charAt(at))) {
                    at++;
                }
                return lineStart + at + NODE_PREFIX.length();
            }
            if (newline < 0) {
                break;
            }
            lineStart = newline + 1;
        }
        return -1;
    }

    /**
     * The node name of a {@code [node.<name>]} header's code, prefix in any case and
     * spaces inside the brackets allowed, as the parser reads it; {@code null} for any
     * other line.
     */
    private static String nodeName(String code) {
        String section = IniSyntax.sectionName(code);
        if (section == null || section.length() <= NODE_PREFIX.length()
                || !section.regionMatches(true, 0, NODE_PREFIX, 0, NODE_PREFIX.length())) {
            return null;
        }
        return section.substring(NODE_PREFIX.length());
    }

    /**
     * Walks a string line by line, exposing the current line's raw content (without
     * the terminator) and its offsets. Handles LF and CRLF, and a final line with no
     * terminator.
     */
    private static final class LineScanner {
        private final String text;
        int lineStart;
        int nextLineStart;
        private int contentEnd;

        LineScanner(String text) {
            this.text = text;
            this.nextLineStart = 0;
        }

        boolean next() {
            if (nextLineStart >= text.length()) {
                return false;
            }
            lineStart = nextLineStart;
            int newline = text.indexOf('\n', lineStart);
            if (newline == -1) {
                contentEnd = text.length();
                nextLineStart = text.length();
            } else {
                contentEnd = newline;
                nextLineStart = newline + 1;
            }
            if (contentEnd > lineStart && text.charAt(contentEnd - 1) == '\r') {
                contentEnd--;
            }
            return true;
        }

        String raw() {
            return text.substring(lineStart, contentEnd);
        }

        String trimmed() {
            return IniSyntax.trim(raw());
        }
    }
}
