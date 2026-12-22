package com.kalix.ide.statusbar;

import com.kalix.ide.components.PopupTriggerListener;
import com.kalix.ide.runs.Run;
import com.kalix.ide.runs.RunActions;
import com.kalix.ide.runs.RunAttention;

import javax.swing.JComponent;
import javax.swing.JMenuItem;
import javax.swing.JPanel;
import javax.swing.JPopupMenu;
import javax.swing.SwingUtilities;
import java.awt.Cursor;
import java.awt.Dimension;
import java.awt.FlowLayout;
import java.awt.Graphics;
import java.awt.event.MouseAdapter;
import java.awt.event.MouseEvent;
import java.time.Clock;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;
import java.util.function.Function;

/**
 * The rings in the status bar: one for each run that wants attention, which is a run
 * still going or one that has ended and not been looked at (ADR-0037 §6 and §7). The
 * oldest is on the left. Click a ring to go to its run in the Run Manager; right-click to
 * stop it.
 *
 * <p>The strip shows no more than {@link #MAX_RINGS}, the newest. The run list beside it
 * holds every run.</p>
 */
public final class RunStrip extends JPanel {

    /** The most rings shown. */
    static final int MAX_RINGS = 6;
    private static final int RING_SIZE = 14;
    private static final int RING_CELL = 20;

    private final RunAttention attention;
    private final RunActions actions;
    private final Function<Run, String> modelLabel;
    private final Clock clock;
    private List<Run> shown = List.of();

    /**
     * @param attention  which runs want attention, and when that changes
     * @param actions    what a ring's click and menu do
     * @param modelLabel the name to show for a run's model
     * @param clock      the time, for how long a run has taken
     */
    public RunStrip(RunAttention attention, RunActions actions, Function<Run, String> modelLabel,
                    Clock clock) {
        super(new FlowLayout(FlowLayout.RIGHT, 0, 0));
        this.attention = attention;
        this.actions = actions;
        this.modelLabel = modelLabel;
        this.clock = clock;
        setOpaque(false);
        attention.addChangeListener(this::refresh);
        refresh();
    }

    /** The runs with a ring now, oldest first. */
    List<Run> shownRuns() {
        return shown;
    }

    private void refresh() {
        List<Run> newestFirst = attention.wantingAttention();
        List<Run> wanted = new ArrayList<>(newestFirst.subList(0, Math.min(MAX_RINGS, newestFirst.size())));
        Collections.reverse(wanted);
        if (!wanted.equals(shown)) {
            shown = List.copyOf(wanted);
            removeAll();
            for (Run run : shown) {
                add(new Ring(run));
            }
            revalidate();
        }
        repaint();
    }

    /** One run's ring. */
    private final class Ring extends JComponent {
        private final Run run;
        private final RunRingIcon icon;

        Ring(Run run) {
            this.run = run;
            this.icon = new RunRingIcon(run, RING_SIZE);
            setPreferredSize(new Dimension(RING_CELL, RING_CELL));
            setCursor(Cursor.getPredefinedCursor(Cursor.HAND_CURSOR));
            setToolTipText(""); // registers for tooltips; the text is made when one is shown
            addMouseListener(new MouseAdapter() {
                @Override
                public void mouseClicked(MouseEvent e) {
                    if (SwingUtilities.isLeftMouseButton(e) && !e.isPopupTrigger()) {
                        actions.reveal(run);
                    }
                }
            });
            // Built when shown (ADR-0025 §1).
            addMouseListener(new PopupTriggerListener(e -> menu().show(this, e.getX(), e.getY())));
        }

        private JPopupMenu menu() {
            JPopupMenu menu = new JPopupMenu();
            JMenuItem stop = new JMenuItem("Stop");
            stop.addActionListener(e -> actions.stop(run));
            stop.setEnabled(actions.canStop(run)); // greyed, so it is seen to exist (ADR-0002 §4)
            menu.add(stop);
            return menu;
        }

        @Override
        public String getToolTipText(MouseEvent event) {
            return RunDescriptions.tooltip(run, modelLabel.apply(run), clock.instant());
        }

        @Override
        protected void paintComponent(Graphics g) {
            icon.paintIcon(this, g, (getWidth() - RING_SIZE) / 2, (getHeight() - RING_SIZE) / 2);
        }
    }
}
