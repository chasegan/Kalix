package com.kalix.ide.icons;

import com.kalix.ide.utils.ThemeUtils;
import org.kordamp.ikonli.Ikon;
import org.kordamp.ikonli.swing.FontIcon;

import javax.swing.Icon;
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
 */
public final class ThemedIcon implements Icon {

    private final FontIcon glyph;

    private ThemedIcon(Ikon ikon, int size) {
        this.glyph = FontIcon.of(ikon, size);
    }

    /** {@code ikon} at {@code size} points, in the icon grey of whatever it is painted on. */
    public static ThemedIcon of(Ikon ikon, int size) {
        return new ThemedIcon(ikon, size);
    }

    @Override
    public void paintIcon(Component c, Graphics g, int x, int y) {
        glyph.setIconColor(colorOn(c));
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

    /** The icon grey for the surface under {@code c}. */
    static Color colorOn(Component c) {
        return ThemeUtils.iconColor(surfaceUnder(c));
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
}
