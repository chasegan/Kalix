package com.kalix.ide.renderers;

import com.kalix.ide.cli.SessionManager;
import com.kalix.ide.icons.ThemedIcon;
import com.kalix.ide.managers.DatasetLoaderManager;
import com.kalix.ide.managers.RunContextMenuManager;
import com.kalix.ide.managers.optimisation.OptimisationInfo;
import com.kalix.ide.managers.optimisation.OptimisationStatus;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

import javax.swing.Icon;
import javax.swing.JLabel;
import javax.swing.JTree;
import javax.swing.UIManager;
import javax.swing.tree.DefaultMutableTreeNode;
import javax.swing.tree.DefaultTreeCellRenderer;
import javax.swing.tree.TreeCellRenderer;
import java.awt.Color;
import java.awt.Component;
import java.awt.Container;
import java.awt.Graphics2D;
import java.awt.image.BufferedImage;
import java.io.File;

import static org.junit.jupiter.api.Assertions.assertInstanceOf;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * The run and outputs trees draw their row icons in the icon grey of what is behind the
 * row: the tree, or the selection. An icon built with no colour draws black on every theme,
 * which is the fault these trees had on a dark one.
 */
class TreeRowIconTest {

    private static final Color DARK = new Color(0x1e, 0x1e, 0x2e);
    private static final Color LIGHT = Color.WHITE;

    private static final Color SELECTED_TEXT = new Color(0xfa, 0xfb, 0xfc);

    @BeforeEach
    void setTheSelectionsTextColour() {
        UIManager.put("Tree.selectionForeground", SELECTED_TEXT);
        UIManager.put("Tree.selectionInactiveForeground", SELECTED_TEXT);
    }

    @AfterEach
    void restoreTheTheme() {
        // Null takes the test's value away, leaving the look and feel's own.
        UIManager.put("Tree.selectionForeground", null);
        UIManager.put("Tree.selectionInactiveForeground", null);
        UIManager.put("Tree.background", null);
    }

    private static JTree tree(Color background) {
        JTree tree = new JTree();
        tree.setOpaque(true);
        tree.setBackground(background);
        return tree;
    }

    private static DefaultMutableTreeNode run(RunContextMenuManager.RunStatus status) {
        return new DefaultMutableTreeNode(new RunContextMenuManager.RunInfo() {
            @Override
            public String getRunName() {
                return "Run";
            }

            @Override
            public SessionManager.KalixSession getSession() {
                return null;
            }

            @Override
            public RunContextMenuManager.RunStatus getRunStatus() {
                return status;
            }
        });
    }

    /** The row as the tree would paint it: the renderer's component, placed in the tree. */
    private static JLabel row(JTree tree, TreeCellRenderer renderer, Object node, boolean selected) {
        Component component = renderer.getTreeCellRendererComponent(tree, node, selected, false, true, 0, false);
        tree.add(component);
        if (component instanceof DefaultTreeCellRenderer label) {
            return label;
        }
        for (Component child : ((Container) component).getComponents()) {
            if (child instanceof DefaultTreeCellRenderer label) {
                return label;
            }
        }
        throw new AssertionError("the row has no label");
    }

    /**
     * Checks the colour {@code label} paints its icon's glyph in. The glyph's edge pixels
     * are part clear, which rounds their colour by a step or two, so each channel is
     * allowed that much.
     */
    private static void assertGlyph(Color expected, JLabel label, String what) {
        Icon icon = label.getIcon();
        assertNotNull(icon, what);
        BufferedImage image = new BufferedImage(icon.getIconWidth(), icon.getIconHeight(),
                BufferedImage.TYPE_INT_ARGB);
        Graphics2D g = image.createGraphics();
        icon.paintIcon(label, g, 0, 0);
        g.dispose();
        int painted = 0;
        for (int y = 0; y < image.getHeight(); y++) {
            for (int x = 0; x < image.getWidth(); x++) {
                Color pixel = new Color(image.getRGB(x, y), true);
                if (pixel.getAlpha() < 0x80) {
                    continue;
                }
                painted++;
                boolean close = Math.abs(pixel.getRed() - expected.getRed()) <= 2
                        && Math.abs(pixel.getGreen() - expected.getGreen()) <= 2
                        && Math.abs(pixel.getBlue() - expected.getBlue()) <= 2;
                assertTrue(close, what + ": expected " + expected + " but a glyph pixel is " + pixel);
            }
        }
        assertTrue(painted > 0, what + ": the glyph painted nothing");
    }

