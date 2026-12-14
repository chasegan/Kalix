package com.kalix.ide.flowviz;

import com.kalix.ide.flowviz.transform.PlotType;
import com.kalix.ide.flowviz.transform.XAxisType;

import org.junit.jupiter.api.Test;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotEquals;

/** Pins the axes' default titles: X names what the axis holds, the Y axes what the plot type draws. */
class AxisTitlesTest {

    private static String defaultOf(Axis axis, PlotType type) {
        return AxisTitles.defaultTitle(axis, type, type.xAxisType());
    }

    @Test
    void xDefaultFollowsTheAxisShown() {
        assertEquals("Time", defaultOf(Axis.X, PlotType.VALUES));
        assertEquals("Exceedance Probability (%)", defaultOf(Axis.X, PlotType.EXCEEDANCE));
        assertEquals("Reference Value", defaultOf(Axis.X, PlotType.DOUBLE_MASS));
        // The Optimiser shows a count axis whatever the plot type
        assertEquals("Count", AxisTitles.defaultTitle(Axis.X, PlotType.VALUES, XAxisType.COUNT));
    }

    @Test
    void yDefaultsFollowThePlotType() {
        assertEquals("Value", defaultOf(Axis.Y, PlotType.VALUES));
        assertEquals("Cumulative Value", defaultOf(Axis.Y, PlotType.CUMULATIVE));
        assertEquals("Difference from Reference", defaultOf(Axis.Y2, PlotType.DIFFERENCE));
        for (PlotType type : PlotType.values()) {
            assertEquals(defaultOf(Axis.Y, type), defaultOf(Axis.Y2, type), type.name());
        }
    }

    private static AxisTitles rename(AxisTitles titles, Axis axis, String typed) {
        return titles.renamed(axis, typed, PlotType.VALUES, XAxisType.TIME);
    }

    @Test
    void theRenameDialogsAnswers() {
        AxisTitles flow = rename(AxisTitles.NONE, Axis.Y, "  Flow (ML/d) ");
        assertEquals("Flow (ML/d)", flow.custom(Axis.Y), "trimmed");
        assertEquals(flow, rename(flow, Axis.Y, null), "cancel keeps it");
        assertEquals(AxisTitles.NONE, rename(flow, Axis.Y, "   "), "blank returns to the default");
        assertEquals(AxisTitles.NONE, rename(flow, Axis.Y, " Value "), "the default typed is the default followed");
        // OK on the prefilled default must not pin it, or it would stop following the plot type
        assertEquals(AxisTitles.NONE, rename(AxisTitles.NONE, Axis.X, "Time"));
        assertEquals("Flow (ML/d)", rename(flow, Axis.X, "Water year").custom(Axis.Y), "other axes untouched");
    }

    /** A title is one line of visible text: a no-break space is as blank as a space. */
    @Test
    void aTitleOfSpacesOfAnyKindIsBlank() {
        AxisTitles flow = rename(AxisTitles.NONE, Axis.Y, "Flow");
        assertEquals(AxisTitles.NONE, rename(flow, Axis.Y, "\u00a0"), "a no-break space alone");
        assertEquals(AxisTitles.NONE, rename(flow, Axis.Y, " \u00a0\t\u2003\n"), "spaces of several kinds");
        assertEquals(AxisTitles.NONE, rename(flow, Axis.Y, "Value\u00a0"), "the default with a no-break space after it");
        assertEquals("Flow (ML/d)", rename(AxisTitles.NONE, Axis.Y, "\u00a0Flow\t\n(ML/d)\u00a0").custom(Axis.Y));
        assertEquals(AxisTitles.NONE, AxisTitles.NONE.with(Axis.X, "\u00a0"));
        assertEquals(AxisTitles.NONE, rename(flow, Axis.Y, "\u200b \ufeff"), "zero-width characters alone");
    }

    @Test
    void aTitleOutlivesAPlotTypeChangeAndTheDefaultFollowsIt() {
        AxisTitles flow = rename(AxisTitles.NONE, Axis.Y, "Flow");
        assertEquals("Flow", flow.resolve(Axis.Y, PlotType.CUMULATIVE, XAxisType.TIME));
        assertEquals("Cumulative Value", AxisTitles.NONE.resolve(Axis.Y, PlotType.CUMULATIVE, XAxisType.TIME));
        assertEquals("Time", flow.resolve(Axis.X, PlotType.CUMULATIVE, XAxisType.TIME));
    }

    /** An exceedance plot draws values against probability: its axes must not share a title. */
    @Test
    void noPlotTypeTitlesBothAxesAlike() {
        for (PlotType type : PlotType.values()) {
            assertNotEquals(defaultOf(Axis.X, type), defaultOf(Axis.Y, type), type.name());
        }
    }
}
