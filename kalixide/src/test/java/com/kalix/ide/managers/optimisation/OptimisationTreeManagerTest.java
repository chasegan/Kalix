package com.kalix.ide.managers.optimisation;

import com.kalix.ide.managers.SessionTreeBookkeeping;
import org.junit.jupiter.api.Test;

import javax.swing.JMenuItem;
import javax.swing.JPopupMenu;
import javax.swing.JTree;
import javax.swing.tree.TreePath;
import java.awt.Component;
import java.awt.Rectangle;
import java.awt.event.MouseEvent;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotSame;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * Tests the optimisation tree's right-click selection and the menu built for an optimisation.
 * The selection test uses the folder row because that row shows no menu, so only the
 * selection changes and no popup needs a display.
 */
class OptimisationTreeManagerTest {

    @Test
    void rightClickBesideAFolderLabelSelectsIt() {
        JTree tree = new OptimisationTreeManager(new SessionTreeBookkeeping<>()).getTree();
        tree.setSize(400, 200);
        TreePath folder = tree.getPathForRow(0);
        Rectangle bounds = tree.getPathBounds(folder);
        int x = tree.getWidth() - 5;
        int y = bounds.y + bounds.height / 2;
        // The stock hit test misses here.
        assertNull(tree.getPathForLocation(x, y));

        tree.dispatchEvent(new MouseEvent(
            tree, MouseEvent.MOUSE_RELEASED, 0L, 0, x, y, 1, true, MouseEvent.BUTTON3));

        assertEquals(folder, tree.getSelectionPath());
    }

    private static Map<String, JMenuItem> itemsByLabel(JPopupMenu menu) {
        Map<String, JMenuItem> items = new HashMap<>();
        for (Component component : menu.getComponents()) {
            if (component instanceof JMenuItem item) {
                items.put(item.getText(), item);
            }
        }
        return items;
    }

    @Test
    void menuForAnOptimisationNotYetRunGreysWhatNeedsARunOrAResult() {
        OptimisationTreeManager manager = new OptimisationTreeManager(new SessionTreeBookkeeping<>());
        OptimisationInfo info = new OptimisationInfo("opt", null); // not started: needs no session

        Map<String, JMenuItem> items = itemsByLabel(manager.menuFor(info));

        assertTrue(items.get("Show model").isEnabled());
        assertTrue(items.get("Rename").isEnabled());
        assertTrue(items.get("Remove").isEnabled());
        assertFalse(items.get("Show optimised model").isEnabled());
        assertFalse(items.get("Compare models").isEnabled());
        assertFalse(items.get("Save results").isEnabled());
        assertFalse(items.get("Stop optimisation").isEnabled());
    }

    @Test
    void menuIsBuiltForEachClickAndItsItemsActOnThatOptimisation() {
        OptimisationTreeManager manager = new OptimisationTreeManager(new SessionTreeBookkeeping<>());
        List<OptimisationInfo> shown = new ArrayList<>();
        manager.setShowModelAction(shown::add);
        OptimisationInfo info = new OptimisationInfo("opt", null);

        JPopupMenu first = manager.menuFor(info);
        itemsByLabel(first).get("Show model").doClick();

        assertEquals(List.of(info), shown);
        assertNotSame(first, manager.menuFor(info), "a new menu each time, so it is in the current theme");
    }
}
