package com.kalix.ide.icons;

import com.kalix.ide.utils.ThemeUtils;
import org.kordamp.ikonli.Ikon;
import org.kordamp.ikonli.swing.FontIcon;

import javax.swing.Icon;
import javax.swing.JTree;
import javax.swing.SwingUtilities;
import javax.swing.UIManager;
import java.awt.Color;
import java.awt.Component;
import java.awt.Graphics;

/**
 * An icon font glyph in the theme's icon grey ({@link ThemeUtils#iconColor}), chosen each
 * time it paints from the surface it sits on: the background of the nearest opaque
 * component at or above the one painting it. A {@code FontIcon} given no colour paints
 * black whatever the theme, and one given a colour keeps it after a theme switch; this one
 * does neither, so it can be built once and shared.
 *
 * <p>The surface is only what a component fills. A tree paints the selection behind a row
 * itself, where no component's background shows it, so a renderer asks for
 * {@link #onTreeSelection()} on a selected row.
 */
public final class ThemedIcon implements Icon {

    private final FontIcon glyph;
    private final boolean onTreeSelection;

    private ThemedIcon(FontIcon glyph, boolean onTreeSelection) {
        this.glyph = glyph;
        this.onTreeSelection = onTreeSelection;
    }

    /** {@code ikon} at {@code size} points, in the icon grey of whatever it is painted on. */
    public static ThemedIcon of(Ikon ikon, int size) {
        return new ThemedIcon(FontIcon.of(ikon, size), false);
    }

    /**
     * This glyph for a selected tree row: in the icon grey of the tree's selection colour,
     * the focused one or the unfocused one as the tree is when the row paints.
     */
    public ThemedIcon onTreeSelection() {
        return new ThemedIcon(glyph, true);
    }

    /** {@code icon} for a tree row: as it is, or {@link #onTreeSelection()} when the row is selected. */
    public static ThemedIcon forTreeRow(ThemedIcon icon, boolean selected) {
        return selected ? icon.onTreeSelection() : icon;
    }

    @Override
    public void paintIcon(Component c, Graphics g, int x, int y) {
        Color surface = onTreeSelection ? treeSelectionUnder(c) : surfaceUnder(c);
        glyph.setIconColor(ThemeUtils.iconColor(surface));
        glyph.paintIcon(c, g, x, y);
    }

    @Override
    public int getIconWidth() {
        return glyph.getIconWidth();
    }

    @Override
    public int getIconHeight() {
        return glyph.getIconHeight();
    }

    /** The background of the nearest opaque component at or above {@code c}. */
    private static Color surfaceUnder(Component c) {
        for (Component x = c; x != null; x = x.getParent()) {
            if (x.isOpaque() && x.getBackground() != null) {
                return x.getBackground();
            }
        }
        return UIManager.getColor("Panel.background");
    }

    /** The selection colour of the tree {@code c} is a row of, as that tree paints it now. */
    private static Color treeSelectionUnder(Component c) {
        JTree tree = (JTree) SwingUtilities.getAncestorOfClass(JTree.class, c);
        return treeSelection(tree == null || tree.isFocusOwner());
    }

    /**
     * The look and feel's selection colour for a tree that has the focus, or for one that
     * does not. A look and feel with no colour of its own for the second uses the first.
     */
    static Color treeSelection(boolean focused) {
        Color unfocused = focused ? null : UIManager.getColor("Tree.selectionInactiveBackground");
        return unfocused != null ? unfocused : UIManager.getColor("Tree.selectionBackground");
    }
}
