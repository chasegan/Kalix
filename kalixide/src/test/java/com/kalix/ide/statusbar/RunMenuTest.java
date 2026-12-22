package com.kalix.ide.statusbar;

import com.kalix.ide.runs.FakeRunEngine;
import com.kalix.ide.runs.FakeRunPrompts;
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
        new RunActions(registry, StatusReporter.statusOnly(s -> { }), new FakeRunPrompts(), run -> { });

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

    private List<String> labels(Run run) {
        return items(run).stream().map(JMenuItem::getText).toList();
    }

    @Test
    void aRunThatIsGoingCanBeStoppedAndRemoved() {
        Run run = launch();

        assertEquals(List.of("Stop", "Remove"), labels(run), "Remove is last, and no error to copy");

        named(items(run), "Stop").doClick();
        assertEquals(List.of(run.id()), engine.stopped);
    }

    @Test
    void aFailedRunHasItsErrorToCopyAndNoStop() {
        Run run = launch();
        engine.events(run).failed("The model failed to load");

        assertEquals(List.of("Copy error message", "Remove"), labels(run));
    }

    @Test
    void aDoneRunCanOnlyBeRemoved() {
        Run run = launch();
        engine.events(run).done(List.of());

        assertEquals(List.of("Remove"), labels(run));
    }

    @Test
    void removeIsAloneInTheLastBlock() {
        Run run = launch();
        JPopupMenu menu = RunMenu.forRun(run, actions, null);
        Component[] components = menu.getComponents();

        assertTrue(components[components.length - 2] instanceof JPopupMenu.Separator);
        assertEquals("Remove", ((JMenuItem) components[components.length - 1]).getText());
        assertFalse(components[0] instanceof JPopupMenu.Separator, "no block is empty");
    }
}
