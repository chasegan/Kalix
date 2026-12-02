package com.kalix.ide.components;

import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

import javax.swing.Action;
import javax.swing.JComponent;
import javax.swing.JPopupMenu;
import javax.swing.JTable;
import javax.swing.KeyStroke;
import java.awt.Component;
import java.awt.Point;
import java.awt.event.ActionEvent;
import java.awt.event.InputEvent;
import java.awt.event.KeyEvent;
import java.awt.event.MouseEvent;
import java.util.ArrayList;
import java.util.List;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * Tests {@link TablePopupMenu} against a laid-out table of four 20px rows and three 100px
 * columns, with cell selection on. The menu records each show and the selection it found,
 * since a real popup needs a display.
 */
class TablePopupMenuTest {

    private static final int ROW_HEIGHT = 20;
    private static final int COLUMN_WIDTH = 100;

    /** One call to {@code show}: where, and the lead cell selected at that moment. */
    private record Shown(Point at, int selectedRow, int selectedColumn) {
    }

    private JTable table;
    private final List<Shown> shown = new ArrayList<>();
    // The selected (column, row) each time the installer asked for a menu.
    private final List<Point> builtFor = new ArrayList<>();
    private JPopupMenu menu;

    @BeforeEach
    void setUp() {
        table = new JTable(4, 3);
        table.setRowHeight(ROW_HEIGHT);
        table.setCellSelectionEnabled(true);
        table.setSize(3 * COLUMN_WIDTH, 4 * ROW_HEIGHT);
        table.doLayout();
        menu = new JPopupMenu() {
            @Override
            public void show(Component invoker, int x, int y) {
                shown.add(new Shown(new Point(x, y), table.getSelectedRow(), table.getSelectedColumn()));
            }
        };
        TablePopupMenu.install(table, () -> {
            builtFor.add(new Point(table.getSelectedColumn(), table.getSelectedRow()));
            return menu;
        });
    }

    private static Point middleOf(int row, int column) {
        return new Point(column * COLUMN_WIDTH + COLUMN_WIDTH / 2, row * ROW_HEIGHT + ROW_HEIGHT / 2);
    }

    /** A right-button event; whether it is the popup trigger depends on the platform. */
    private void dispatch(int id, Point at, boolean popupTrigger) {
        table.dispatchEvent(new MouseEvent(table, id, System.currentTimeMillis(), 0,
            at.x, at.y, 1, popupTrigger, MouseEvent.BUTTON3));
    }

    private Action boundTo(KeyStroke key) {
        Object name = table.getInputMap(JComponent.WHEN_FOCUSED).get(key);
        assertNotNull(name, key + " is bound");
        return table.getActionMap().get(name);
    }

    @Test
    void rightClickSelectsTheClickedCellBeforeTheMenuShows() {
        table.changeSelection(0, 0, false, false);

        dispatch(MouseEvent.MOUSE_PRESSED, middleOf(2, 1), true);

        assertEquals(List.of(new Shown(middleOf(2, 1), 2, 1)), shown);
    }

    @Test
    void triggerOnReleaseOpensTheMenuOnce() {
        // As on Windows: the press is not the trigger, the release is.
        dispatch(MouseEvent.MOUSE_PRESSED, middleOf(1, 2), false);
        dispatch(MouseEvent.MOUSE_RELEASED, middleOf(1, 2), true);

        assertEquals(List.of(new Shown(middleOf(1, 2), 1, 2)), shown);
    }

    @Test
    void rightClickInsideTheSelectionKeepsItAndShowsTheMenu() {
        table.changeSelection(0, 0, false, false);
        table.changeSelection(2, 2, false, true);

        dispatch(MouseEvent.MOUSE_PRESSED, middleOf(1, 1), true);

        assertEquals(1, shown.size());
        assertArrayEquals(new int[] {0, 1, 2}, table.getSelectedRows());
        assertArrayEquals(new int[] {0, 1, 2}, table.getSelectedColumns());
    }

    @Test
    void pressAndReleaseThatAreNotTheTriggerShowNoMenuAndKeepTheSelection() {
        table.changeSelection(0, 0, false, false);

        dispatch(MouseEvent.MOUSE_PRESSED, middleOf(2, 1), false);
        dispatch(MouseEvent.MOUSE_RELEASED, middleOf(2, 1), false);

        assertTrue(shown.isEmpty());
        assertTrue(table.isCellSelected(0, 0));
        assertEquals(1, table.getSelectedRowCount());
    }

    @Test
    void aMenuIsAskedForOnEachShowAndOnlyAfterTheSelectionHasMoved() {
        table.changeSelection(0, 0, false, false);

        dispatch(MouseEvent.MOUSE_PRESSED, middleOf(2, 1), true);
        dispatch(MouseEvent.MOUSE_PRESSED, middleOf(3, 2), true);

        assertEquals(List.of(new Point(1, 2), new Point(2, 3)), builtFor,
            "built from the clicked cell each time, so in the current theme and for that cell");
    }

    @Test
    void shiftF10AndTheMenuKeyShowTheMenuBelowTheLeadCellAndKeepTheSelection() {
        table.changeSelection(1, 0, false, false);
        table.changeSelection(2, 1, false, true);
        Point belowLead = new Point(COLUMN_WIDTH, 3 * ROW_HEIGHT);

        for (KeyStroke key : List.of(
                KeyStroke.getKeyStroke(KeyEvent.VK_F10, InputEvent.SHIFT_DOWN_MASK),
                KeyStroke.getKeyStroke(KeyEvent.VK_CONTEXT_MENU, 0))) {
            shown.clear();
            builtFor.clear();
            boundTo(key).actionPerformed(new ActionEvent(table, ActionEvent.ACTION_PERFORMED, "show"));

            assertEquals(1, shown.size(), key.toString());
            assertEquals(1, builtFor.size(), "one menu asked for, " + key);
            assertEquals(belowLead, shown.get(0).at(), key.toString());
            assertArrayEquals(new int[] {1, 2}, table.getSelectedRows());
            assertArrayEquals(new int[] {0, 1}, table.getSelectedColumns());
        }
    }

    @Test
    void keyboardMenuWithNoSelectionShowsAtTheTopLeftOfTheVisibleTable() {
        assertEquals(new Point(0, 0), TablePopupMenu.belowLeadCell(table));
    }
}
