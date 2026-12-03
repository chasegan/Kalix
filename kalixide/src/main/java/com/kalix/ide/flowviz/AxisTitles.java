package com.kalix.ide.flowviz;

import com.kalix.ide.flowviz.transform.PlotType;
import com.kalix.ide.flowviz.transform.XAxisType;

/**
 * The plot's axis titles. Each axis has a default: X names what the axis holds, the Y
 * axes name what the plot type draws.
 */
public final class AxisTitles {

    private AxisTitles() {
    }

    /**
     * The title {@code axis} has when nobody has named it. X follows {@code xAxisType}, the
     * axis the plot actually shows, which an owner may set apart from the plot type (the
     * Optimiser's count axis); the Y axes follow {@code plotType}.
     */
    public static String defaultTitle(Axis axis, PlotType plotType, XAxisType xAxisType) {
        return switch (axis) {
            case X -> switch (xAxisType) {
                case TIME -> "Time";
                case PERCENTILE -> "Exceedance Probability (%)";
                case COUNT -> "Count";
                case NUMERIC -> "Reference Value";
            };
            case Y, Y2 -> plotType.getYAxisLabel();
        };
    }
}
