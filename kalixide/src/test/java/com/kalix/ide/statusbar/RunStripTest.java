package com.kalix.ide.statusbar;

import com.kalix.ide.runs.FakeRunEngine;
import com.kalix.ide.runs.FakeRunPrompts;
import com.kalix.ide.runs.Run;
import com.kalix.ide.runs.RunActions;
import com.kalix.ide.runs.RunAttention;
import com.kalix.ide.runs.RunRegistry;
import com.kalix.ide.runs.RunRequest;
import com.kalix.ide.utils.StatusReporter;
import org.junit.jupiter.api.Test;

import java.time.Clock;
import java.util.ArrayList;
import java.util.List;

import static org.junit.jupiter.api.Assertions.assertEquals;

/** The strip holds a ring for each run that wants attention, oldest on the left. */
class RunStripTest {

    private final FakeRunEngine engine = new FakeRunEngine();
    private final RunRegistry registry = new RunRegistry(engine, Runnable::run, Clock.systemUTC());
    private final RunAttention attention = new RunAttention(registry, () -> false);
    private final RunActions actions =
        new RunActions(registry, StatusReporter.statusOnly(s -> { }), new FakeRunPrompts(), run -> { });
    private final RunStrip strip = new RunStrip(attention, actions, run -> "model.ini", Clock.systemUTC());

    private Run launch() {
        return registry.launch(new RunRequest(null, "[model]", null));
    }

    @Test
    void aRingAppearsAtLaunchAndLeavesOnceTheEndedRunIsSeen() {
        assertEquals(0, strip.getComponentCount());

        Run first = launch();
        Run second = launch();
        assertEquals(List.of(first, second), strip.shownRuns(), "oldest on the left");
        assertEquals(2, strip.getComponentCount());

        engine.events(first).done(List.of());
        assertEquals(List.of(first, second), strip.shownRuns(), "ended, not yet seen");

        attention.markAllSeen();
        assertEquals(List.of(second), strip.shownRuns());
        assertEquals(1, strip.getComponentCount());
    }

    @Test
    void aRemovedRunLosesItsRing() {
        Run run = launch();
        registry.remove(run);

        assertEquals(List.of(), strip.shownRuns());
    }

    @Test
    void endedRunsBeyondTheCapLoseTheirRingsOldestFirst() {
        List<Run> launched = new ArrayList<>();
        for (int i = 0; i < RunStrip.MAX_RINGS + 2; i++) {
            Run run = launch();
            engine.events(run).done(List.of());
            launched.add(run);
        }

        assertEquals(launched.subList(2, launched.size()), strip.shownRuns());
    }

    @Test
    void aRunThatIsGoingKeepsItsRingHoweverManyRunsEndAfterIt() {
        Run longRun = launch();
        List<Run> quick = new ArrayList<>();
        for (int i = 0; i < RunStrip.MAX_RINGS + 2; i++) {
            Run run = launch();
            engine.events(run).done(List.of());
            quick.add(run);
        }

        List<Run> shown = strip.shownRuns();
        assertEquals(RunStrip.MAX_RINGS, shown.size());
        assertEquals(longRun, shown.get(0), "the long run is still on the left");
        assertEquals(quick.subList(quick.size() - (RunStrip.MAX_RINGS - 1), quick.size()),
            shown.subList(1, shown.size()));
    }

    @Test
    void everyRunThatIsGoingHasARingEvenPastTheCap() {
        List<Run> launched = new ArrayList<>();
        for (int i = 0; i < RunStrip.MAX_RINGS + 2; i++) {
            launched.add(launch());
        }

        assertEquals(launched, strip.shownRuns());
    }
}