    private static void assertGlyph(Color expected, JLabel label) {
        assertGlyph(expected, label, "glyph");
    }

    /** An optimisation with a given status, which a real one works out from its session. */
    private static DefaultMutableTreeNode optimisation(OptimisationStatus status) {
        return new DefaultMutableTreeNode(new OptimisationInfo("Calibration", null) {
            @Override
            public OptimisationStatus getStatus() {
                return status;
            }

            @Override
            public String toString() {
                return getName();
            }
        });
    }

    @Test
    void aRunsIconIsLightOnADarkTreeAndDarkOnALightOne() {
        RunTreeCellRenderer renderer = new RunTreeCellRenderer();
        for (RunContextMenuManager.RunStatus status : RunContextMenuManager.RunStatus.values()) {
            JLabel onDark = row(tree(DARK), renderer, run(status), false);
            assertInstanceOf(ThemedIcon.class, onDark.getIcon(), status.name());
            assertGlyph(Color.LIGHT_GRAY, onDark, status.name());

            assertGlyph(Color.DARK_GRAY, row(tree(LIGHT), renderer, run(status), false), status.name());
        }
    }

    @Test
    void aSelectedRunsIconIsInTheSelectionsTextColour() {
        RunTreeCellRenderer renderer = new RunTreeCellRenderer();

        for (RunContextMenuManager.RunStatus status : RunContextMenuManager.RunStatus.values()) {
            assertGlyph(SELECTED_TEXT, row(tree(LIGHT), renderer, run(status), true), status.name());
        }
    }

    @Test
    void aLoadedDatasetsIconFollowsTheTreeAndTheSelection() {
        RunTreeCellRenderer renderer = new RunTreeCellRenderer();
        DefaultMutableTreeNode dataset = new DefaultMutableTreeNode(
                new DatasetLoaderManager.LoadedDatasetInfo("flows.csv", new File("flows.csv")));

        assertGlyph(Color.LIGHT_GRAY, row(tree(DARK), renderer, dataset, false));
        assertGlyph(SELECTED_TEXT, row(tree(DARK), renderer, dataset, true));
    }

    @Test
    void anOutputsIconIsLightOnADarkTreeAndFollowsTheSelection() {
        OutputsTreeCellRenderer renderer = new OutputsTreeCellRenderer();
        for (String variable : new String[]{"dsflow", "storage", "runoff_depth", "demand", "diversion", "inflow", "x"}) {
            DefaultMutableTreeNode node = new DefaultMutableTreeNode(variable);
            assertGlyph(Color.LIGHT_GRAY, row(tree(DARK), renderer, node, false), variable);
            assertGlyph(SELECTED_TEXT, row(tree(DARK), renderer, node, true), variable);
        }
    }

    /**
     * The Optimiser's icons carry the status colour, in the shade for the tree they are on,
     * and give it up on a selected row as the row's text does.
     */
    @Test
    void anOptimisationsIconHasItsStatusColourUntilTheRowIsSelected() {
        OptimisationTreeCellRenderer renderer = new OptimisationTreeCellRenderer();
        DefaultMutableTreeNode node = optimisation(OptimisationStatus.DONE);

        UIManager.put("Tree.background", DARK);
        assertGlyph(new Color(96, 198, 118), row(tree(DARK), renderer, node, false));
        UIManager.put("Tree.background", LIGHT);
        assertGlyph(new Color(0, 120, 0), row(tree(LIGHT), renderer, node, false));
        assertGlyph(SELECTED_TEXT, row(tree(LIGHT), renderer, node, true));
    }

    /** An optimisation being configured has no status colour: the icon grey, as a run's icon has. */
    @Test
    void anOptimisationBeingConfiguredHasTheIconGrey() {
        OptimisationTreeCellRenderer renderer = new OptimisationTreeCellRenderer();
        DefaultMutableTreeNode node = optimisation(OptimisationStatus.CONFIGURING);

        assertGlyph(Color.LIGHT_GRAY, row(tree(DARK), renderer, node, false));
        assertGlyph(SELECTED_TEXT, row(tree(DARK), renderer, node, true));
    }
}
