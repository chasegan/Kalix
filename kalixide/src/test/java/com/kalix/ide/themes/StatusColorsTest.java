package com.kalix.ide.themes;

import com.kalix.ide.managers.optimisation.OptimisationStatus;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

import javax.swing.UIManager;
import java.awt.Color;

import static org.junit.jupiter.api.Assertions.assertEquals;

/**
 * The status colours are a light-theme shade and a brighter dark-theme one, chosen by the
 * tree's background when they are read.
 */
class StatusColorsTest {

    private static final Color LIGHT_TREE = Color.WHITE;
    private static final Color DARK_TREE = new Color(0x1e, 0x1e, 0x2e);

    private Color treeBackground;
    private Color treeForeground;
    private Color disabledForeground;

    @BeforeEach
    void keepTheTheme() {
        treeBackground = UIManager.getColor("Tree.background");
        treeForeground = UIManager.getColor("Tree.foreground");
        disabledForeground = UIManager.getColor("Label.disabledForeground");
    }

    @AfterEach
    void restoreTheTheme() {
        UIManager.put("Tree.background", treeBackground);
        UIManager.put("Tree.foreground", treeForeground);
        UIManager.put("Label.disabledForeground", disabledForeground);
    }

    /** The light shades are the ones the run tree always had; a light theme must not change. */
    @Test
    void aLightTreeKeepsTheOriginalShades() {
        UIManager.put("Tree.background", LIGHT_TREE);

        assertEquals(new Color(0, 120, 0), StatusColors.green());
        assertEquals(new Color(0, 0, 200), StatusColors.blue());
        assertEquals(new Color(200, 0, 0), StatusColors.red());
        assertEquals(new Color(150, 150, 0), StatusColors.yellow());
        assertEquals(new Color(200, 150, 0), StatusColors.amber());
    }

    @Test
    void aDarkTreeTakesTheBrighterShades() {
        UIManager.put("Tree.background", DARK_TREE);

        assertEquals(new Color(96, 198, 118), StatusColors.green());
        assertEquals(new Color(115, 160, 255), StatusColors.blue());
        assertEquals(new Color(240, 115, 105), StatusColors.red());
        assertEquals(new Color(206, 192, 94), StatusColors.yellow());
        assertEquals(new Color(222, 179, 90), StatusColors.amber());
    }

    /** Nothing is kept from one read to the next, so a theme switch needs no listener. */
    @Test
    void theShadeFollowsTheThemeFromOneReadToTheNext() {
        UIManager.put("Tree.background", LIGHT_TREE);
        Color onLight = StatusColors.green();
        UIManager.put("Tree.background", DARK_TREE);

        assertEquals(new Color(0, 120, 0), onLight);
        assertEquals(new Color(96, 198, 118), StatusColors.green());
    }

    @Test
    void mutedAndPlainAreTheThemesOwnTextColours() {
        UIManager.put("Label.disabledForeground", new Color(1, 2, 3));
        UIManager.put("Tree.foreground", new Color(4, 5, 6));

        assertEquals(new Color(1, 2, 3), StatusColors.muted());
        assertEquals(new Color(4, 5, 6), StatusColors.plain());
    }

    /** The Optimiser's statuses use the shared colours, so they brighten on a dark tree too. */
    @Test
    void anOptimisationStatusTakesTheSharedColours() {
        UIManager.put("Tree.background", DARK_TREE);

        assertEquals(StatusColors.green(), OptimisationStatus.DONE.getStatusColor());
        assertEquals(StatusColors.blue(), OptimisationStatus.RUNNING.getStatusColor());
        assertEquals(StatusColors.blue(), OptimisationStatus.LOADING.getStatusColor());
        assertEquals(StatusColors.red(), OptimisationStatus.ERROR.getStatusColor());
        assertEquals(StatusColors.yellow(), OptimisationStatus.STARTING.getStatusColor());
        assertEquals(StatusColors.yellow(), OptimisationStatus.CONFIGURING.getStatusColor());
        assertEquals(StatusColors.muted(), OptimisationStatus.STOPPED.getStatusColor());
    }
}
