package com.kalix.ide.statusbar;

import com.kalix.ide.components.PopupTriggerListener;
import com.kalix.ide.components.PrimaryClickListener;
import com.kalix.ide.icons.ThemedIcon;
import com.kalix.ide.runs.Run;
import com.kalix.ide.runs.RunActions;
import com.kalix.ide.runs.RunRegistry;
import org.kordamp.ikonli.fontawesome6.FontAwesomeSolid;

import javax.swing.BorderFactory;
import javax.swing.Box;
import javax.swing.BoxLayout;
import javax.swing.JButton;
import javax.swing.JLabel;
import javax.swing.JPanel;
import javax.swing.Scrollable;
import javax.swing.SwingUtilities;
import javax.swing.UIManager;
import java.awt.BorderLayout;
import java.awt.Color;
import java.awt.Component;
import java.awt.Dimension;
import java.awt.FlowLayout;
import java.awt.Font;
import java.awt.Graphics;
import java.awt.GridLayout;
import java.awt.Rectangle;
import java.awt.event.MouseAdapter;
import java.awt.event.MouseEvent;
import java.time.Clock;
import java.util.ArrayList;
import java.util.List;
import java.util.function.Consumer;
import java.util.function.Function;

/**
 * The rows of the run list: every run the registry holds, newest first, one above
 * another and each as wide as the list. A row has the run's ring, its name, a line giving
 * its model, state and time taken, and Stop and Remove.
 *
 * <p>{@link #refresh} brings the rows up to date. It makes new rows only when the runs
 * themselves have changed. A run that has only progressed keeps its row, so a button
 * under the mouse is never replaced between a press and its release.</p>
 */
final class RunListPanel extends JPanel implements Scrollable {

    private static final int RING_SIZE = 16;

    private final RunRegistry registry;
    private final RunActions actions;
    private final Function<Run, String> modelLabel;
    private final Clock clock;
    private final Consumer<Run> onReveal;
    private final Consumer<Run> onRemove;
    private List<Run> shown = List.of();
    private final List<Row> rows = new ArrayList<>();

    /**
     * @param onReveal what a click on a run's row does
     * @param onRemove what a run's Remove button does
     */
    RunListPanel(RunRegistry registry, RunActions actions, Function<Run, String> modelLabel,
                 Clock clock, Consumer<Run> onReveal, Consumer<Run> onRemove) {
        this.registry = registry;
        this.actions = actions;
        this.modelLabel = modelLabel;
        this.clock = clock;
        this.onReveal = onReveal;
        this.onRemove = onRemove;
        setLayout(new BoxLayout(this, BoxLayout.Y_AXIS));
        refresh();
    }

    /** The runs with a row now, top to bottom. */
    List<Run> shownRuns() {
        return shown;
    }

    /**
     * Brings the rows up to date with the registry.
     *
     * @return whether rows were added or removed, so the list's size may have changed
     */
    boolean refresh() {
        List<Run> runs = registry.runs();
        boolean rebuilt = !runs.equals(shown) || getComponentCount() == 0;
        if (rebuilt) {
            shown = List.copyOf(runs);
            rows.clear();
            removeAll();
            if (runs.isEmpty()) {
                JLabel none = new JLabel("No runs");
                none.setEnabled(false);
                none.setBorder(BorderFactory.createEmptyBorder(8, 12, 8, 12));
                none.setAlignmentX(Component.LEFT_ALIGNMENT);
                add(none);
            }
            for (Run run : runs) {
                Row row = new Row(run);
                rows.add(row);
                add(row);
            }
            revalidate();
        }
        rows.forEach(Row::update);
        repaint();
        return rebuilt;
    }

    @Override
    public Dimension getPreferredScrollableViewportSize() {
        return getPreferredSize();
    }

    @Override
    public int getScrollableUnitIncrement(Rectangle visible, int orientation, int direction) {
        return 16;
    }

    @Override
    public int getScrollableBlockIncrement(Rectangle visible, int orientation, int direction) {
        return visible.height;
    }

    @Override
    public boolean getScrollableTracksViewportWidth() {
        return true;
    }

    @Override
    public boolean getScrollableTracksViewportHeight() {
        return false;
    }

