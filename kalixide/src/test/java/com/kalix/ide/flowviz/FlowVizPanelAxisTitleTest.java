package com.kalix.ide.flowviz;

import com.kalix.ide.flowviz.data.DataSet;
import com.kalix.ide.flowviz.data.DatasetSeries;
import com.kalix.ide.flowviz.data.TimeSeriesData;
import com.kalix.ide.flowviz.rendering.AxisRenderer;
import com.kalix.ide.flowviz.rendering.ViewPort;
import com.kalix.ide.flowviz.style.LineStyle;
import com.kalix.ide.flowviz.style.StrokeStyle;
import com.kalix.ide.flowviz.transform.PlotType;
import com.kalix.ide.flowviz.transform.XAxisType;

import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

import java.awt.Color;
import java.awt.Font;
import java.awt.FontMetrics;
import java.awt.Graphics2D;
import java.awt.Point;
import java.awt.Rectangle;
import java.awt.event.InputEvent;
import java.awt.event.MouseEvent;
import java.awt.event.MouseListener;
import java.awt.event.MouseMotionListener;
import java.awt.image.BufferedImage;
import java.util.ArrayList;
import java.util.List;
import java.util.Set;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * Drives axis titles through the panel: each is found where it was painted and clear of
 * its tick labels; a press on a title starts no gesture; a rename is one undoable step that
 * Reset clears and Duplicate copies.
 */
class FlowVizPanelAxisTitleTest {

    private static final long DAY = 86_400_000L;
    private static final int WIDTH = 800;
    private static final int HEIGHT = 600;
    // In the X axis band (the plot ends at y 540), well left of the centred title
    private static final Point X_BAND_AWAY_FROM_TITLE = new Point(120, 560);
    // AxisRenderer's: plot edge to tick label, and title glyphs to the edge of their hit area
    private static final int VALUE_LABEL_OFFSET = 8;
    private static final int TITLE_HIT_PADDING = 4;

    private final DatasetSeries flow = new DatasetSeries("/tmp/x.csv", "flow");
    private FlowVizPanel panel;

    @BeforeEach
    void setUp() {
        DataSet dataSet = new DataSet();
        dataSet.addSeries(flow, new TimeSeriesData(
            new long[] {0, DAY, 2 * DAY, 3 * DAY}, new double[] {0, 10, 100, 1000}));
        panel = new FlowVizPanel();
        panel.setSize(WIDTH, HEIGHT);
        panel.setDataSet(dataSet);
        panel.model().update(st -> st.withVisibleSeries(List.of(flow)));
        panel.zoomToFit();
        paint();
    }

    private void paint() {
        BufferedImage image = new BufferedImage(WIDTH, HEIGHT, BufferedImage.TYPE_INT_ARGB);
        Graphics2D g = image.createGraphics();
        try {
            panel.paint(g);
        } finally {
            g.dispose();
        }
    }

    /**
     * The point of {@code axis}' title nearest the plot's centre, or null when there is none:
     * the side of the title that lies in its axis' grab band, where a title and an axis
     * handle compete for the pointer.
     */
    private Point titlePoint(Axis axis) {
        Point centre = new Point(WIDTH / 2, HEIGHT / 2);
        Point best = null;
        for (int y = 0; y < HEIGHT; y += 2) {
            for (int x = 0; x < WIDTH; x += 2) {
                Point p = new Point(x, y);
                if (panel.axisTitleAt(p) == axis && (best == null || p.distance(centre) < best.distance(centre))) {
                    best = p;
                }
            }
        }
        return best;
    }

    /** Puts a second series, much larger than flow, on the right axis and repaints. */
    private void useBothAxes() {
        DatasetSeries large = new DatasetSeries("/tmp/x.csv", "large");
        DataSet dataSet = new DataSet();
        long[] times = {0, DAY, 2 * DAY, 3 * DAY};
        dataSet.addSeries(flow, new TimeSeriesData(times, new double[] {0, 10, 100, 1000}));
        dataSet.addSeries(large, new TimeSeriesData(times, new double[] {5000, 6000, 7000, 8000}));
        panel.setDataSet(dataSet);
        panel.model().update(st -> st.withVisibleSeries(List.of(flow, large)).withSeriesOnRightAxis(large, true));
        paint();
    }

