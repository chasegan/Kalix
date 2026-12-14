package com.kalix.ide.flowviz.rendering;

import com.kalix.ide.flowviz.transform.XAxisType;
import com.kalix.ide.flowviz.transform.YAxisScale;

import org.junit.jupiter.api.Test;

import java.awt.Graphics2D;
import java.awt.Rectangle;
import java.awt.image.BufferedImage;

import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * Pins where {@link AxisRenderer} records its titles: beside the axis each names, clear of
 * the plot and the tick labels, inside the panel, and in the panel's coordinates whatever
 * transform the screen paints through (a HiDPI scale, a translated child graphics).
 */
class AxisRendererTitlesTest {

    private static final long DAY = 86_400_000L;
    private static final int PANEL_WIDTH = 800;
    private static final int PANEL_HEIGHT = 400;
    private static final int PLOT_X = 80;
    private static final int PLOT_Y = 20;
    private static final int PLOT_WIDTH = 630;
    private static final int PLOT_HEIGHT = 320;

    private final AxisRenderer renderer = new AxisRenderer();

    private static ViewPort viewport(int plotX) {
        return new ViewPort(0, 10 * DAY, 0, 1000, plotX, PLOT_Y, PLOT_WIDTH, PLOT_HEIGHT,
            YAxisScale.LINEAR, XAxisType.TIME).withY2Bounds(0, 123456);
    }

    /**
     * Paints the axes onto {@code image}, through a 150% scale and a translation when
     * {@code scaled}, and returns the renderer's bounds for the X, Y and right titles.
     */
    private Rectangle[] paint(BufferedImage image, ViewPort viewport, boolean scaled, int panelWidth,
                              String xTitle, String yTitle, String y2Title) {
        Graphics2D g = image.createGraphics();
        try {
            if (scaled) {
                g.translate(7, 11);
                g.scale(1.5, 1.5);
            }
            PlotColors colors = PlotColors.fromUIManager();
            renderer.drawAxes(g, viewport, renderer.calculateAxisInfo(viewport), colors, xTitle, yTitle);
            renderer.drawRightValueAxis(g, viewport.forY2(), colors, y2Title, panelWidth);
        } finally {
            g.dispose();
        }
        return new Rectangle[] {renderer.xTitleBounds(), renderer.yTitleBounds(), renderer.y2TitleBounds()};
    }

    private Rectangle[] paint(ViewPort viewport, boolean scaled, int panelWidth) {
        return paint(newImage(), viewport, scaled, panelWidth, "Time", "Flow (ML/d)", "Storage");
    }

    private static BufferedImage newImage() {
        return new BufferedImage(PANEL_WIDTH * 2, PANEL_HEIGHT * 2, BufferedImage.TYPE_INT_ARGB);
    }

    private static void assertBesideTheirAxes(Rectangle[] bounds) {
        Rectangle plot = new Rectangle(PLOT_X, PLOT_Y, PLOT_WIDTH, PLOT_HEIGHT);
        int plotBottom = PLOT_Y + PLOT_HEIGHT;
        int plotRight = PLOT_X + PLOT_WIDTH;
        int middleX = PLOT_X + PLOT_WIDTH / 2;
        int middleY = PLOT_Y + PLOT_HEIGHT / 2;
        for (Rectangle b : bounds) {
            assertNotNull(b);
            assertFalse(b.intersects(plot), b + " overlaps the plot");
        }

        Rectangle x = bounds[0];
        assertTrue(x.y > plotBottom + 20, "X title below the tick labels: " + x);
        assertTrue(x.x < middleX && x.x + x.width > middleX, "X title centred: " + x);

        Rectangle y = bounds[1];
        assertTrue(y.x + y.width < PLOT_X - 20, "Y title left of the tick labels: " + y);
        assertTrue(y.y < middleY && y.y + y.height > middleY, "Y title centred: " + y);
        assertTrue(y.height > y.width, "Y title reads upwards: " + y);

        Rectangle y2 = bounds[2];
        assertTrue(y2.x > plotRight + 20, "right title beyond the tick labels: " + y2);
        assertTrue(y2.y < middleY && y2.y + y2.height > middleY, "right title centred: " + y2);
        assertTrue(y2.height > y2.width, "right title reads upwards: " + y2);
    }

