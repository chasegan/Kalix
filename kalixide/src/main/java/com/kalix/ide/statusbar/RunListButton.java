package com.kalix.ide.statusbar;

import com.kalix.ide.icons.ThemedIcon;
import com.kalix.ide.runs.Run;
import com.kalix.ide.runs.RunActions;
import com.kalix.ide.runs.RunAttention;
import com.kalix.ide.runs.RunRegistry;
import org.kordamp.ikonli.fontawesome6.FontAwesomeSolid;

import javax.swing.BorderFactory;
import javax.swing.JButton;
import javax.swing.JPopupMenu;
import javax.swing.JScrollPane;
import javax.swing.JWindow;
import javax.swing.ScrollPaneConstants;
import javax.swing.SwingUtilities;
import javax.swing.Timer;
import javax.swing.UIManager;
import java.awt.AWTEvent;
import java.awt.Color;
import java.awt.Component;
import java.awt.Dimension;
import java.awt.Point;
import java.awt.Toolkit;
import java.awt.Window;
import java.awt.event.AWTEventListener;
import java.awt.event.ComponentAdapter;
import java.awt.event.ComponentEvent;
import java.awt.event.KeyEvent;
import java.awt.event.MouseEvent;
import java.awt.event.WindowAdapter;
import java.awt.event.WindowEvent;
import java.time.Clock;
import java.util.function.Function;

/**
 * The status bar's button for the run list. Its text is the number of runs going. It
 * opens a list of every run held, newest first ({@link RunListPanel}). Click a run to go
 * to it in the Run Manager.
 *
 * <p>The list is a live view of the registry while it is open, and not a context menu
 * (ADR-0037, Links). Opening it counts as looking at every run (ADR-0037 §7). Clicking
 * the button again closes it, and right-clicking a row gives the run's menu.</p>
 */
public final class RunListButton extends JButton {

    private static final int ICON_SIZE = 14;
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
        getAccessibleContext().setAccessibleName("Runs");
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

        RunListPanel rows = new RunListPanel(registry, actions, modelLabel, clock,
            run -> {
                closeIfOpen();
                actions.reveal(run);
            },
            run -> {
                closeIfOpen();
                actions.remove(this, run);
            });
        // The list scrolls down only. A row is as wide as the list: a long model name is
        // cut short with an ellipsis, and Stop and Remove stay in view.
        JScrollPane scroll = new JScrollPane(rows,
            ScrollPaneConstants.VERTICAL_SCROLLBAR_AS_NEEDED,
            ScrollPaneConstants.HORIZONTAL_SCROLLBAR_NEVER);
        Color border = UIManager.getColor("Component.borderColor");
        scroll.setBorder(BorderFactory.createLineBorder(border != null ? border : Color.GRAY));
        window.add(scroll);

        Runnable fit = () -> {
            Dimension wanted = rows.getPreferredSize();
            scroll.setPreferredSize(new Dimension(LIST_WIDTH, Math.min(MOST_LIST_HEIGHT, wanted.height + 2)));
            window.pack();
            // Above the button, right edges together: the status bar is at the foot of the window.
            Point button = getLocationOnScreen();
            window.setLocation(button.x + getWidth() - window.getWidth(), button.y - window.getHeight());
        };
        // A run that only progresses keeps its row, and the window its size and place.
        Runnable fill = () -> {
            if (rows.refresh()) {
                fit.run();
            }
        };
        // One timer for every row's elapsed time, running only while the list is open.
        Timer everySecond = new Timer(1000, e -> rows.refresh());

        AWTEventListener pressOutsideOrEscape = event -> {
            if (event instanceof MouseEvent mouse && mouse.getID() == MouseEvent.MOUSE_PRESSED) {
                if (!isPartOfTheList(mouse.getComponent(), window) && closeList != null) {
                    closeList.run();
                }
            } else if (event instanceof KeyEvent key && key.getID() == KeyEvent.KEY_PRESSED
                    && key.getKeyCode() == KeyEvent.VK_ESCAPE && closeList != null) {
                closeList.run();
                key.consume(); // Escape closed the list; the editor does not get it too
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

        fit.run();
        attention.addChangeListener(fill);
        everySecond.start();
        Toolkit.getDefaultToolkit().addAWTEventListener(pressOutsideOrEscape,
            AWTEvent.MOUSE_EVENT_MASK | AWTEvent.KEY_EVENT_MASK);
        owner.addWindowListener(ownerLeft);
        owner.addComponentListener(ownerMoved);
        window.setVisible(true);
        attention.markAllSeen();
    }

    /** Whether the list is open, and so the modeller is looking at the runs. */
    public boolean isListOpen() {
        return closeList != null;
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
}
