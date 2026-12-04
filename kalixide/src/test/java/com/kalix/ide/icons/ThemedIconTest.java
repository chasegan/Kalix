package com.kalix.ide.icons;

import org.junit.jupiter.api.Test;
import org.kordamp.ikonli.fontawesome6.FontAwesomeSolid;

import javax.swing.JLabel;
import javax.swing.JPanel;
import java.awt.Color;
import java.awt.Graphics2D;
import java.awt.image.BufferedImage;

import static org.junit.jupiter.api.Assertions.assertEquals;

/**
 * A themed glyph paints in the icon grey of the surface under it, read when it paints: the
 * nearest opaque ancestor of the component painting it, not that component itself.
 */
class ThemedIconTest {

    private static final int SIZE = 16;
    private static final Color DARK = new Color(0x2b, 0x2b, 0x2b);
    private static final Color LIGHT = new Color(0xf2, 0xf2, 0xf2);

    /** A transparent label on an opaque panel of {@code surface}, as a tree row sits on its tree. */
    private static JLabel labelOn(JPanel surface) {
        JLabel label = new JLabel();
        label.setOpaque(false);
        label.setBackground(Color.MAGENTA);
        surface.add(label);
        return label;
    }

    private static JPanel panel(Color background) {
        JPanel panel = new JPanel();
        panel.setOpaque(true);
        panel.setBackground(background);
        return panel;
    }

    /** The colour at the middle of a solid square glyph painted by {@code c}. */
    private static Color paintedBy(ThemedIcon icon, JLabel c) {
        BufferedImage image = new BufferedImage(icon.getIconWidth(), icon.getIconHeight(),
                BufferedImage.TYPE_INT_ARGB);
        Graphics2D g = image.createGraphics();
        icon.paintIcon(c, g, 0, 0);
        g.dispose();
        return new Color(image.getRGB(icon.getIconWidth() / 2, icon.getIconHeight() / 2), true);
    }

    @Test
    void paintsLightGreyOnADarkSurface() {
        ThemedIcon icon = ThemedIcon.of(FontAwesomeSolid.SQUARE, SIZE);
        assertEquals(Color.LIGHT_GRAY, paintedBy(icon, labelOn(panel(DARK))));
    }

    @Test
    void paintsDarkGreyOnALightSurface() {
        ThemedIcon icon = ThemedIcon.of(FontAwesomeSolid.SQUARE, SIZE);
        assertEquals(Color.DARK_GRAY, paintedBy(icon, labelOn(panel(LIGHT))));
    }

    /** A theme switch changes the surface; the same icon, built once, follows it. */
    @Test
    void followsTheSurfaceWhenItChanges() {
        ThemedIcon icon = ThemedIcon.of(FontAwesomeSolid.SQUARE, SIZE);
        JPanel surface = panel(LIGHT);
        JLabel label = labelOn(surface);
        assertEquals(Color.DARK_GRAY, paintedBy(icon, label));
        surface.setBackground(DARK);
        assertEquals(Color.LIGHT_GRAY, paintedBy(icon, label));
    }

    /** One icon shared by components on different surfaces paints right on each. */
    @Test
    void oneIconServesTwoSurfaces() {
        ThemedIcon icon = ThemedIcon.of(FontAwesomeSolid.SQUARE, SIZE);
        JLabel onDark = labelOn(panel(DARK));
        JLabel onLight = labelOn(panel(LIGHT));
        assertEquals(Color.LIGHT_GRAY, paintedBy(icon, onDark));
        assertEquals(Color.DARK_GRAY, paintedBy(icon, onLight));
    }
}
