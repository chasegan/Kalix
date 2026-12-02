package com.kalix.ide.components;

import com.kalix.ide.utils.TableCells;

import javax.swing.AbstractAction;
import javax.swing.InputMap;
import javax.swing.JComponent;
import javax.swing.JPopupMenu;
import javax.swing.JTable;
import javax.swing.KeyStroke;
import javax.swing.SwingUtilities;
import java.awt.Point;
import java.awt.Rectangle;
import java.awt.event.ActionEvent;
import java.awt.event.InputEvent;
import java.awt.event.KeyEvent;

/**
 * Opens a table's context menu: select first, then show. A right-click selects the clicked
 * cell by {@link TableCells#selectForPopup} and shows the menu at the pointer. Shift+F10 and
 * the Menu key show it for the current selection, below the lead cell (ADR-0002 §4).
 *
 * <p>The menu is shown from a listener, not set as the table's component popup menu. Swing
 * opens a component popup menu before any mouse listener of the table sees the click, so the
 * selection could only be moved from inside the menu's own listeners, in an order nothing
 * fixes. Here the selection is settled before the menu's listeners run, so they may read it.
 *
 * <p>A theme switch restyles a component's popup menu with the component, and a menu shown
 * from a listener belongs to no component. So the menu is restyled here, whenever the table is.
 */
public final class TablePopupMenu {

    private static final String SHOW_FOR_SELECTION = "kalix.showPopupMenuForSelection";

    private TablePopupMenu() {
    }

    /** Makes {@code menu} the context menu of {@code table}. */
    public static void install(JTable table, JPopupMenu menu) {
        table.addMouseListener(new PopupTriggerListener(e -> {
            TableCells.selectForPopup(table, e.getPoint());
            menu.show(table, e.getX(), e.getY());
        }));

        table.getActionMap().put(SHOW_FOR_SELECTION, new AbstractAction() {
            @Override
            public void actionPerformed(ActionEvent e) {
                Point at = belowLeadCell(table);
                menu.show(table, at.x, at.y);
            }
        });
        // Only while the table itself has the focus, so a focused cell editor keeps these keys.
        InputMap keys = table.getInputMap(JComponent.WHEN_FOCUSED);
        keys.put(KeyStroke.getKeyStroke(KeyEvent.VK_F10, InputEvent.SHIFT_DOWN_MASK), SHOW_FOR_SELECTION);
        keys.put(KeyStroke.getKeyStroke(KeyEvent.VK_CONTEXT_MENU, 0), SHOW_FOR_SELECTION);

        table.addPropertyChangeListener("UI", e -> SwingUtilities.updateComponentTreeUI(menu));
    }

    /**
     * The bottom-left corner of the visible part of the lead selected cell, or the top-left
     * corner of the visible table when no selected cell is in view.
     */
    static Point belowLeadCell(JTable table) {
        Rectangle visible = table.getVisibleRect();
        int row = table.getSelectionModel().getLeadSelectionIndex();
        int column = table.getColumnModel().getSelectionModel().getLeadSelectionIndex();
        if (row >= 0 && column >= 0 && table.isCellSelected(row, column)) {
            Rectangle cell = table.getCellRect(row, column, true).intersection(visible);
            if (!cell.isEmpty()) {
                return new Point(cell.x, cell.y + cell.height);
            }
        }
        return visible.getLocation();
    }
}
