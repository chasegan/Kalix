package com.kalix.ide.components;

import org.junit.jupiter.api.Test;

import javax.swing.JLabel;
import java.awt.event.InputEvent;
import java.awt.event.MouseEvent;

import static org.junit.jupiter.api.Assertions.assertEquals;

/** A click that was the context-menu gesture is not a click on the component. */
class PrimaryClickListenerTest {

    private final JLabel source = new JLabel();
    private int clicks;
    private final PrimaryClickListener listener = new PrimaryClickListener(e -> clicks++);

    private MouseEvent event(int id, int button, boolean popupTrigger) {
        int mask = button == MouseEvent.BUTTON1 ? InputEvent.BUTTON1_DOWN_MASK : InputEvent.BUTTON3_DOWN_MASK;
        return new MouseEvent(source, id, 0L, mask, 5, 5, 1, popupTrigger, button);
    }

    private void gesture(int button, boolean triggerOnPress, boolean triggerOnRelease) {
        listener.mousePressed(event(MouseEvent.MOUSE_PRESSED, button, triggerOnPress));
        listener.mouseReleased(event(MouseEvent.MOUSE_RELEASED, button, triggerOnRelease));
        // A click event never carries the popup trigger.
        listener.mouseClicked(event(MouseEvent.MOUSE_CLICKED, button, false));
    }

    @Test
    void aPlainClickOfThePrimaryButtonActs() {
        gesture(MouseEvent.BUTTON1, false, false);

        assertEquals(1, clicks);
    }

    @Test
    void aCtrlClickOnMacOsIsThePrimaryButtonAndThePopupTriggerAndDoesNotAct() {
        gesture(MouseEvent.BUTTON1, true, false);

        assertEquals(0, clicks);
    }

    @Test
    void aPopupTriggerOnReleaseAsOnWindowsDoesNotAct() {
        gesture(MouseEvent.BUTTON1, false, true);

        assertEquals(0, clicks);
    }

    @Test
    void theSecondaryButtonDoesNotAct() {
        gesture(MouseEvent.BUTTON3, false, true);

        assertEquals(0, clicks);
    }

    @Test
    void aPlainClickAfterAPopupGestureActsAgain() {
        gesture(MouseEvent.BUTTON1, true, false);
        gesture(MouseEvent.BUTTON1, false, false);

        assertEquals(1, clicks);
    }
}
