package com.kalix.ide.linter.ui;

import com.kalix.ide.linter.parsing.DeclaredInputs;
import com.kalix.ide.linter.parsing.INIModelParser;
import org.junit.jupiter.api.Test;

import java.util.Map;
import java.util.concurrent.atomic.AtomicReference;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * A {@code [data]} line that declares an input has a hover tip, and no other line
 * does. Which lines declare an input is decided by the line alone (ADR-0021,
 * amendment 2026-12-08).
 */
class DeclaredInputTooltipsTest {

    private static final String MODEL = """
        [data]
        Rain
        obs =
        ./Rain
        rain.csv
        410001
        gauge = Wet
        a-b = Dry
        a_b = other.csv

        [node.a]
        type = inflow
        """;

    @Test
    void aLineIsADeclarationWhenItHasNoPathAndCanBeAName() {
        // A bare name and a name with an empty value; never a path, a line that
        // cannot be a name, or an aliased path, even one whose path looks like a name
        assertEquals(Map.of(2, "Rain", 3, "obs"), DeclaredInputs.byLine(INIModelParser.parse(MODEL)));
    }

    @Test
    void aDeclarationHasATipThatSaysHowToReadAFileOfThatName() {
        DeclaredInputTooltips tips = new DeclaredInputTooltips(() -> INIModelParser.parse(MODEL));
        String tip = tips.tipAt(2, 0);
        assertNotNull(tip);
        assertTrue(tip.startsWith("<html>"), tip);
        assertTrue(tip.contains("<b>Rain</b> <i>(declared input)</i>"), tip);
        assertTrue(tip.contains("<code>./Rain</code>"), tip);
        for (int line : new int[] {1, 4, 5, 6, 7, 8, 9, 11, 12}) {
            assertNull(tips.tipAt(line, 0), "line " + line);
        }
    }

    @Test
    void theTipFollowsTheModelAsItIsEdited() {
        AtomicReference<INIModelParser.ParsedModel> model = new AtomicReference<>(INIModelParser.parse("[data]\nRain\n"));
        DeclaredInputTooltips tips = new DeclaredInputTooltips(model::get);
        assertNotNull(tips.tipAt(2, 0));
        model.set(INIModelParser.parse("[data]\n./Rain\n"));
        assertNull(tips.tipAt(2, 0));
        model.set(null);
        assertNull(tips.tipAt(2, 0));
    }

    @Test
    void aSourceFallsBackToTheNextWhereItHasNoTip() {
        HoverTipSupplier.Source first = (line, offset) -> line == 1 ? "first" : null;
        HoverTipSupplier.Source both = first.or((line, offset) -> "second");
        assertEquals("first", both.tipAt(1, 0));
        assertEquals("second", both.tipAt(2, 0));
    }
}
