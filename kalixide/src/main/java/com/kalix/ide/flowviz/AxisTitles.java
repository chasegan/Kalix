package com.kalix.ide.flowviz;

import com.kalix.ide.flowviz.transform.PlotType;
import com.kalix.ide.flowviz.transform.XAxisType;

import java.util.Objects;
import java.util.regex.Pattern;

/**
 * The plot's axis titles. Each axis has a default: X names what the axis holds, the Y
 * axes name what the plot type draws. A title the user gives an axis replaces its default
 * until it is cleared; {@link FlowVizState#withPlotType} clears the X title when X comes
 * to hold something else. An axis without one follows the default. Immutable, so a
 * {@link FlowVizState} can hold it.
 */
public final class AxisTitles {

    /** Every axis on its default. */
    public static final AxisTitles NONE = new AxisTitles(null, null, null);

    // White space and every Unicode separator, the no-break space among them
    private static final Pattern SPACE_RUN = Pattern.compile("[\\s\\p{Z}]+");

    // The user's title per axis; null follows the default
    private final String x;
    private final String y;
    private final String y2;

    private AxisTitles(String x, String y, String y2) {
        this.x = x;
        this.y = y;
        this.y2 = y2;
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

    /** The title the user gave {@code axis}, or null when it follows its default. */
    public String custom(Axis axis) {
        return switch (axis) {
            case X -> x;
            case Y -> y;
            case Y2 -> y2;
        };
    }

    /** The title {@code axis} shows: the user's, else its default. */
    public String resolve(Axis axis, PlotType plotType, XAxisType xAxisType) {
        String custom = custom(axis);
        return custom != null ? custom : defaultTitle(axis, plotType, xAxisType);
    }

    /** These titles with {@code axis} given {@code title}, tidied; a null or blank one returns it to its default. */
    AxisTitles with(Axis axis, String title) {
        String t = tidied(title);
        return new AxisTitles(axis == Axis.X ? t : x, axis == Axis.Y ? t : y, axis == Axis.Y2 ? t : y2);
    }

    /**
     * What the rename dialog's answer {@code typed} makes of these titles. A cancelled
     * dialog answers null, and nothing changes. A blank answer, or the axis' default,
     * returns the axis to its default, so it keeps moving with the plot type. Anything
     * else becomes the axis' title, tidied.
     */
    public AxisTitles renamed(Axis axis, String typed, PlotType plotType, XAxisType xAxisType) {
        if (typed == null) {
            return this;
        }
        String title = tidied(typed);
        if (defaultTitle(axis, plotType, xAxisType).equals(title)) {
            title = null;
        }
        return with(axis, title);
    }

    /**
     * {@code title} as one line of text: each run of spaces, tabs and line breaks becomes
     * one space, and those at the ends go. The no-break space and its kin count, which
     * {@link String#trim} and {@link String#isBlank} leave alone; a title made of them
     * would be drawn as nothing, with nothing to double-click. Null when nothing is left
     * to see: a title of only zero-width characters, as a paste can carry, is blank too.
     */
    private static String tidied(String title) {
        if (title == null) {
            return null;
        }
        String t = SPACE_RUN.matcher(title).replaceAll(" ").strip();
        return t.codePoints().allMatch(AxisTitles::isUnseen) ? null : t;
    }

    private static boolean isUnseen(int codePoint) {
        int type = Character.getType(codePoint);
        return type == Character.FORMAT || type == Character.CONTROL || Character.isSpaceChar(codePoint);
    }

    @Override
    public boolean equals(Object o) {
        if (this == o) return true;
        if (!(o instanceof AxisTitles t)) return false;
        return Objects.equals(x, t.x) && Objects.equals(y, t.y) && Objects.equals(y2, t.y2);
    }

    @Override
    public int hashCode() {
        return Objects.hash(x, y, y2);
    }

    @Override
    public String toString() {
        return "AxisTitles[x=" + x + ", y=" + y + ", y2=" + y2 + "]";
    }
}
