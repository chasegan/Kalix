package com.kalix.ide.linter.ui;

import com.kalix.ide.linter.model.ValidationIssue;
import com.kalix.ide.linter.model.ValidationRule;
import org.junit.jupiter.api.Test;

import java.util.List;

import static org.junit.jupiter.api.Assertions.assertTrue;

/** A note is shown in blue with an information glyph, beside errors and warnings. */
class IssueTooltipsNoteTest {

    @Test
    void aNoteIsBlueAndTaggedAsANote() {
        String html = IssueTooltips.html(List.of(
            new ValidationIssue(2, "declares an input", ValidationRule.Severity.NOTE, "declared_input")));
        assertTrue(html.contains("#1e78ff"), html);
        assertTrue(html.contains("&#x2139;"), html);
        assertTrue(html.contains("[NOTE]"), html);
    }
}
