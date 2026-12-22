package com.kalix.ide.statusbar;

import org.junit.jupiter.api.Test;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

class TooltipTextTest {

    @Test
    void shortTextIsEscapedAndNotWrapped() {
        assertEquals("<html>a &lt; b &amp; c</html>", TooltipText.of("a < b & c"));
    }

    @Test
    void longTextIsGivenAFixedWidthSoItWraps() {
        String tooltip = TooltipText.of("word ".repeat(40));

        assertTrue(tooltip.startsWith("<html><div style='width:"), tooltip);
    }

    @Test
    void lineBreaksAreKept() {
        assertTrue(TooltipText.of("line one\nline two").contains("line one<br>line two"));
    }

    @Test
    void noTextIsNoTooltip() {
        assertNull(TooltipText.of(null));
        assertNull(TooltipText.of("  "));
    }
}
