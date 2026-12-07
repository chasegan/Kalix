package com.kalix.ide.renderers;

import com.kalix.ide.cli.SessionManager;
import com.kalix.ide.icons.ThemedIcon;
import com.kalix.ide.managers.RunContextMenuManager;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

import javax.swing.Icon;
import javax.swing.JLabel;
import javax.swing.JTree;
import javax.swing.UIManager;
import javax.swing.tree.DefaultMutableTreeNode;
import javax.swing.tree.DefaultTreeCellRenderer;
import java.awt.Color;
import java.awt.Component;
import java.awt.Container;
import java.awt.Graphics2D;
import java.awt.image.BufferedImage;
import java.util.HashSet;
import java.util.Set;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertInstanceOf;
import static org.junit.jupiter.api.Assertions.assertNotNull;

/**
 * The run and outputs trees draw their row icons in the icon grey of what is behind the
 * row: the tree, or the selection. An icon built with no colour draws black on every theme,
 * which is the fault these trees had on a dark one.
 */
class TreeRowIconTest {

    private static final Color DARK = new Color(0x1e, 0x1e, 0x2e);
    private static final Color LIGHT = Color.WHITE;

    private Color selection;
    private Color inactiveSelection;

    @BeforeEach
    void keepTheSelectionColours() {
        selection = UIManager.getColor("Tree.selectionBackground");
        inactiveSelection = UIManager.getColor("Tree.selectionInactiveBackground");
    }

    @AfterEach
    void restoreTheSelectionColours() {
        UIManager.put("Tree.selectionBackground", selection);
        UIManager.put("Tree.selectionInactiveBackground", inactiveSelection);
    }

    private static JTree tree(Color background) {
        JTree tree = new JTree();
        tree.setOpaque(true);
        tree.setBackground(background);
        return tree;
    }

    private static void selectionIs(Color color) {
        UIManager.put("Tree.selectionBackground", color);
        UIManager.put("Tree.selectionInactiveBackground", color);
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
    private static JLabel row(JTree tree, CheckboxTreeCellRenderer renderer, Object node, boolean selected) {
        Component component = renderer.getTreeCellRendererComponent(tree, node, selected, false, true, 0, false);
        tree.add(component);
        for (Component child : ((Container) component).getComponents()) {
            if (child instanceof DefaultTreeCellRenderer label) {
                return label;
            }
        }
        throw new AssertionError("the row has no label");
    }

    /** The one colour of the glyph's solid pixels, as {@code label} paints its icon. */
    private static Color glyphColour(JLabel label) {
        Icon icon = label.getIcon();
        assertNotNull(icon);
        BufferedImage image = new BufferedImage(icon.getIconWidth(), icon.getIconHeight(),
                BufferedImage.TYPE_INT_ARGB);
        Graphics2D g = image.createGraphics();
        icon.paintIcon(label, g, 0, 0);
        g.dispose();
        Set<Color> solid = new HashSet<>();
        for (int y = 0; y < image.getHeight(); y++) {
            for (int x = 0; x < image.getWidth(); x++) {
                int argb = image.getRGB(x, y);
                if ((argb >>> 24) == 0xFF) {
                    solid.add(new Color(argb));
                }
            }
        }
        assertEquals(1, solid.size(), "solid colours in the glyph: " + solid);
        return solid.iterator().next();
    }

    @Test
    void aRunsIconIsLightOnADarkTreeAndDarkOnALightOne() {
        RunTreeCellRenderer renderer = new RunTreeCellRenderer();
        for (RunContextMenuManager.RunStatus status : RunContextMenuManager.RunStatus.values()) {
            JLabel onDark = row(tree(DARK), renderer, run(status), false);
            assertInstanceOf(ThemedIcon.class, onDark.getIcon(), status.name());
            assertEquals(Color.LIGHT_GRAY, glyphColour(onDark), status.name());

            assertEquals(Color.DARK_GRAY, glyphColour(row(tree(LIGHT), renderer, run(status), false)), status.name());
        }
    }

    /** The Light theme's case: a white tree with a dark blue selection. */
    @Test
    void aSelectedRunsIconFollowsTheSelectionNotTheTree() {
        selectionIs(new Color(0x26, 0x75, 0xbf));
        RunTreeCellRenderer renderer = new RunTreeCellRenderer();

        JLabel selected = row(tree(LIGHT), renderer, run(RunContextMenuManager.RunStatus.DONE), true);

        assertEquals(Color.LIGHT_GRAY, glyphColour(selected));
    }

    @Test
    void anOutputsIconIsLightOnADarkTreeAndFollowsTheSelection() {
        OutputsTreeCellRenderer renderer = new OutputsTreeCellRenderer();
        for (String variable : new String[]{"dsflow", "storage", "runoff_depth", "demand", "diversion", "inflow", "x"}) {
            DefaultMutableTreeNode node = new DefaultMutableTreeNode(variable);
            assertEquals(Color.LIGHT_GRAY, glyphColour(row(tree(DARK), renderer, node, false)), variable);
        }

        selectionIs(new Color(0xdb, 0xea, 0xfe));
        DefaultMutableTreeNode node = new DefaultMutableTreeNode("dsflow");
        assertEquals(Color.DARK_GRAY, glyphColour(row(tree(DARK), renderer, node, true)));
    }
}
