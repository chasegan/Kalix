package com.kalix.ide.statusbar;

import com.kalix.ide.components.PopupTriggerListener;
import com.kalix.ide.constants.AppConstants;
import com.kalix.ide.utils.ThemeUtils;
import org.kordamp.ikonli.fontawesome6.FontAwesomeSolid;
import org.kordamp.ikonli.swing.FontIcon;

import javax.swing.BorderFactory;
import javax.swing.JButton;
import javax.swing.JComponent;
import javax.swing.JLabel;
import javax.swing.JPanel;
import javax.swing.JPopupMenu;
import javax.swing.SwingUtilities;
import java.awt.BorderLayout;
import java.awt.Dimension;
import java.awt.FlowLayout;

/**
 * The bar at the foot of the main window: the error-log button and the status message on
 * the left, and the run rings and the run-list button on the right.
 */
public final class StatusBar extends JPanel {

    private final JLabel message = new JLabel(AppConstants.STATUS_READY);
    // Its text is the error count. Null while the superclass constructor runs updateUI.
    private final JButton errorLogButton;
    private final JPanel rightEnd = new JPanel(new FlowLayout(FlowLayout.RIGHT, 4, 0));

    /**
     * @param openErrorLog  opens the error log
     * @param clearErrorLog empties the error log
     */
    public StatusBar(Runnable openErrorLog, Runnable clearErrorLog) {
        super(new BorderLayout());
        message.setBorder(BorderFactory.createEmptyBorder(
            AppConstants.STATUS_LABEL_BORDER_V, AppConstants.STATUS_LABEL_BORDER_H,
            AppConstants.STATUS_LABEL_BORDER_V, AppConstants.STATUS_LABEL_BORDER_H));

        errorLogButton = new JButton(errorLogIcon());
        errorLogButton.setToolTipText("Open the error log");
        errorLogButton.putClientProperty("JButton.buttonType", "toolBarButton"); // FlatLaf: hover/press highlight
        errorLogButton.setFocusable(false);
        errorLogButton.setVisible(false); // shown once the first error is logged
        errorLogButton.addActionListener(e -> openErrorLog.run());
        // Built when shown, so it is in the current theme (ADR-0025 §1).
        errorLogButton.addMouseListener(new PopupTriggerListener(e -> {
            JPopupMenu menu = new JPopupMenu();
            menu.add("Open").addActionListener(a -> openErrorLog.run());
            menu.addSeparator();
            menu.add("Clear").addActionListener(a -> clearErrorLog.run());
            menu.show(errorLogButton, e.getX(), e.getY());
        }));

        // The message is in the centre, which takes what width the two ends leave. A
        // message too long for it is cut short with an ellipsis, so it never covers the
        // run rings; its tooltip gives it in full.
        message.setMinimumSize(new Dimension(0, 0));
        JPanel left = new JPanel(new BorderLayout());
        left.add(errorLogButton, BorderLayout.WEST);
        left.add(message, BorderLayout.CENTER);
        add(left, BorderLayout.CENTER);

        JPanel rightCentred = new JPanel(new BorderLayout());
        rightCentred.add(rightEnd, BorderLayout.CENTER);
        rightCentred.setBorder(BorderFactory.createEmptyBorder(0, 0, 0, 4));
        add(rightCentred, BorderLayout.EAST);

        setBorder(BorderFactory.createLoweredBevelBorder());
    }

    /**
     * Adds {@code components} at the right-hand end, left to right. The bar is built
     * first, so that there is somewhere to report to while the rest is built.
     */
    public void addToRight(JComponent... components) {
        for (JComponent component : components) {
            rightEnd.add(component);
        }
        revalidate();
    }

    /** Shows {@code text} as the status message. Safe from any thread. */
    public void setMessage(String text) {
        if (SwingUtilities.isEventDispatchThread()) {
            showMessage(text);
        } else {
            SwingUtilities.invokeLater(() -> showMessage(text));
        }
    }

    private void showMessage(String text) {
        message.setText(text);
        message.setToolTipText(TooltipText.of(text));
    }

    /** Shows the error-log button with {@code count} on it, or hides it when the log is empty. */
    public void setErrorCount(int count) {
        errorLogButton.setText(Integer.toString(count));
        errorLogButton.setVisible(count > 0);
    }

    /** The error-log button takes the new theme's accent colour: its icon holds a colour. */
    @Override
    public void updateUI() {
        super.updateUI();
        if (errorLogButton != null) {
            errorLogButton.setIcon(errorLogIcon());
        }
    }

    private static FontIcon errorLogIcon() {
        return FontIcon.of(FontAwesomeSolid.INFO_CIRCLE, AppConstants.TOOLBAR_ICON_SIZE, ThemeUtils.accentColor());
    }
}
