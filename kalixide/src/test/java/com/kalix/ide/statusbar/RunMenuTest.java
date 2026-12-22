package com.kalix.ide.statusbar;

import com.kalix.ide.runs.FakeRunEngine;
import com.kalix.ide.runs.Run;
import com.kalix.ide.runs.RunActions;
import com.kalix.ide.runs.RunRegistry;
import com.kalix.ide.runs.RunRequest;
import com.kalix.ide.utils.StatusReporter;
import org.junit.jupiter.api.Test;

import javax.swing.JMenuItem;
import javax.swing.JPopupMenu;
import java.awt.Component;
import java.time.Clock;
import java.util.ArrayList;
import java.util.List;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** A ring's menu offers the same three items for every run, greyed where they do not apply. */
class RunMenuTest {

    private final FakeRunEngine engine = new FakeRunEngine();
    private final RunRegistry registry = new RunRegistry(engine, Runnable::run, Clock.systemUTC());
    private final RunActions actions =
        new RunActions(registry, StatusReporter.statusOnly(s -> { }), run -> { });

    private Run launch() {
        return registry.launch(new RunRequest(null, "[model]", null));
    }

    private List<JMenuItem> items(Run run) {
        JPopupMenu menu = RunMenu.forRun(run, actions, null);
        List<JMenuItem> items = new ArrayList<>();
        for (Component component : menu.getComponents()) {
            if (component instanceof JMenuItem item) {
                items.add(item);
            }
        }
        return items;
    }

    private static JMenuItem named(List<JMenuItem> items, String text) {
        return items.stream().filter(item -> text.equals(item.getText())).findFirst().orElseThrow();
    }

    @Test
    void aRunThatIsGoingCanBeStoppedAndHasNoErrorToCopy() {
        Run run = launch();
        List<JMenuItem> items = items(run);

        assertEquals(List.of("Copy error message", "Stop", "Remove"),
            items.stream().map(JMenuItem::getText).toList(), "Remove is last");
        assertFalse(named(items, "Copy error message").isEnabled());
        assertTrue(named(items, "Stop").isEnabled());

        named(items, "Stop").doClick();
        assertEquals(List.of(run.id()), engine.stopped);
    }

    @Test
    void aFailedRunHasAnErrorToCopyAndCannotBeStopped() {
        Run run = launch();
        engine.events(run).failed("The model failed to load");
        List<JMenuItem> items = items(run);

        assertTrue(named(items, "Copy error message").isEnabled());
        assertFalse(named(items, "Stop").isEnabled());
        assertTrue(named(items, "Remove").isEnabled());
    }

    @Test
    void aDoneRunHasNeither() {
        Run run = launch();
        engine.events(run).done(List.of());
        List<JMenuItem> items = items(run);

        assertFalse(named(items, "Copy error message").isEnabled());
        assertFalse(named(items, "Stop").isEnabled());
    }
}