    private MouseEvent event(int id, Point p, int clicks) {
        return new MouseEvent(panel, id, 0, InputEvent.BUTTON1_DOWN_MASK, p.x, p.y, clicks, false, MouseEvent.BUTTON1);
    }

    private void press(Point p) {
        for (MouseListener l : panel.getMouseListeners()) l.mousePressed(event(MouseEvent.MOUSE_PRESSED, p, 1));
    }

    private void dragTo(Point p) {
        for (MouseMotionListener l : panel.getMouseMotionListeners()) l.mouseDragged(event(MouseEvent.MOUSE_DRAGGED, p, 1));
    }

    private void release(Point p) {
        for (MouseListener l : panel.getMouseListeners()) l.mouseReleased(event(MouseEvent.MOUSE_RELEASED, p, 1));
    }

    private void doubleClick(Point p) {
        press(p);
        release(p);
        for (MouseListener l : panel.getMouseListeners()) l.mouseClicked(event(MouseEvent.MOUSE_CLICKED, p, 2));
    }

    /** Zooms the view in so a fit would visibly change it. */
    private ViewPort zoomedIn() {
        ViewPort v = panel.viewportForTests();
        panel.interactionsForTests().applyAxisRanges(
            new long[] {v.getStartTimeMs() + DAY / 2, v.getEndTimeMs() - DAY / 2}, null, null, Set.of());
        return panel.viewportForTests();
    }

    @Test
    void eachAxisTitleIsFoundWhereItWasPainted() {
        assertNotNull(titlePoint(Axis.X));
        assertNotNull(titlePoint(Axis.Y));
        assertNull(titlePoint(Axis.Y2), "no right axis, so no right title");

        useBothAxes();
        Point y2 = titlePoint(Axis.Y2);
        assertNotNull(y2);
        assertTrue(y2.x > WIDTH - 90, "the right title sits in the right margin: " + y2);
    }

    /** Where {@code axis}' title glyphs were painted: its hit area less the pointer's padding. */
    private Rectangle titleGlyphs(Axis axis) {
        Rectangle hit = null;
        for (int y = 0; y < HEIGHT; y++) {
            for (int x = 0; x < WIDTH; x++) {
                if (panel.axisTitleAt(new Point(x, y)) == axis) {
                    Rectangle pixel = new Rectangle(x, y, 1, 1);
                    hit = hit == null ? pixel : hit.union(pixel);
                }
            }
        }
        assertNotNull(hit, axis + " title painted");
        hit.grow(-TITLE_HIT_PADDING, -TITLE_HIT_PADDING);
        return hit;
    }

    /** The widest tick label {@code view} draws; its ticks here are whole numbers, labelled as such. */
    private static int widestLabel(ViewPort view) {
        Graphics2D g = new BufferedImage(1, 1, BufferedImage.TYPE_INT_ARGB).createGraphics();
        try {
            FontMetrics fm = g.getFontMetrics(new Font("Arial", Font.PLAIN, 10));
            int widest = 0;
            for (double tick : new AxisRenderer().calculateValueTicks(view)) {
                int y = view.valueToScreenY(tick);
                if (y >= view.getPlotY() && y <= view.getPlotY() + view.getPlotHeight()) {
                    widest = Math.max(widest, fm.stringWidth(String.format("%.0f", tick)));
                }
            }
            return widest;
        } finally {
            g.dispose();
        }
    }

