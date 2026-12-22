package com.kalix.ide.statusbar;

import com.kalix.ide.runs.Run;
import com.kalix.ide.runs.RunActions;

import javax.swing.JMenuItem;
import javax.swing.JPopupMenu;
import java.awt.Component;

/**
 * The right-click menu for a run in the status bar. It is built when it is shown
 * (ADR-0025 §1). An item that does not apply to the run stays, greyed, so the modeller
 * learns it exists (ADR-0002 §4), and Remove is last (ADR-0002 §1).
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

        JMenuItem copyFailure = new JMenuItem("Copy error message");
        copyFailure.addActionListener(e -> actions.copyFailure(run));
        copyFailure.setEnabled(actions.canCopyFailure(run));
        menu.add(copyFailure);

        menu.addSeparator();

        JMenuItem stop = new JMenuItem("Stop");
        stop.addActionListener(e -> actions.stop(run));
        stop.setEnabled(actions.canStop(run));
        menu.add(stop);

        JMenuItem remove = new JMenuItem("Remove");
        remove.addActionListener(e -> actions.remove(parent, run));
        menu.add(remove);

        return menu;
    }
}
