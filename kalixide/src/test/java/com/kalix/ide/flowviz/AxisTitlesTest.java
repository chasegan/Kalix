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

    /** An exceedance plot draws values against probability: its axes must not share a title. */
    @Test
    void noPlotTypeTitlesBothAxesAlike() {
        for (PlotType type : PlotType.values()) {
            assertNotEquals(defaultOf(Axis.X, type), defaultOf(Axis.Y, type), type.name());
        }
    }
}