    @Test
    void titlesAreRecordedBesideTheAxesTheyName() {
        assertBesideTheirAxes(paint(viewport(PLOT_X), false, PANEL_WIDTH));
    }

    /** The bounds come from the metrics, not the transform: a 150% screen hits the same place. */
    @Test
    void boundsStayInPanelCoordinatesThroughAScaledGraphics() {
        Rectangle[] plain = paint(viewport(PLOT_X), false, PANEL_WIDTH);
        Rectangle[] scaled = paint(viewport(PLOT_X), true, PANEL_WIDTH);
        assertBesideTheirAxes(scaled);
        // Text measures a few pixels differently at another scale; bounds read back through
        // the transform would be off by half the panel
        int tolerance = 8;
        for (int i = 0; i < plain.length; i++) {
            Rectangle a = plain[i];
            Rectangle b = scaled[i];
            assertTrue(Math.abs(a.getCenterX() - b.getCenterX()) <= tolerance
                    && Math.abs(a.getCenterY() - b.getCenterY()) <= tolerance,
                "title " + i + " moved with the transform: " + a + " vs " + b);
        }
    }

    /**
     * The bounds are where the glyphs are: every pixel the titles add lies inside them, and
     * they are no bigger than the glyphs plus the pointer's padding.
     */
    @Test
    void boundsHoldThePixelsTheTitlesPaint() {
        BufferedImage untitled = newImage();
        paint(untitled, viewport(PLOT_X), false, PANEL_WIDTH, "", "", "");
        BufferedImage titled = newImage();
        Rectangle[] bounds = paint(titled, viewport(PLOT_X), false, PANEL_WIDTH,
            "Water year (y)", "Flow (ML/d)", "Storage (GL)");

        Rectangle[] inked = new Rectangle[bounds.length];
        for (int py = 0; py < titled.getHeight(); py++) {
            for (int px = 0; px < titled.getWidth(); px++) {
                if (titled.getRGB(px, py) == untitled.getRGB(px, py)) {
                    continue;
                }
                int owner = -1;
                for (int i = 0; i < bounds.length; i++) {
                    if (bounds[i].contains(px, py)) {
                        owner = i;
                    }
                }
                assertTrue(owner >= 0, "title pixel (" + px + ", " + py + ") outside every title's bounds");
                Rectangle pixel = new Rectangle(px, py, 1, 1);
                inked[owner] = inked[owner] == null ? pixel : inked[owner].union(pixel);
            }
        }
        // Padding (4) plus the gap between the ink and the font's ascent or descent; the
        // titles hold capitals, parentheses and descenders so the ink spans most of that
        int slack = 10;
        for (int i = 0; i < bounds.length; i++) {
            assertNotNull(inked[i], "title " + i + " painted nothing inside its bounds");
            Rectangle inner = new Rectangle(bounds[i]);
            inner.grow(-slack, -slack);
            assertTrue(inner.isEmpty() || inked[i].contains(inner),
                "title " + i + "'s bounds " + bounds[i] + " are much bigger than its glyphs " + inked[i]);
        }
    }

    @Test
    void valueAxisTitlesStayInsideThePanel() {
        // No room left of the plot, and a panel that ends just past the right axis' labels
        int plotX = 4;
        int narrowPanel = plotX + PLOT_WIDTH + 40;
        Rectangle[] bounds = paint(viewport(plotX), false, narrowPanel);
        assertTrue(bounds[1].x + 4 >= 0, "left title kept on the panel: " + bounds[1]);
        assertTrue(bounds[2].x + bounds[2].width - 4 <= narrowPanel, "right title kept on the panel: " + bounds[2]);
    }

    @Test
    void clearingForgetsEveryTitle() {
        paint(viewport(PLOT_X), false, PANEL_WIDTH);
        renderer.clearTitleBounds();
        assertNull(renderer.xTitleBounds());
        assertNull(renderer.yTitleBounds());
        assertNull(renderer.y2TitleBounds());
    }
}
