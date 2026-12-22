package com.kalix.ide.statusbar;

import org.junit.jupiter.api.Test;

import javax.swing.JButton;
import javax.swing.JLabel;
import java.awt.Component;
import java.awt.Container;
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
    void theMessageIsShownAndTheRightHandComponentsAreHeld() {
        JLabel ring = new JLabel("ring");
        StatusBar bar = new StatusBar(() -> { }, () -> { }, ring);

        bar.setMessage("Started Run_1");

        List<JLabel> labels = all(bar, JLabel.class);
        assertTrue(labels.stream().anyMatch(label -> "Started Run_1".equals(label.getText())));
        assertTrue(labels.contains(ring));
    }
}