    /** Tick labels of twelve digits and more: each value axis' title stays clear of them, on the panel. */
    @Test
    void valueAxisTitlesClearWideTickLabels() {
        DatasetSeries large = new DatasetSeries("/tmp/x.csv", "large");
        DataSet dataSet = new DataSet();
        long[] times = {0, DAY, 2 * DAY, 3 * DAY};
        dataSet.addSeries(flow, new TimeSeriesData(times, new double[] {0, 1e11, 2e11, 3e11}));
        dataSet.addSeries(large, new TimeSeriesData(times, new double[] {-4e11, -3e11, -2e11, -1e11}));
        panel.setDataSet(dataSet);
        panel.model().update(st -> st.withVisibleSeries(List.of(flow, large)).withSeriesOnRightAxis(large, true));
        panel.zoomToFit();
        paint();

        ViewPort v = panel.viewportForTests();
        int leftLabels = widestLabel(v);
        int rightLabels = widestLabel(v.forY2());
        assertTrue(leftLabels > 60 && rightLabels > 60, "labels this wide overran the fixed margins");

        Rectangle y = titleGlyphs(Axis.Y);
        Rectangle leftLabelArea = new Rectangle(v.getPlotX() - VALUE_LABEL_OFFSET - leftLabels, v.getPlotY(),
            leftLabels, v.getPlotHeight());
        assertFalse(y.intersects(leftLabelArea), "left title " + y + " on its labels " + leftLabelArea);
        assertTrue(y.x >= 0, "left title on the panel: " + y);

        Rectangle y2 = titleGlyphs(Axis.Y2);
        Rectangle rightLabelArea = new Rectangle(v.getPlotX() + v.getPlotWidth() + VALUE_LABEL_OFFSET, v.getPlotY(),
            rightLabels, v.getPlotHeight());
        assertFalse(y2.intersects(rightLabelArea), "right title " + y2 + " on its labels " + rightLabelArea);
        assertTrue(y2.x + y2.width <= WIDTH, "right title on the panel: " + y2);
    }

    /** Swaps flow's data for twelve-digit values, so the left axis' labels outgrow its margin. */
    private void widenLeftLabels() {
        DataSet dataSet = new DataSet();
        dataSet.addSeries(flow, new TimeSeriesData(
            new long[] {0, DAY, 2 * DAY, 3 * DAY}, new double[] {0, 1e11, 2e11, 3e11}));
        panel.setDataSet(dataSet);
        panel.zoomToFit();
    }

    @Test
    void aDragHoldsTheMarginsUntilItEnds() {
        int plotX = panel.viewportForTests().getPlotX();
        Point inPlot = new Point(WIDTH / 2, HEIGHT / 2);
        press(inPlot);
        widenLeftLabels();
        paint();
        assertEquals(plotX, panel.viewportForTests().getPlotX(), "the plot stays put under the pointer");

        release(inPlot);
        paint();
        assertTrue(panel.viewportForTests().getPlotX() > plotX, "the margin fits the wider labels once the drag ends");
    }

    /**
     * A release can be lost, to a dialog that opens mid-drag for one. The next press is a
     * new gesture, so the margins are not left held by the old one.
     */
    @Test
    void aPressEndsADragWhoseReleaseWasLost() {
        Point inPlot = new Point(WIDTH / 2, HEIGHT / 2);
        press(inPlot);
        assertTrue(panel.interactionsForTests().isGestureActive());

        // A press on a title starts no gesture of its own
        press(titlePoint(Axis.X));
        assertFalse(panel.interactionsForTests().isGestureActive());

        MouseEvent shiftPress = new MouseEvent(panel, MouseEvent.MOUSE_PRESSED, 0,
            InputEvent.BUTTON1_DOWN_MASK | InputEvent.SHIFT_DOWN_MASK, inPlot.x, inPlot.y, 1, false, MouseEvent.BUTTON1);
        for (MouseListener l : panel.getMouseListeners()) l.mousePressed(shiftPress);
        assertTrue(panel.interactionsForTests().isGestureActive(), "a zoom rectangle is a gesture");
        press(titlePoint(Axis.X));
        assertFalse(panel.interactionsForTests().isGestureActive());
    }

