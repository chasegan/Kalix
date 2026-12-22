package com.kalix.ide.statusbar;

import com.kalix.ide.runs.FakeRunEngine;
import com.kalix.ide.runs.FakeRunPrompts;
import com.kalix.ide.runs.Run;
import com.kalix.ide.runs.RunActions;
import com.kalix.ide.runs.RunRegistry;
import com.kalix.ide.runs.RunRequest;
import com.kalix.ide.utils.StatusReporter;
import org.junit.jupiter.api.Test;

import java.time.Clock;
import java.util.ArrayList;
import java.util.List;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotSame;
import static org.junit.jupiter.api.Assertions.assertSame;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** The run list's rows follow the registry, and keep their buttons while a run only progresses. */
class RunListPanelTest {

    private final FakeRunEngine engine = new FakeRunEngine();
    private final RunRegistry registry = new RunRegistry(engine, Runnable::run, Clock.systemUTC());
    private final RunActions actions =
        new RunActions(registry, StatusReporter.statusOnly(s -> { }), new FakeRunPrompts(), run -> { });
    private final List<Run> revealed = new ArrayList<>();
    private final List<Run> removed = new ArrayList<>();
    private final RunListPanel panel = new RunListPanel(registry, actions, run -> "model.ini",
        Clock.systemUTC(), revealed::add, removed::add);

    private Run launch() {
        Run run = registry.launch(new RunRequest(null, "[model]", null));
        panel.refresh();
        return run;
    }

    @Test
    void theRowsAreEveryRunNewestFirst() {
        assertTrue(panel.shownRuns().isEmpty());
        assertEquals(1, panel.getComponentCount(), "the No runs line");

        Run first = launch();
        Run second = launch();

        assertEquals(List.of(second, first), panel.shownRuns());
        assertEquals(2, panel.rows().size());
    }

    @Test
    void aRunThatOnlyProgressesKeepsItsRowAndItsButtons() {
        Run run = launch();
        RunListPanel.Row row = panel.rows().get(0);
        engine.events(run).running();
        engine.events(run).progress(0.25);

        assertFalse(panel.refresh(), "no row was added or removed");

        assertSame(row, panel.rows().get(0), "a press on its button is not lost to a rebuild");
        assertTrue(row.summaryText().contains("Running 25%"), row.summaryText());
        assertTrue(row.stop.isEnabled());
    }

    @Test
    void stopIsGreyedOnceTheRunHasEnded() {
        Run run = launch();
        engine.events(run).done(List.of());
        panel.refresh();

        assertFalse(panel.rows().get(0).stop.isEnabled());
        assertTrue(panel.rows().get(0).remove.isEnabled());
    }

    @Test
    void theButtonsActOnTheirOwnRun() {
        Run first = launch();
        Run second = launch();

        panel.rows().get(1).stop.doClick();
        panel.rows().get(0).remove.doClick();

        assertEquals(List.of(first.id()), engine.stopped);
        assertEquals(List.of(second), removed);
    }

    @Test
    void aRemovedRunLosesItsRow() {
        Run first = launch();
        Run second = launch();
        RunListPanel.Row kept = panel.rows().get(1);
        registry.remove(second);

        assertTrue(panel.refresh());

        assertEquals(List.of(first), panel.shownRuns());
        assertNotSame(kept, panel.rows().get(0), "the rows were made again");
    }
}
