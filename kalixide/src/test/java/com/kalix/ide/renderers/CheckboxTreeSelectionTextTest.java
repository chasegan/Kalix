package com.kalix.ide.renderers;

import com.kalix.ide.themes.KalixTheme;
import com.kalix.ide.themes.ThemeRegistry;
import com.kalix.ide.themes.unified.ThemeCompatibilityAdapter;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

import javax.swing.JTree;
import javax.swing.LookAndFeel;
import javax.swing.UIManager;
import javax.swing.tree.DefaultMutableTreeNode;
import javax.swing.tree.TreeCellRenderer;
import java.awt.Color;
import java.awt.Graphics2D;
import java.awt.image.BufferedImage;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotEquals;
import static org.junit.jupiter.api.Assertions.assertNull;

/**
 * A selected row in a tree that does not have the focus is drawn on the inactive selection
 * background, and its text must take the inactive selection's text colour. The checkbox
 * trees kept the focused selection's white text there, which on the Light theme is white
 * on light grey.
 */
class CheckboxTreeSelectionTextTest {

    private LookAndFeel before;

    @BeforeEach
    void rememberTheLookAndFeel() {
        before = UIManager.getLookAndFeel();
    }

    @AfterEach
    void restoreTheLookAndFeel() throws Exception {
        UIManager.setLookAndFeel(before);
    }

    /** The text colour of a selected row after an unfocused tree has painted it. */
    private static Color unfocusedSelectionText(TreeCellRenderer renderer) {
        DefaultMutableTreeNode root = new DefaultMutableTreeNode("root");
        root.add(new DefaultMutableTreeNode("row"));
        JTree tree = new JTree(root);
        tree.setCellRenderer(renderer);
        tree.setSize(200, 100);
        tree.setSelectionRow(1);

        // Never shown, so the tree never has the focus.
        BufferedImage image = new BufferedImage(200, 100, BufferedImage.TYPE_INT_ARGB);
        Graphics2D g = image.createGraphics();
        try {
            tree.paint(g);
        } finally {
            g.dispose();
        }
        return ((CheckboxTreeCellRenderer) renderer).getForeground();
    }

    @Test
    void aRendererWithNoTextColourStillAnswers() {
        CheckboxTreeCellRenderer renderer = new CheckboxTreeCellRenderer();
        renderer.setForeground(null);

        // The label would ask its parent, which is the renderer: this must not go round forever.
        assertNull(renderer.getForeground());
    }

    @Test
    void everyThemeDrawsTheInactiveSelectionsText() throws Exception {
        for (KalixTheme theme : ThemeRegistry.all()) {
            UIManager.setLookAndFeel(ThemeCompatibilityAdapter.createApplicationTheme(theme.definition()));
            Color inactive = UIManager.getColor("Tree.selectionInactiveForeground");
            assertNotEquals(UIManager.getColor("Tree.selectionForeground"), inactive,
                    theme.id() + " must tell the two apart for this to test anything");

            assertEquals(inactive, unfocusedSelectionText(new CheckboxTreeCellRenderer()), theme.id());
            assertEquals(inactive, unfocusedSelectionText(new RunTreeCellRenderer()), theme.id());
            assertEquals(inactive, unfocusedSelectionText(new OutputsTreeCellRenderer()), theme.id());
        }
    }
}
