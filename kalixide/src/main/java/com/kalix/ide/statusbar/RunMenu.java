package com.kalix.ide.statusbar;

import com.kalix.ide.runs.Run;
import com.kalix.ide.runs.RunActions;

import javax.swing.JMenuItem;
import javax.swing.JPopupMenu;
import java.awt.Component;

/**
 * The right-click menu for a run in the status bar. It is built when it is shown
 * (ADR-0025 §1). Its blocks are in the order of ADR-0002 §1: Stop, which is particular
 * to a run; Copy error message, a clipboard item; and Remove, alone in the last block.
 * An item that cannot apply to the run is left out (ADR-0002 §4): Stop for a run that has
 * ended, and Copy error message for a run that has not failed.
 */
final class RunMenu {

    private RunMenu() {
    }

    /**
     * A new menu for {@code run}.
     *
     * @param parent the component a confirmation dialog belongs to
     */
    static JPopupMenu forRun(Run run, RunActions actions, Component parent) {
        JPopupMenu menu = new JPopupMenu();

        if (actions.canStop(run)) {
            JMenuItem stop = new JMenuItem("Stop");
            stop.addActionListener(e -> actions.stop(run));
            menu.add(stop);
            menu.addSeparator();
        }

        if (actions.canCopyFailure(run)) {
            JMenuItem copyFailure = new JMenuItem("Copy error message");
            copyFailure.addActionListener(e -> actions.copyFailure(run));
            menu.add(copyFailure);
            menu.addSeparator();
        }

        JMenuItem remove = new JMenuItem("Remove");
        remove.addActionListener(e -> actions.remove(parent, run));
        menu.add(remove);

        return menu;
    }
}
