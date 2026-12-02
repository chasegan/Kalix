package com.kalix.ide.managers;

import com.kalix.ide.cli.SessionManager;
import org.junit.jupiter.api.Test;

import javax.swing.JMenuItem;
import javax.swing.JPopupMenu;
import javax.swing.JTree;
import javax.swing.tree.DefaultMutableTreeNode;
import javax.swing.tree.DefaultTreeModel;
import javax.swing.tree.TreePath;
import java.awt.Rectangle;
import java.awt.event.MouseEvent;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotSame;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * Tests the run tree's right-click selection and the menu built for a node. A plain category
 * row shows no menu, so only the selection changes and no popup needs a display. The menu
 * actions are not reached, so their collaborators are left null.
 */
class RunContextMenuManagerTest {

    @Test
    void rightClickBesideACategoryLabelSelectsOnlyIt() {
        DefaultMutableTreeNode root = new DefaultMutableTreeNode("Runs");
        root.add(new DefaultMutableTreeNode("Current runs"));
        root.add(new DefaultMutableTreeNode("Run library"));
        DefaultTreeModel model = new DefaultTreeModel(root);
        JTree tree = new JTree(model);
        tree.setRootVisible(false);
        tree.setSize(400, 200);
        new RunContextMenuManager(null, tree, null, model, null, null, null, null, null, null,
            null, null).setupRunTreeContextMenu();
        // Both rows selected: the menu's actions read one selection path, so a right-click
        // inside a multi-selection must still reduce it to the clicked row.
        tree.setSelectionRows(new int[] {0, 1});

        TreePath category = tree.getPathForRow(0);
        Rectangle bounds = tree.getPathBounds(category);
        int x = tree.getWidth() - 5;
        int y = bounds.y + bounds.height / 2;
        // The stock hit test misses here.
        assertNull(tree.getPathForLocation(x, y));

        tree.dispatchEvent(new MouseEvent(
            tree, MouseEvent.MOUSE_RELEASED, 0L, 0, x, y, 1, true, MouseEvent.BUTTON3));

        assertEquals(category, tree.getSelectionPath());
        assertEquals(1, tree.getSelectionCount());
    }

    private static RunContextMenuManager managerFor(JTree tree, DefaultTreeModel model) {
        return new RunContextMenuManager(null, tree, null, model, null, null, null, null, null, null,
            null, null);
    }

    @Test
    void categoryMenuIsBuiltForEachClickAndGreysRemoveAllWhileEmpty() {
        DefaultMutableTreeNode root = new DefaultMutableTreeNode("Runs");
        DefaultMutableTreeNode category = new DefaultMutableTreeNode("Current runs");
        root.add(category);
        DefaultTreeModel model = new DefaultTreeModel(root);
        RunContextMenuManager manager = managerFor(new JTree(model), model);
        manager.setRemovableCategories(category);

        JPopupMenu empty = manager.runTreeMenuFor(category);
        JMenuItem removeAll = (JMenuItem) empty.getComponent(0);
        assertEquals("Remove all", removeAll.getText());
        assertFalse(removeAll.isEnabled());

        category.add(new DefaultMutableTreeNode(new RunContextMenuManager.RunInfo() {
            @Override
            public String getRunName() {
                return "run";
            }

            @Override
            public SessionManager.KalixSession getSession() {
                return null;
            }

            @Override
            public RunContextMenuManager.RunStatus getRunStatus() {
                return RunContextMenuManager.RunStatus.DONE;
            }
        }));
        JPopupMenu withARun = manager.runTreeMenuFor(category);
        assertNotSame(empty, withARun, "a new menu each time, so it is in the current theme");
        assertTrue(((JMenuItem) withARun.getComponent(0)).isEnabled());
    }

    @Test
    void nodeOfNoKnownKindHasNoMenu() {
        DefaultMutableTreeNode root = new DefaultMutableTreeNode("Runs");
        DefaultMutableTreeNode plain = new DefaultMutableTreeNode("Not a removable category");
        root.add(plain);
        DefaultTreeModel model = new DefaultTreeModel(root);

        assertNull(managerFor(new JTree(model), model).runTreeMenuFor(plain));
    }
}
