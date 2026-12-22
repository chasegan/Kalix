package com.kalix.ide.statusbar;

import com.kalix.ide.icons.ThemedIcon;
import com.kalix.ide.runs.Run;
import com.kalix.ide.runs.RunActions;
import com.kalix.ide.runs.RunAttention;
import com.kalix.ide.runs.RunRegistry;
import org.kordamp.ikonli.fontawesome6.FontAwesomeSolid;

import javax.swing.BorderFactory;
import javax.swing.Box;
import javax.swing.BoxLayout;
import javax.swing.JButton;
import javax.swing.JLabel;
import javax.swing.JPanel;
import javax.swing.JPopupMenu;
import javax.swing.JScrollPane;
import javax.swing.ScrollPaneConstants;
import javax.swing.Scrollable;
import javax.swing.SwingUtilities;
import javax.swing.Timer;
import javax.swing.UIManager;
import javax.swing.event.PopupMenuEvent;
import javax.swing.event.PopupMenuListener;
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
import java.util.List;
import java.util.function.Function;

/**
 * The status bar's button for the run list. Its text is the number of runs going. It
 * opens a list of every run held, newest first: each with its ring, its name, its model,
 * its state and how long it has taken, and with Stop and Remove. Click a run to go to it
 * in the Run Manager.
 *
 * <p>The list is a live view of the registry while it is open, and not a context menu
 * (ADR-0037, Links). Opening it counts as looking at every run (ADR-0037 §7).</p>
 */
public final class RunListButton extends JButton {

    private static final int ICON_SIZE = 14;
    private static final int RING_SIZE = 16;
    private static final int LIST_WIDTH = 340;
    private static final int MOST_LIST_HEIGHT = 320;

    private final RunRegistry registry;
    private final RunAttention attention;
    private final RunActions actions;
    private final Function<Run, String> modelLabel;
    private final Clock clock;

    public RunListButton(RunRegistry registry, RunAttention attention, RunActions actions,
                         Function<Run, String> modelLabel, Clock clock) {
        super(ThemedIcon.of(FontAwesomeSolid.LIST_UL, ICON_SIZE));
        this.registry = registry;
        this.attention = attention;
        this.actions = actions;
        this.modelLabel = modelLabel;
        this.clock = clock;
        setToolTipText("Runs");
        putClientProperty("JButton.buttonType", "toolBarButton"); // FlatLaf: hover/press highlight
        setFocusable(false);
        addActionListener(e -> showList());
        attention.addChangeListener(this::showCount);
        showCount();
    }

    private void showCount() {
        int going = attention.goingCount();
        setText(going > 0 ? Integer.toString(going) : "");
    }

    private void showList() {
        JPopupMenu popup = new JPopupMenu();
        popup.setLayout(new BorderLayout());
        JPanel rows = new Rows();
        // The list scrolls down only. A row is as wide as the list: a long model name is
        // cut short with an ellipsis, and Stop and Remove stay in view.
        JScrollPane scroll = new JScrollPane(rows,
            ScrollPaneConstants.VERTICAL_SCROLLBAR_AS_NEEDED,
            ScrollPaneConstants.HORIZONTAL_SCROLLBAR_NEVER);
        scroll.setBorder(BorderFactory.createEmptyBorder());
        popup.add(scroll, BorderLayout.CENTER);

        Runnable fill = () -> {
            fill(rows, popup);
            Dimension wanted = rows.getPreferredSize();
            scroll.setPreferredSize(new Dimension(LIST_WIDTH, Math.min(MOST_LIST_HEIGHT, wanted.height)));
            if (popup.isVisible()) {
                popup.pack();
            }
        };
        // One timer for every row's elapsed time, running only while the list is open.
        Timer everySecond = new Timer(1000, e -> rows.repaint());
        popup.addPopupMenuListener(new PopupMenuListener() {
            @Override
            public void popupMenuWillBecomeVisible(PopupMenuEvent e) {
                attention.addChangeListener(fill);
                everySecond.start();
            }

            @Override
            public void popupMenuWillBecomeInvisible(PopupMenuEvent e) {
                attention.removeChangeListener(fill);
                everySecond.stop();
            }

            @Override
            public void popupMenuCanceled(PopupMenuEvent e) {
                // popupMenuWillBecomeInvisible follows
            }
        });

        fill.run();
        // Above the button, right edges together: the status bar is at the foot of the window.
        Dimension size = popup.getPreferredSize();
        popup.show(this, getWidth() - size.width, -size.height);
        attention.markAllSeen();
    }

