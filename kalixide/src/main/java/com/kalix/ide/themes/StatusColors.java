package com.kalix.ide.themes;

import com.kalix.ide.runs.RunState;
import com.kalix.ide.utils.ThemeUtils;

import javax.swing.UIManager;
import java.awt.Color;

/**
 * Status colours for the session, run and optimisation trees, read from the current theme
 * on each call: for a row's text, and for an icon that carries its status in its colour.
 * An accent keeps its light-theme value on a light tree and brightens on a dark one, so it
 * stays legible.
 */
public final class StatusColors {

    private StatusColors() {
    }

    /** Ready or done. */
    public static Color green() {
        return accent(new Color(0, 120, 0), new Color(96, 198, 118));
    }

    /** Running, and loaded datasets. */
    public static Color blue() {
        return accent(new Color(0, 0, 200), new Color(115, 160, 255));
    }

    /** Error. */
    public static Color red() {
        return accent(new Color(200, 0, 0), new Color(240, 115, 105));
    }

    /** Starting. */
    public static Color yellow() {
        return accent(new Color(150, 150, 0), new Color(206, 192, 94));
    }

    /** Warning. */
    public static Color amber() {
        return accent(new Color(200, 150, 0), new Color(222, 179, 90));
    }

    /** Stopped: the theme's disabled text colour. */
    public static Color muted() {
        Color c = UIManager.getColor("Label.disabledForeground");
        return c != null ? c : new Color(128, 128, 128);
    }

    /** No status: the theme's tree text colour. */
    public static Color plain() {
        Color c = UIManager.getColor("Tree.foreground");
        return c != null ? c : Color.BLACK;
    }

    /**
     * The colour of a run in {@code state}, for every view of a run: the Run Manager's
     * tree and the status bar's rings.
     */
    public static Color forRun(RunState state) {
        return switch (state) {
            case LAUNCHING, LOADING -> yellow();
            case RUNNING -> blue();
            case DONE -> green();
            case FAILED -> red();
            case STOPPED -> muted();
        };
    }

    /** {@code light} on light trees, {@code dark} on dark ones. */
    private static Color accent(Color light, Color dark) {
        return ThemeUtils.isDark(UIManager.getColor("Tree.background")) ? dark : light;
    }
}
