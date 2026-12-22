package com.kalix.ide.statusbar;

import org.junit.jupiter.api.Test;

import javax.swing.JButton;
import javax.swing.JLabel;
import javax.swing.SwingUtilities;
import java.awt.Component;
import java.awt.Container;
import java.awt.Rectangle;
import java.util.ArrayList;
import java.util.List;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

class StatusBarTest {

    private static <T extends Component> List<T> all(Container root, Class<T> type) {
        List<T> found = new ArrayList<>();
        for (Component child : root.getComponents()) {
            if (type.isInstance(child)) {
                found.add(type.cast(child));
            }
            if (child instanceof Container container) {
                found.addAll(all(container, type));
            }
        }
        return found;
    }

    @Test
    void theErrorButtonShowsTheCountAndHidesWhenTheLogIsEmpty() {
        int[] opened = {0};
        StatusBar bar = new StatusBar(() -> opened[0]++, () -> { });
        JButton button = all(bar, JButton.class).get(0);
        assertFalse(button.isVisible());

        bar.setErrorCount(3);
        assertTrue(button.isVisible());
        assertEquals("3", button.getText());
        button.doClick();
        assertEquals(1, opened[0]);

        bar.setErrorCount(0);
        assertFalse(button.isVisible());
    }

    @Test
    void theMessageIsShownAndTheRightHandComponentsAreHeld() throws Exception {
        JLabel ring = new JLabel("ring");
        StatusBar bar = new StatusBar(() -> { }, () -> { });
        bar.addToRight(ring);

        show(bar, "Started Run_1");

        List<JLabel> labels = all(bar, JLabel.class);
        assertTrue(labels.stream().anyMatch(label -> "Started Run_1".equals(label.getText())));
        assertTrue(labels.contains(ring));
    }

    @Test
    void aMessageTooLongForTheBarGivesWayToTheRightHandEnd() throws Exception {
        JLabel ring = new JLabel("ring");
        StatusBar bar = new StatusBar(() -> { }, () -> { });
        bar.addToRight(ring);
        String longMessage = "Run_3 failed: " + "a very long reason ".repeat(40);
        show(bar, longMessage);
        bar.setErrorCount(1);

        bar.setSize(500, 28);
        layOut(bar);

        Rectangle ringBounds = SwingUtilities.convertRectangle(ring.getParent(), ring.getBounds(), bar);
        assertTrue(ringBounds.width >= ring.getPreferredSize().width, "the ring has its full width");
        assertTrue(ringBounds.x + ringBounds.width <= bar.getWidth(), "and is inside the bar");

        JLabel message = all(bar, JLabel.class).stream()
            .filter(label -> longMessage.equals(label.getText())).findFirst().orElseThrow();
        Rectangle messageBounds = SwingUtilities.convertRectangle(message.getParent(), message.getBounds(), bar);
        assertTrue(messageBounds.x + messageBounds.width <= ringBounds.x, "the message stops short of it");
        String tooltip = message.getToolTipText();
        assertTrue(tooltip.contains(longMessage), "and is given in full by its tooltip");
        assertTrue(tooltip.startsWith("<html><div style='width:"), "which wraps a long message");
    }

    /** Sets the message from this thread, as the engine's threads do, and waits for it to show. */
    private static void show(StatusBar bar, String message) throws Exception {
        bar.setMessage(message);
        SwingUtilities.invokeAndWait(() -> { });
    }

    private static void layOut(Container container) {
        container.doLayout();
        for (Component child : container.getComponents()) {
            if (child instanceof Container inner) {
                layOut(inner);
            }
        }
    }
}