    @Test
    void aNarrowPanelKeepsAPlotToDrawOn() {
        useBothAxes();
        widenLeftLabels();
        panel.setSize(150, HEIGHT);
        paint();
        assertTrue(panel.viewportForTests().getPlotWidth() > 0, "plot width " + panel.viewportForTests().getPlotWidth());
    }

    /**
     * A double-click on a title asks for that axis' title, prefilled with the one it shows,
     * and takes the answer. It fits nothing: a title lies in its axis' band, where a
     * double-click otherwise fits the axis.
     */
    @Test
    void aDoubleClickOnEachTitleRenamesItAndFitsNothing() {
        useBothAxes();
        List<String> asked = new ArrayList<>();
        panel.interactionsForTests().setTitlePromptForTests((prompt, shown) -> {
            asked.add(prompt + " " + shown);
            return "New " + shown;
        });
        // Every axis away from its fit, so a fit of any of them would show
        panel.interactionsForTests().applyAxisRanges(
            new long[] {DAY / 2, 2 * DAY}, new double[] {100, 500}, new double[] {5500, 6500}, Set.of(Axis.Y, Axis.Y2));
        paint();

        doubleClick(titlePoint(Axis.X));
        paint();
        doubleClick(titlePoint(Axis.Y));
        paint();
        doubleClick(titlePoint(Axis.Y2));

        assertEquals(List.of("Title for X axis: Time", "Title for Y axis (left): Value",
            "Title for Y axis (right): Value"), asked);
        assertEquals("New Time", panel.axisTitle(Axis.X));
        assertEquals("New Value", panel.axisTitle(Axis.Y));
        assertEquals("New Value", panel.axisTitle(Axis.Y2));
        ViewPort view = panel.viewportForTests();
        assertEquals(List.of(DAY / 2, 2 * DAY), List.of(view.getStartTimeMs(), view.getEndTimeMs()), "X was not fitted");
        assertEquals(List.of(100.0, 500.0), List.of(view.getMinValue(), view.getMaxValue()), "Y was not fitted");
        assertEquals(List.of(5500.0, 6500.0), List.of(view.getY2MinValue(), view.getY2MaxValue()), "Y2 was not fitted");
    }

    @Test
    void aCancelledRenameKeepsTheTitle() {
        panel.interactionsForTests().applyAxisTitle(Axis.X, "Water year");
        paint();
        panel.interactionsForTests().setTitlePromptForTests((prompt, shown) -> null);

        doubleClick(titlePoint(Axis.X));

        assertEquals("Water year", panel.axisTitle(Axis.X));
    }

    @Test
    void doubleClickElsewhereOnTheAxisStillFitsIt() {
        ViewPort zoomed = zoomedIn();
        assertNull(panel.axisTitleAt(X_BAND_AWAY_FROM_TITLE));
        doubleClick(X_BAND_AWAY_FROM_TITLE);
        assertNotEquals(zoomed.getStartTimeMs(), panel.viewportForTests().getStartTimeMs(), "the time axis was fitted");
    }

    @Test
    void aDragFromATitleNeitherPansNorDragsTheAxis() {
        for (Axis axis : List.of(Axis.X, Axis.Y)) {
            ViewPort before = panel.viewportForTests();
            boolean autoRange = panel.isAutoRange(Axis.Y);
            Point title = titlePoint(axis);
            // In the axis' grab band (50 px deep), so a missed title would start an axis drag here
            ViewPort v = panel.viewportForTests();
            assertTrue(axis == Axis.X ? title.y < v.getPlotY() + v.getPlotHeight() + 50 : title.x >= v.getPlotX() - 50,
                axis + " title point " + title);
            press(title);
            dragTo(new Point(title.x + 30, title.y + 30));
            release(new Point(title.x + 30, title.y + 30));
            assertEquals(before.getStartTimeMs(), panel.viewportForTests().getStartTimeMs(), axis + " title");
            assertEquals(before.getEndTimeMs(), panel.viewportForTests().getEndTimeMs(), axis + " title");
            assertEquals(before.getMinValue(), panel.viewportForTests().getMinValue(), axis + " title");
            assertEquals(before.getMaxValue(), panel.viewportForTests().getMaxValue(), axis + " title");
            assertEquals(autoRange, panel.isAutoRange(Axis.Y), axis + " title");
            assertNull(panel.interactionsForTests().axisCursorAt(title), "no resize cursor over the " + axis + " title");
        }
    }

