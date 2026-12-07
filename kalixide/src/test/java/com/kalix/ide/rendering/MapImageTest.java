package com.kalix.ide.rendering;

import org.junit.jupiter.api.Test;

import java.awt.Color;
import java.awt.Graphics2D;
import java.awt.Rectangle;
import java.awt.geom.Rectangle2D;
import java.awt.image.BufferedImage;
import java.util.ArrayList;
import java.util.List;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;

class MapImageTest {

    private static final Color BACKGROUND = Color.WHITE;
    private static final Color INK = Color.RED;
    private static final Rectangle2D ORIGIN = new Rectangle2D.Double(0, 0, 0, 0);

    /** Fills boxes given in map pixels at a pan of zero. */
    private static MapImage.Painter boxes(Rectangle... boxes) {
        return (g, width, height, panX, panY, gridlines) -> {
            g.setColor(INK);
            for (Rectangle box : boxes) {
                g.fillRect((int) panX + box.x, (int) panY + box.y, box.width, box.height);
            }
        };
    }

    @Test
    void theImageIsTheDrawingAndAMargin() throws MapImage.TooLargeException {
        BufferedImage image = MapImage.render(ORIGIN, BACKGROUND, boxes(new Rectangle(-5, -5, 10, 20))).image();

        assertEquals((10 + 2 * MapImage.MARGIN) * MapImage.SCALE, image.getWidth());
        assertEquals((20 + 2 * MapImage.MARGIN) * MapImage.SCALE, image.getHeight());
        int edge = MapImage.MARGIN * MapImage.SCALE;
        assertEquals(BACKGROUND.getRGB(), image.getRGB(edge - 1, edge - 1));
        assertEquals(INK.getRGB(), image.getRGB(edge, edge));
        assertEquals(INK.getRGB(), image.getRGB(image.getWidth() - edge - 1, image.getHeight() - edge - 1));
        assertEquals(BACKGROUND.getRGB(), image.getRGB(image.getWidth() - edge, image.getHeight() - edge));
    }

    @Test
    void drawingThatRunsFarBeyondTheAnchorsIsStillInside() throws MapImage.TooLargeException {
        // Both boxes start at the anchors and run past the first reach, on opposite sides.
        BufferedImage image = MapImage.render(ORIGIN, BACKGROUND,
                boxes(new Rectangle(-1000, 0, 1000, 10), new Rectangle(0, 300, 510, 10))).image();

        assertEquals((1510 + 2 * MapImage.MARGIN) * MapImage.SCALE, image.getWidth());
        assertEquals((310 + 2 * MapImage.MARGIN) * MapImage.SCALE, image.getHeight());
    }

    @Test
    void drawingThatRunsFarToTheRightAndBelowIsStillInside() throws MapImage.TooLargeException {
        BufferedImage image = MapImage.render(ORIGIN, BACKGROUND,
                boxes(new Rectangle(0, 0, 900, 10), new Rectangle(0, 0, 10, 700))).image();

        assertEquals((900 + 2 * MapImage.MARGIN) * MapImage.SCALE, image.getWidth());
        assertEquals((700 + 2 * MapImage.MARGIN) * MapImage.SCALE, image.getHeight());
    }

    @Test
    void aDiagramThatFitsIsDrawnThoughTheSearchForItIsWider() throws MapImage.TooLargeException {
        // The image holds under the limit; the first search, a reach wider on every side, does not.
        Rectangle2D anchors = new Rectangle2D.Double(0, 0, 7600, 7600);
        BufferedImage image = MapImage.render(anchors, BACKGROUND, boxes(new Rectangle(-300, 0, 7900, 7600))).image();

        assertEquals(7900 + 2 * MapImage.MARGIN, image.getWidth());
        assertEquals(7600 + 2 * MapImage.MARGIN, image.getHeight());
    }

    @Test
    void drawingIsMeasuredAcrossTheStripsOfATallSearch() throws MapImage.TooLargeException {
        BufferedImage image = MapImage.render(new Rectangle2D.Double(0, 0, 6000, 6000), BACKGROUND,
                boxes(new Rectangle(0, 0, 10, 10), new Rectangle(5990, 5990, 10, 10))).image();

        assertEquals(6000 + 2 * MapImage.MARGIN, image.getWidth());
        assertEquals(6000 + 2 * MapImage.MARGIN, image.getHeight());
    }

