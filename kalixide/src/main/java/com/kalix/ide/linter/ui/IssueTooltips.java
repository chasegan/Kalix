package com.kalix.ide.linter.ui;

import com.kalix.ide.linter.model.ValidationIssue;
import com.kalix.ide.linter.model.ValidationRule;

import java.util.List;
import java.util.concurrent.ConcurrentHashMap;

/**
 * The hover tip for a line carrying validation issues: one row per issue, a
 * severity glyph, the message, and a severity tag. Content only — the tip's
 * window, timing and dismissal belong to {@link HoverTipSupplier}.
 */
public final class IssueTooltips implements HoverTipSupplier.Source {

    private static final String ERROR_COLOUR = "#d32f2f";
    private static final String WARNING_COLOUR = "#e08a00";
    private static final String NOTE_COLOUR = "#1e78ff";

    private final ConcurrentHashMap<Integer, List<ValidationIssue>> issuesByLine;

    public IssueTooltips(ConcurrentHashMap<Integer, List<ValidationIssue>> issuesByLine) {
        this.issuesByLine = issuesByLine;
    }

    @Override
    public String tipAt(int line, int offset) {
        List<ValidationIssue> issues = issuesByLine.get(line);
        if (issues == null || issues.isEmpty()) {
            return null;
        }
        return html(issues);
    }

    /** The tip HTML for a line's issues, stacked one per row. Package-private for tests. */
    static String html(List<ValidationIssue> issues) {
        StringBuilder html = new StringBuilder("<html>");
        boolean first = true;
        for (ValidationIssue issue : issues) {
            if (!first) {
                html.append("<br>");
            }
            first = false;
            String colour = switch (issue.getSeverity()) {
                case ERROR -> ERROR_COLOUR;
                case WARNING -> WARNING_COLOUR;
                case NOTE -> NOTE_COLOUR;
            };
            String glyph = switch (issue.getSeverity()) {
                case ERROR -> "&#x2716;";
                case WARNING -> "&#x26A0;";
                case NOTE -> "&#x2139;";
            };
            html.append("<font color='").append(colour).append("'><b>").append(glyph).append("</b></font>&nbsp; ")
                .append(HoverTipSupplier.escapeHtml(issue.getMessage()))
                .append(" <font color='").append(colour).append("' size='-2'><b>[")
                .append(issue.getSeverity()).append("]</b></font>");
        }
        return html.append("</html>").toString();
    }
}
