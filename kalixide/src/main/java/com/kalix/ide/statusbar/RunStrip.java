package com.kalix.ide.statusbar;

import com.kalix.ide.components.PopupTriggerListener;
import com.kalix.ide.components.PrimaryClickListener;
import com.kalix.ide.runs.Run;
import com.kalix.ide.runs.RunActions;
import com.kalix.ide.runs.RunAttention;

import javax.swing.JLabel;
import javax.swing.JPanel;
import java.awt.Cursor;
import java.awt.Dimension;
import java.awt.FlowLayout;
import java.awt.Graphics;
import java.awt.event.MouseEvent;
import java.time.Clock;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;
import java.util.function.Function;

/**
 * The rings in the status bar: one for each run that wants attention, which is a run
 * still going or one that has ended and not been looked at (ADR-0037 §6 and §7). The
 * oldest is on the left. Click a ring to go to its run in the Run Manager; right-click
 * for its menu.
 *
 * <p>A run that is going always has its ring. Ended runs take what is left of
 * {@link #MAX_RINGS}, the newest first. The run list beside the strip holds every run.</p>
 */
public final class RunStrip extends JPanel {

    /** The most rings shown, unless more runs than this are going. */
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
        long going = newestFirst.stream().filter(run -> !run.state().isFinal()).count();
        long endedRoom = Math.max(0, MAX_RINGS - going);
        List<Run> wanted = new ArrayList<>();
        for (Run run : newestFirst) {
            if (!run.state().isFinal()) {
                wanted.add(run);
            } else if (endedRoom > 0) {
                wanted.add(run);
                endedRoom--;
            }
        }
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
    private final class Ring extends JLabel {
        private final Run run;
        private final RunRingIcon icon;

        Ring(Run run) {
            this.run = run;
            this.icon = new RunRingIcon(run, RING_SIZE);
            setPreferredSize(new Dimension(RING_CELL, RING_CELL));
            setCursor(Cursor.getPredefinedCursor(Cursor.HAND_CURSOR));
            setToolTipText(""); // registers for tooltips; the text is made when one is shown
            // A Ctrl+click on macOS opens the menu and is not a click on the ring.
            addMouseListener(new PrimaryClickListener(e -> actions.reveal(run)));
            // The menu leaves the ring where it is: only going to the run counts as
            // looking at it.
            addMouseListener(new PopupTriggerListener(
                e -> RunMenu.forRun(run, actions, RunStrip.this).show(this, e.getX(), e.getY())));
        }

        @Override
        public String getToolTipText(MouseEvent event) {
            return RunDescriptions.tooltip(run, modelLabel.apply(run), clock.instant());
        }

        @Override
        protected void paintComponent(Graphics g) {
            // Named for the run as it is now: a rename does not rebuild the rings.
            getAccessibleContext().setAccessibleName(run.name() + ", " + RunDescriptions.state(run));
            icon.paintIcon(this, g, (getWidth() - RING_SIZE) / 2, (getHeight() - RING_SIZE) / 2);
        }
    }
}
