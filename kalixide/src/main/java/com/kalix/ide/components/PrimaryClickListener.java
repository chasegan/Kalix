package com.kalix.ide.components;

import javax.swing.SwingUtilities;
import java.awt.event.MouseAdapter;
import java.awt.event.MouseEvent;
import java.util.function.Consumer;

/**
 * Runs an action on a plain click of the primary button, and not on the gesture that
 * opens a context menu. On macOS a Ctrl+click is both: it is the primary button and it is
 * the popup trigger. {@link MouseEvent#isPopupTrigger()} is true only on the press or the
 * release, never on the click, so the gesture is remembered from those.
 *
 * <p>The partner of {@link PopupTriggerListener} for a component that has both a click
 * action and a context menu.</p>
 */
public final class PrimaryClickListener extends MouseAdapter {

    private final Consumer<MouseEvent> onClick;
    private boolean popupGesture;

    public PrimaryClickListener(Consumer<MouseEvent> onClick) {
        this.onClick = onClick;
    }

    @Override
    public void mousePressed(MouseEvent e) {
        popupGesture = e.isPopupTrigger();
    }

    @Override
    public void mouseReleased(MouseEvent e) {
        popupGesture |= e.isPopupTrigger();
    }

    @Override
    public void mouseClicked(MouseEvent e) {
        if (SwingUtilities.isLeftMouseButton(e) && !popupGesture) {
            onClick.accept(e);
        }
    }
}
