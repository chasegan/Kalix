package com.kalix.ide.utils;

import javax.swing.JTable;
import java.awt.Point;

/**
 * Selects table cells for right-click menus, by the rule {@link TreeRows#selectForPopup}
 * holds for tree rows (ADR-0002 §4): a click outside the selection selects the clicked cell
 * alone, and a click inside the selection keeps it. A tree's empty space clears the
 * selection; a table has no container to act on, so a click below its last row changes
 * nothing.
 */
public final class TableCells {

    private TableCells() {
    }

    /**
     * Updates the selection for a right-click at {@code point}, in the table's coordinates.
     * A cell outside the selection becomes the selection. A cell inside it keeps it, so the
     * menu acts on all of it. A point outside the columns counts as the first column. A point
     * below the last row changes nothing.
     */
    public static void selectForPopup(JTable table, Point point) {
        int row = table.rowAtPoint(point);
        int column = Math.max(0, table.columnAtPoint(point));
        if (row >= 0 && !table.isCellSelected(row, column)) {
            table.changeSelection(row, column, false, false);
        }
    }
}
