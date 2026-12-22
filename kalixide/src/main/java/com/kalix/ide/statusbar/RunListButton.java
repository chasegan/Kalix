package com.kalix.ide.statusbar;

import com.kalix.ide.components.PopupTriggerListener;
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
import javax.swing.JWindow;
import javax.swing.ScrollPaneConstants;
import javax.swing.Scrollable;
import javax.swing.SwingUtilities;
import javax.swing.Timer;
import javax.swing.UIManager;
import java.awt.AWTEvent;
import java.awt.BorderLayout;
import java.awt.Color;
import java.awt.Component;
import java.awt.Dimension;
import java.awt.FlowLayout;
import java.awt.Font;
import java.awt.Graphics;
import java.awt.GridLayout;
import java.awt.Point;
import java.awt.Rectangle;
import java.awt.Toolkit;
import java.awt.Window;
import java.awt.event.AWTEventListener;
import java.awt.event.ComponentAdapter;
import java.awt.event.ComponentEvent;
import java.awt.event.KeyEvent;
import java.awt.event.MouseAdapter;
import java.awt.event.MouseEvent;
import java.awt.event.WindowAdapter;
import java.awt.event.WindowEvent;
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
 * (ADR-0037, Links). Opening it counts as looking at every run (ADR-0037 §7). Clicking
 * the button again closes it, and right-clicking a row gives the run's menu.</p>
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
    // Closes the open list; null while the list is closed.
    private Runnable closeList;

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
        addActionListener(e -> toggleList());
        attention.addChangeListener(this::showCount);
        showCount();
    }

    private void showCount() {
        int going = attention.goingCount();
        setText(going > 0 ? Integer.toString(going) : "");
    }

    /** Opens the list, or closes it if it is open: the button is a toggle. */
    private void toggleList() {
        if (closeList != null) {
            closeList.run();
        } else {
            openList();
        }
    }

    /**
     * Opens the list in a window of its own above the button. It is a plain window and not
     * a popup menu: a popup menu closes at any press outside it, the button's included,
     * so the button could not close it, and it closes when another popup opens, so a row
     * could have no context menu.
     *
     * <p>The window takes no focus, so the main window stays the active one. It closes at
     * a press anywhere outside it, at Escape, and when the main window is moved, resized,
     * minimised or left.</p>
     */
    private void openList() {
        Window owner = SwingUtilities.getWindowAncestor(this);
        JWindow window = new JWindow(owner);
        window.setFocusableWindowState(false);
        window.setType(Window.Type.POPUP);

        JPanel rows = new Rows();
        // The list scrolls down only. A row is as wide as the list: a long model name is
        // cut short with an ellipsis, and Stop and Remove stay in view.
        JScrollPane scroll = new JScrollPane(rows,
            ScrollPaneConstants.VERTICAL_SCROLLBAR_AS_NEEDED,
            ScrollPaneConstants.HORIZONTAL_SCROLLBAR_NEVER);
        Color border = UIManager.getColor("Component.borderColor");
        scroll.setBorder(BorderFactory.createLineBorder(border != null ? border : Color.GRAY));
        window.add(scroll);

        Runnable fill = () -> {
            fill(rows);
            Dimension wanted = rows.getPreferredSize();
            scroll.setPreferredSize(new Dimension(LIST_WIDTH, Math.min(MOST_LIST_HEIGHT, wanted.height + 2)));
            window.pack();
            // Above the button, right edges together: the status bar is at the foot of the window.
            Point button = getLocationOnScreen();
            window.setLocation(button.x + getWidth() - window.getWidth(), button.y - window.getHeight());
        };
        // One timer for every row's elapsed time, running only while the list is open.
        Timer everySecond = new Timer(1000, e -> rows.repaint());

        AWTEventListener pressOutsideOrEscape = event -> {
            if (event instanceof MouseEvent mouse && mouse.getID() == MouseEvent.MOUSE_PRESSED) {
                if (!isPartOfTheList(mouse.getComponent(), window) && closeList != null) {
                    closeList.run();
                }
            } else if (event instanceof KeyEvent key && key.getID() == KeyEvent.KEY_PRESSED
                    && key.getKeyCode() == KeyEvent.VK_ESCAPE && closeList != null) {
                closeList.run();
            }
        };
        WindowAdapter ownerLeft = new WindowAdapter() {
            @Override
            public void windowDeactivated(WindowEvent e) {
                closeIfOpen();
            }

            @Override
            public void windowIconified(WindowEvent e) {
                closeIfOpen();
            }
        };
        ComponentAdapter ownerMoved = new ComponentAdapter() {
            @Override
            public void componentMoved(ComponentEvent e) {
                closeIfOpen();
            }

            @Override
            public void componentResized(ComponentEvent e) {
                closeIfOpen();
            }
        };

        closeList = () -> {
            closeList = null;
            Toolkit.getDefaultToolkit().removeAWTEventListener(pressOutsideOrEscape);
            owner.removeWindowListener(ownerLeft);
            owner.removeComponentListener(ownerMoved);
            attention.removeChangeListener(fill);
            everySecond.stop();
            window.dispose();
        };

        fill.run();
        attention.addChangeListener(fill);
        everySecond.start();
        Toolkit.getDefaultToolkit().addAWTEventListener(pressOutsideOrEscape,
            AWTEvent.MOUSE_EVENT_MASK | AWTEvent.KEY_EVENT_MASK);
        owner.addWindowListener(ownerLeft);
        owner.addComponentListener(ownerMoved);
        window.setVisible(true);
        attention.markAllSeen();
    }

    private void closeIfOpen() {
        if (closeList != null) {
            closeList.run();
        }
    }

    /**
     * Whether a press on {@code pressed} is inside the list: on the list itself, on this
     * button (which closes the list by its own action), or on a row's context menu.
     */
    private boolean isPartOfTheList(Component pressed, Window list) {
        if (pressed == null) {
            return true;
        }
        return SwingUtilities.isDescendingFrom(pressed, list)
            || SwingUtilities.isDescendingFrom(pressed, this)
            || pressed instanceof JPopupMenu
            || SwingUtilities.getAncestorOfClass(JPopupMenu.class, pressed) != null;
    }

    /** Makes {@code rows} the registry's runs as they are now, newest first. */
    private void fill(JPanel rows) {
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
            rows.add(new Row(run));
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

        Row(Run run) {
            super(new BorderLayout(8, 0));
            this.run = run;
            setAlignmentX(Component.LEFT_ALIGNMENT);
            setBorder(BorderFactory.createEmptyBorder(5, 10, 5, 6));

            JLabel ring = new JLabel(new RunRingIcon(run, RING_SIZE));
            add(ring, BorderLayout.WEST);

            JLabel name = new JLabel(run.name());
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

            JButton stop = rowButton(FontAwesomeSolid.STOP, "Stop");
            stop.setEnabled(actions.canStop(run)); // greyed for a run that has ended
            stop.addActionListener(e -> actions.stop(run));
            JButton remove = rowButton(FontAwesomeSolid.TIMES, "Remove");
            remove.addActionListener(e -> {
                closeIfOpen();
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
                    if (SwingUtilities.isLeftMouseButton(e) && !e.isPopupTrigger()) {
                        closeIfOpen();
                        actions.reveal(run);
                    }
                }
            };
            // The same menu as the run's ring, built when shown (ADR-0025 §1).
            PopupTriggerListener menu = new PopupTriggerListener(e -> RunMenu
                .forRun(run, actions, RunListButton.this).show(e.getComponent(), e.getX(), e.getY()));
            for (Component part : new Component[] {this, ring, text}) {
                part.addMouseListener(mouse);
                part.addMouseListener(menu);
            }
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