    @Test
    void aRenameIsOneUndoableStep() {
        int entries = panel.model().size();
        panel.interactionsForTests().applyAxisTitle(Axis.Y, "  Flow (ML/d) ");
        assertEquals("Flow (ML/d)", panel.axisTitle(Axis.Y));
        assertEquals(entries + 1, panel.model().size(), "one entry for the rename");

        panel.undo();
        assertEquals("Value", panel.axisTitle(Axis.Y));
        panel.redo();
        assertEquals("Flow (ML/d)", panel.axisTitle(Axis.Y));
    }

    @Test
    void anAnswerThatChangesNothingRecordsNothing() {
        int entries = panel.model().size();
        panel.interactionsForTests().applyAxisTitle(Axis.Y, null);
        panel.interactionsForTests().applyAxisTitle(Axis.Y, "Value");
        panel.interactionsForTests().applyAxisTitle(Axis.X, "Time");
        assertEquals(entries, panel.model().size());
    }

    @Test
    void aClearedTitleFollowsThePlotTypeAgain() {
        panel.interactionsForTests().applyAxisTitle(Axis.Y, "Flow");
        panel.model().update(st -> st.withPlotType(PlotType.CUMULATIVE));
        assertEquals("Flow", panel.axisTitle(Axis.Y), "a title survives a plot-type change");
        panel.interactionsForTests().applyAxisTitle(Axis.Y, "");
        assertEquals("Cumulative Value", panel.axisTitle(Axis.Y));
    }

    /** The X title goes with a change of what X holds, in the same step: undo brings it back. */
    @Test
    void anXTitleDroppedByAPlotTypeChangeComesBackOnUndo() {
        panel.interactionsForTests().applyAxisTitle(Axis.X, "Water year");
        panel.interactionsForTests().applyAxisTitle(Axis.Y, "Flow");
        int entries = panel.model().size();

        panel.model().update(st -> st.withPlotType(PlotType.EXCEEDANCE));
        assertEquals("Exceedance Probability (%)", panel.axisTitle(Axis.X));
        assertEquals("Flow", panel.axisTitle(Axis.Y));
        assertEquals(entries + 1, panel.model().size(), "one entry for the plot type and the title");

        panel.undo();
        assertEquals(PlotType.VALUES, panel.model().current().getPlotType());
        assertEquals("Water year", panel.axisTitle(Axis.X));
    }

    @Test
    void theOptimisersCountAxisKeepsItsTitle() {
        panel.setXAxisType(XAxisType.COUNT);
        assertEquals("Count", panel.axisTitle(Axis.X));
    }

    @Test
    void resetClearsTheTitlesAndDuplicateCopiesThem() {
        VisualizationTabManager mgr = new VisualizationTabManager(new DataSet(),
            ref -> new LineStyle(Color.BLACK, StrokeStyle.values()[0]));
        FlowVizPanel tab = mgr.addPlotTab(FlowVizState.defaults());
        tab.interactionsForTests().applyAxisTitle(Axis.X, "Water year");

        FlowVizState copied = mgr.duplicateTab(mgr.tabAt(0)).model().current();
        assertEquals("Water year", copied.getAxisTitles().custom(Axis.X));

        mgr.resetTabAt(0);
        assertEquals(AxisTitles.NONE, tab.model().current().getAxisTitles());
        assertFalse(tab.model().current().getAxisTitles().equals(copied.getAxisTitles()));
    }
}