    @Test
    void theAnchorsDoNotHaveToBeAtTheOrigin() throws MapImage.TooLargeException {
        Rectangle2D anchors = new Rectangle2D.Double(-40_000.5, 70_000.25, 100, 50);
        BufferedImage image = MapImage.render(anchors, BACKGROUND,
                boxes(new Rectangle(-40_000, 70_000, 100, 50))).image();

        assertEquals((100 + 2 * MapImage.MARGIN) * MapImage.SCALE, image.getWidth());
        assertEquals((50 + 2 * MapImage.MARGIN) * MapImage.SCALE, image.getHeight());
    }

    @Test
    void aPainterThatDrawsNothingGivesNoImage() throws MapImage.TooLargeException {
        assertNull(MapImage.render(ORIGIN, BACKGROUND, boxes()));
    }

    @Test
    void gridlinesAreDrawnOnTheImageButNotMeasured() throws MapImage.TooLargeException {
        List<Boolean> asked = new ArrayList<>();
        MapImage.Painter painter = (g, width, height, panX, panY, gridlines) -> {
            asked.add(gridlines);
            if (gridlines) {
                g.setColor(Color.BLUE);
                g.fillRect(0, 0, width, height);
            }
            boxes(new Rectangle(0, 0, 10, 10)).paint(g, width, height, panX, panY, gridlines);
        };

        BufferedImage image = MapImage.render(ORIGIN, BACKGROUND, painter).image();

        assertEquals(List.of(false, true), asked);
        assertEquals((10 + 2 * MapImage.MARGIN) * MapImage.SCALE, image.getWidth());
        assertEquals(Color.BLUE.getRGB(), image.getRGB(0, 0));
    }

    @Test
    void aDiagramTooLargeForTheFullScaleIsDrawnAtOne() throws MapImage.TooLargeException {
        MapImage.Drawn drawn = MapImage.render(new Rectangle2D.Double(0, 0, 5000, 5000), BACKGROUND,
                boxes(new Rectangle(0, 0, 5000, 5000)));

        assertEquals(5000 + 2 * MapImage.MARGIN, drawn.image().getWidth());
        assertEquals(5000 + 2 * MapImage.MARGIN, drawn.image().getHeight());
        assertEquals(1, drawn.scale());
        assertEquals(96, drawn.pixelsPerInch());
    }

    @Test
    void anImageAtTheFullScaleHasTwiceThePixelsToTheInch() throws MapImage.TooLargeException {
        MapImage.Drawn drawn = MapImage.render(ORIGIN, BACKGROUND, boxes(new Rectangle(0, 0, 10, 10)));

        assertEquals(MapImage.SCALE, drawn.scale());
        assertEquals(192, drawn.pixelsPerInch());
    }

    @Test
    void aDiagramTooLargeToHoldIsRefused() {
        Rectangle2D wide = new Rectangle2D.Double(0, 0, 100_000, 100_000);
        assertThrows(MapImage.TooLargeException.class,
                () -> MapImage.render(wide, BACKGROUND, boxes(new Rectangle(0, 0, 10, 10))));

        Rectangle2D beyondArithmetic = new Rectangle2D.Double(0, 0, 1e300, 10);
        assertThrows(MapImage.TooLargeException.class,
                () -> MapImage.render(beyondArithmetic, BACKGROUND, boxes(new Rectangle(0, 0, 10, 10))));
    }

    @Test
    void paintedBoundsHoldEveryPixelThatIsNotClear() {
        BufferedImage canvas = new BufferedImage(50, 40, BufferedImage.TYPE_INT_ARGB);
        assertNull(MapImage.paintedBounds(canvas));

        Graphics2D g = canvas.createGraphics();
        g.setColor(new Color(0, 0, 0, 1));
        g.fillRect(7, 3, 1, 1);
        g.setColor(INK);
        g.fillRect(20, 30, 5, 2);
        g.dispose();

        assertEquals(new Rectangle(7, 3, 18, 29), MapImage.paintedBounds(canvas));
    }
}