    /** Makes {@code rows} the registry's runs as they are now, newest first. */
    private void fill(JPanel rows, JPopupMenu popup) {
        List<Run> runs = registry.runs();
        rows.removeAll();
        if (runs.isEmpty()) {
            JLabel none = new JLabel("No runs");
            none.setEnabled(false);
            none.setBorder(BorderFactory.createEmptyBorder(8, 12, 8, 12));
            none.setAlignmentX(Component.LEFT_ALIGNMENT);
            rows.add(none);
        }
        for (Run run : runs) {
            rows.add(new Row(run, popup));
        }
        rows.revalidate();
        rows.repaint();
    }

    /** The rows, one above another, each as wide as the list. */
    private static final class Rows extends JPanel implements Scrollable {
        Rows() {
            setLayout(new BoxLayout(this, BoxLayout.Y_AXIS));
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
    }

    /** One run in the list. */
    private final class Row extends JPanel {
        private final Run run;
        private final JLabel summary = new JLabel();
        private boolean hovered;

        Row(Run run, JPopupMenu popup) {
            super(new BorderLayout(8, 0));
            this.run = run;
            setAlignmentX(Component.LEFT_ALIGNMENT);
            setBorder(BorderFactory.createEmptyBorder(5, 10, 5, 6));

            JLabel ring = new JLabel(new RunRingIcon(run, RING_SIZE)) {
                @Override
                public String getToolTipText(MouseEvent event) {
                    return tip();
                }
            };
            ring.setToolTipText("");
            add(ring, BorderLayout.WEST);

            JLabel name = new JLabel(run.name());
            name.setFont(name.getFont().deriveFont(Font.BOLD));
            summary.setEnabled(false); // the theme's muted text
            // A grid gives each label the width the row has left, so a label too long
            // for it is cut short; the row's tooltip gives the words in full.
            name.setMinimumSize(new Dimension(0, 0));
            summary.setMinimumSize(new Dimension(0, 0));
            JPanel text = new JPanel(new GridLayout(2, 1)) {
                @Override
                public String getToolTipText(MouseEvent event) {
                    return tip();
                }
            };
            text.setToolTipText("");
            text.setOpaque(false);
            text.add(name);
            text.add(summary);
            add(text, BorderLayout.CENTER);
            setToolTipText(""); // registers for tooltips; the text is made when one is shown

            JButton stop = rowButton(FontAwesomeSolid.STOP, "Stop");
            stop.setEnabled(actions.canStop(run)); // greyed for a run that has ended
            stop.addActionListener(e -> actions.stop(run));
            JButton remove = rowButton(FontAwesomeSolid.TIMES, "Remove");
            remove.addActionListener(e -> {
                popup.setVisible(false);
                actions.remove(RunListButton.this, run);
            });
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

                @Override
                public void mouseClicked(MouseEvent e) {
                    popup.setVisible(false);
                    actions.reveal(run);
                }
            };
            addMouseListener(mouse);
            ring.addMouseListener(mouse);
            text.addMouseListener(mouse);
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
        public String getToolTipText(MouseEvent event) {
            return tip();
        }

        /** The row's words in full, for when the row has cut them short. */
        private String tip() {
            return RunDescriptions.tooltip(run, modelLabel.apply(run), clock.instant());
        }

        @Override
        protected void paintComponent(Graphics g) {
            // The words are brought up to date as the row paints, which the list's timer
            // makes happen every second.
            summary.setText(RunDescriptions.summary(run, modelLabel.apply(run), clock.instant()));
            Color wash = hovered ? UIManager.getColor("MenuItem.selectionBackground") : null;
            setOpaque(false);
            if (wash != null) {
                g.setColor(new Color(wash.getRed(), wash.getGreen(), wash.getBlue(), 60));
                g.fillRect(0, 0, getWidth(), getHeight());
            }
            super.paintComponent(g);
        }
    }
}