    /** One run in the list. */
    final class Row extends JPanel {
        private final Run run;
        private final JLabel name = new JLabel();
        private final JLabel summary = new JLabel();
        final JButton stop = rowButton(FontAwesomeSolid.STOP, "Stop");
        final JButton remove = rowButton(FontAwesomeSolid.TIMES, "Remove");
        private boolean hovered;

        Row(Run run) {
            super(new BorderLayout(8, 0));
            this.run = run;
            setOpaque(false);
            setAlignmentX(Component.LEFT_ALIGNMENT);
            setBorder(BorderFactory.createEmptyBorder(5, 10, 5, 6));

            JLabel ring = new JLabel(new RunRingIcon(run, RING_SIZE));
            add(ring, BorderLayout.WEST);

            name.setFont(name.getFont().deriveFont(Font.BOLD));
            summary.setEnabled(false); // the theme's muted text
            // A grid gives each label the width the row has left, so a label too long
            // for it is cut short. A row has no tooltip: one would sit over the rows
            // the modeller is working down.
            name.setMinimumSize(new Dimension(0, 0));
            summary.setMinimumSize(new Dimension(0, 0));
            JPanel text = new JPanel(new GridLayout(2, 1));
            text.setOpaque(false);
            text.add(name);
            text.add(summary);
            add(text, BorderLayout.CENTER);

            stop.addActionListener(e -> actions.stop(run));
            remove.addActionListener(e -> onRemove.accept(run));
            JPanel buttons = new JPanel(new FlowLayout(FlowLayout.RIGHT, 0, 0));
            buttons.setOpaque(false);
            buttons.add(stop);
            buttons.add(Box.createHorizontalStrut(2));
            buttons.add(remove);
            add(buttons, BorderLayout.EAST);

            MouseAdapter mouse = new MouseAdapter() {
                @Override
                public void mouseEntered(MouseEvent e) {
                    setHovered(true);
                }

                @Override
                public void mouseExited(MouseEvent e) {
                    // Moving onto a child of the row is still inside the row.
                    setHovered(contains(SwingUtilities.convertPoint(
                        e.getComponent(), e.getPoint(), Row.this)));
                }

            };
            // A Ctrl+click on macOS opens the menu and is not a click on the row.
            PrimaryClickListener click = new PrimaryClickListener(e -> onReveal.accept(run));
            // The same menu as the run's ring, built when shown (ADR-0025 §1).
            PopupTriggerListener menu = new PopupTriggerListener(e -> RunMenu
                .forRun(run, actions, RunListPanel.this).show(e.getComponent(), e.getX(), e.getY()));
            for (Component part : new Component[] {this, ring, text}) {
                part.addMouseListener(mouse);
                part.addMouseListener(click);
                part.addMouseListener(menu);
            }
            update();
        }

        /** Brings the row's words and its Stop button up to date with its run. */
        void update() {
            name.setText(run.name());
            summary.setText(RunDescriptions.summary(run, modelLabel.apply(run), clock.instant()));
            stop.setEnabled(actions.canStop(run)); // greyed for a run that has ended
            // Named for the run, which may have been renamed since the row was made.
            stop.getAccessibleContext().setAccessibleName("Stop " + run.name());
            remove.getAccessibleContext().setAccessibleName("Remove " + run.name());
        }

        String summaryText() {
            return summary.getText();
        }

        private JButton rowButton(FontAwesomeSolid glyph, String tip) {
            JButton button = new JButton(ThemedIcon.of(glyph, 11));
            button.setToolTipText(tip);
            button.putClientProperty("JButton.buttonType", "toolBarButton");
            button.setFocusable(false);
            return button;
        }

        private void setHovered(boolean hovered) {
            if (this.hovered != hovered) {
                this.hovered = hovered;
                repaint();
            }
        }

        @Override
        public Dimension getMaximumSize() {
            return new Dimension(Integer.MAX_VALUE, getPreferredSize().height);
        }

        @Override
        protected void paintComponent(Graphics g) {
            Color wash = hovered ? UIManager.getColor("MenuItem.selectionBackground") : null;
            if (wash != null) {
                g.setColor(new Color(wash.getRed(), wash.getGreen(), wash.getBlue(), 60));
                g.fillRect(0, 0, getWidth(), getHeight());
            }
            super.paintComponent(g);
        }
    }

    /** The rows, top to bottom, for a test to press their buttons. */
    List<Row> rows() {
        return rows;
    }
}
