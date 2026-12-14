package com.kalix.ide.flowviz.rendering;

/**
 * The titles one paint draws on the axes. {@code y2} is drawn only while the plot has a
 * right axis.
 */
public record AxisTitleText(String x, String y, String y2) {
}
