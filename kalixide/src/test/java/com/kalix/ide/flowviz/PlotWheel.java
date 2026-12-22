package com.kalix.ide.flowviz;

import com.kalix.ide.flowviz.rendering.ViewPort;

import java.awt.Point;
import java.awt.event.MouseWheelEvent;
import java.awt.event.MouseWheelListener;

/** The mouse wheel for plot tests: one notch at the centre of the plot area. */
final class PlotWheel {

    /** What one notch of the wheel zooms by. */
    static final double NOTCH = 1.1;

    private PlotWheel() {
    }

    /** The centre of {@code panel}'s plot area. */
    static Point centre(FlowVizPanel panel) {
        ViewPort view = panel.viewportForTests();
        return new Point(view.getPlotX() + view.getPlotWidth() / 2, view.getPlotY() + view.getPlotHeight() / 2);
    }

    /** Scrolls one notch in at the centre of {@code panel}'s plot area, which zooms in. */
    static void zoomIn(FlowVizPanel panel) {
        Point at = centre(panel);
        MouseWheelEvent notch = new MouseWheelEvent(panel, MouseWheelEvent.MOUSE_WHEEL, 0, 0, at.x, at.y,
            0, false, MouseWheelEvent.WHEEL_UNIT_SCROLL, 1, -1);
        for (MouseWheelListener listener : panel.getMouseWheelListeners()) {
            listener.mouseWheelMoved(notch);
        }
    }
}
