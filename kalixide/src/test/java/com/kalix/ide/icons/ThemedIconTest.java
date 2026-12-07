package com.kalix.ide.icons;

import com.kalix.ide.utils.ThemeUtils;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.Test;
import org.kordamp.ikonli.fontawesome6.FontAwesomeSolid;

import javax.swing.JLabel;
import javax.swing.JPanel;
import javax.swing.JTree;
import javax.swing.UIManager;
import java.awt.Color;
import java.awt.Component;
import java.awt.Container;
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

    /**
     * A transparent label on {@code surface}, as a tree row sits on its tree. Its own
     * background is the opposite of the surface's, so an icon that read it would paint the
     * wrong grey.
     */
    private static JLabel labelOn(Container surface) {
        JLabel label = new JLabel();
        label.setOpaque(false);
        label.setBackground(surface.getBackground().equals(DARK) ? LIGHT : DARK);
        surface.add(label);
        return label;
    }

    @AfterEach
    void restoreTheSelectionColours() {
        // Null takes the test's value away, leaving the look and feel's own.
        UIManager.put("Tree.selectionForeground", null);
        UIManager.put("Tree.selectionInactiveForeground", null);
        UIManager.put("Tree.selectionBackground", null);
    }

    private static JPanel panel(Color background) {
        JPanel panel = new JPanel();
        panel.setOpaque(true);
        panel.setBackground(background);
        return panel;
    }

    /** The colour at the middle of a solid square glyph painted by {@code c}. */
    private static Color paintedBy(ThemedIcon icon, Component c) {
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

    /** An opaque component is its own surface: "at or above", not only above. */
    @Test
    void anOpaqueComponentIsItsOwnSurface() {
        ThemedIcon icon = ThemedIcon.of(FontAwesomeSolid.SQUARE, SIZE);
        JPanel dark = panel(DARK);
        panel(LIGHT).add(dark);
        assertEquals(Color.LIGHT_GRAY, paintedBy(icon, dark));
    }

    /** A tree row's label sits several transparent components below its tree. */
    @Test
    void theSurfaceIsFoundThroughSeveralTransparentComponents() {
        ThemedIcon icon = ThemedIcon.of(FontAwesomeSolid.SQUARE, SIZE);
        JPanel surface = panel(DARK);
        JPanel outer = new JPanel();
        outer.setOpaque(false);
        outer.setBackground(LIGHT);
        JPanel inner = new JPanel();
        inner.setOpaque(false);
        inner.setBackground(LIGHT);
        surface.add(outer);
        outer.add(inner);
        assertEquals(Color.LIGHT_GRAY, paintedBy(icon, labelOn(inner)));
    }

    /** With no opaque component to ask, and with none at all, it is the panel colour's grey. */
    @Test
    void aComponentWithNoSurfaceTakesThePanelColour() {
        ThemedIcon icon = ThemedIcon.of(FontAwesomeSolid.SQUARE, SIZE);
        Color panelGrey = ThemeUtils.iconColor(UIManager.getColor("Panel.background"));
        JLabel alone = new JLabel();
        alone.setOpaque(false);
        assertEquals(panelGrey, paintedBy(icon, alone));
        assertEquals(panelGrey, paintedBy(icon, null));
    }

    private static final Color SELECTED_TEXT = new Color(0xfa, 0xfb, 0xfc);
    private static final Color UNFOCUSED_TEXT = new Color(0x11, 0x12, 0x13);

    /** A tree that has the focus, which no component has in a headless test. */
    private static JTree focusedTree() {
        return new JTree() {
            @Override
            public boolean hasFocus() {
                return true;
            }
        };
    }

    /**
     * A tree paints the selection behind a row itself, so the tree's own background says
     * nothing of it. The glyph for a selected row is drawn in the selection's text colour.
     */
    @Test
    void aSelectedRowsGlyphIsInTheSelectionsTextColour() {
        UIManager.put("Tree.selectionForeground", SELECTED_TEXT);
        UIManager.put("Tree.selectionInactiveForeground", UNFOCUSED_TEXT);
        JTree tree = focusedTree();
        tree.setOpaque(true);
        tree.setBackground(LIGHT);
        ThemedIcon icon = ThemedIcon.of(FontAwesomeSolid.SQUARE, SIZE);
        JLabel row = labelOn(tree);

        assertEquals(Color.DARK_GRAY, paintedBy(icon, row));
        assertEquals(SELECTED_TEXT, paintedBy(icon.onTreeSelection(), row));
        assertEquals(SELECTED_TEXT, paintedBy(ThemedIcon.forTreeRow(icon, true), row));
        assertEquals(Color.DARK_GRAY, paintedBy(ThemedIcon.forTreeRow(icon, false), row));
    }

    /** A tree without the focus paints its selection in other colours, and the glyph follows. */
    @Test
    void aTreeWithoutTheFocusGivesItsUnfocusedTextColour() {
        UIManager.put("Tree.selectionForeground", SELECTED_TEXT);
        UIManager.put("Tree.selectionInactiveForeground", UNFOCUSED_TEXT);
        ThemedIcon icon = ThemedIcon.of(FontAwesomeSolid.SQUARE, SIZE).onTreeSelection();

        assertEquals(UNFOCUSED_TEXT, paintedBy(icon, labelOn(new JTree())));
        assertEquals(SELECTED_TEXT, paintedBy(icon, labelOn(focusedTree())));
    }

    /** A look and feel with one selection text colour uses it whether or not the tree has the focus. */
    @Test
    void aLookAndFeelWithOneSelectionTextColourUsesItForBoth() {
        UIManager.put("Tree.selectionForeground", SELECTED_TEXT);
        UIManager.put("Tree.selectionInactiveForeground", null);

        assertEquals(SELECTED_TEXT, ThemedIcon.treeSelectionText(false));
        assertEquals(SELECTED_TEXT, ThemedIcon.treeSelectionText(true));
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
