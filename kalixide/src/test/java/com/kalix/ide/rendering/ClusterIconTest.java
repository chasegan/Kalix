package com.kalix.ide.rendering;

import com.kalix.ide.themes.NodeTheme;
import org.junit.jupiter.api.Test;

import java.awt.Color;
import java.awt.FontMetrics;
import java.awt.Graphics2D;
import java.awt.Rectangle;
import java.awt.geom.Rectangle2D;
import java.awt.image.BufferedImage;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * A collapsed cluster's icon: a 34 × 24 face, a back card 3 px down and right, the pair
 * centred on the members' centroid, in fixed greys. The sizes are written as numbers, not
 * computed from the constants they check.
 */
class ClusterIconTest {

    @Test
    void theFaceIsThirtyFourByTwentyFourUpAndLeftOfTheBackCard() {
        assertEquals(new Rectangle2D.Double(81.5, 36.5, 34, 24), ClusterIcon.face(100, 50));
        assertEquals(new Rectangle2D.Double(84.5, 39.5, 34, 24), ClusterIcon.back(100, 50));
    }

    @Test
    void theTwoCardsTogetherAreCentredOnTheCentroid() {
        Rectangle2D both = ClusterIcon.face(100, 50).createUnion(ClusterIcon.back(100, 50));
        assertEquals(100, both.getCenterX(), 1e-9);
        assertEquals(50, both.getCenterY(), 1e-9);
    }

    @Test
    void theNameIsDrawnBelowTheCards() {
        BufferedImage scratch = new BufferedImage(1, 1, BufferedImage.TYPE_INT_ARGB);
        Graphics2D g2d = scratch.createGraphics();
        try {
            NodeTheme.TextStyle style = new NodeTheme().getCurrentTextStyle();
            FontMetrics fm = g2d.getFontMetrics(style.getFont());
            Rectangle name = ClusterBox.labelStrip(100, 50 + ClusterIcon.LABEL_DROP, 0,
                    fm.stringWidth("farm"), MapRenderer.textMetrics(fm, style));
            double cardsBottom = ClusterIcon.back(100, 50).getMaxY();
            assertTrue(name.getMinY() >= cardsBottom,
                    "the name's strip starts at " + name.getMinY() + ", the cards end at " + cardsBottom);
        } finally {
            g2d.dispose();
        }
    }

    @Test
    void theColoursAreFixedGreys() {
        assertEquals(new Color(0xbd, 0xbd, 0xbd), ClusterIcon.BACK);
        assertEquals(new Color(0xd9, 0xd9, 0xd9), ClusterIcon.FACE);
        assertEquals(new Color(0x55, 0x55, 0x55), ClusterIcon.BORDER);
        assertEquals(new Color(0x33, 0x33, 0x33), ClusterIcon.COUNT);
    }
}
