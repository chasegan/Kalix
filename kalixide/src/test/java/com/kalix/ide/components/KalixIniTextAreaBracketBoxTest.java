package com.kalix.ide.components;

import org.junit.jupiter.api.Test;
import org.junit.jupiter.params.ParameterizedTest;
import org.junit.jupiter.params.provider.ValueSource;

import java.awt.Graphics2D;
import java.awt.Rectangle;
import java.awt.image.BufferedImage;

import static org.junit.jupiter.api.Assertions.assertInstanceOf;
import static org.junit.jupiter.api.Assertions.assertNotEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** The matched-bracket box stays inside the bracket's bounds, which is all the library repaints. */
class KalixIniTextAreaBracketBoxTest {

    private static final int SENTINEL = 0xFF123456;

    @Test
    void theEditorPaintsItsOwnBracketBox() {
        assertInstanceOf(KalixIniTextArea.BracketBoxUI.class, new KalixIniTextArea().getUI());
    }

    @ParameterizedTest
    @ValueSource(doubles = {1.0, 1.25, 1.5, 2.0})
    void theBoxPaintsNothingOutsideTheBracketsBounds(double scale) {
        KalixIniTextArea textArea = new KalixIniTextArea();
        KalixIniTextArea.BracketBoxUI ui = (KalixIniTextArea.BracketBoxUI) textArea.getUI();
        Rectangle bracket = new Rectangle(10, 10, 7, 17);
        BufferedImage image = new BufferedImage(80, 80, BufferedImage.TYPE_INT_ARGB);
        for (int y = 0; y < 80; y++) for (int x = 0; x < 80; x++) image.setRGB(x, y, SENTINEL);
        Graphics2D g = image.createGraphics();
        g.scale(scale, scale);
        ui.paintMatchedBracketImpl(g, textArea, bracket);
        g.dispose();

        // The device pixels a repaint of the bracket's bounds covers
        int x0 = (int) Math.floor(bracket.x * scale), y0 = (int) Math.floor(bracket.y * scale);
        int x1 = (int) Math.ceil(bracket.getMaxX() * scale), y1 = (int) Math.ceil(bracket.getMaxY() * scale);
        for (int y = 0; y < 80; y++) {
            for (int x = 0; x < 80; x++) {
                boolean inside = x >= x0 && x < x1 && y >= y0 && y < y1;
                assertTrue(inside || image.getRGB(x, y) == SENTINEL,
                    "pixel (" + x + ", " + y + ") painted outside the bracket's bounds at scale " + scale);
            }
        }
        assertNotEquals(SENTINEL, image.getRGB(x0, y0), "the border's top-left corner is painted");
        // The middle of the bounds' last user-space pixel, which a fractional scale may not fill to its edge
        int xLast = (int) ((bracket.getMaxX() - 0.5) * scale), yLast = (int) ((bracket.getMaxY() - 0.5) * scale);
        assertNotEquals(SENTINEL, image.getRGB(xLast, yLast), "and its bottom-right corner");
    }
}
