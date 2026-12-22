package com.kalix.ide.runs;

import org.junit.jupiter.api.Test;

import java.time.Clock;
import java.time.Instant;
import java.time.ZoneOffset;
import java.util.ArrayList;
import java.util.List;
import java.util.Optional;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotEquals;
import static org.junit.jupiter.api.Assertions.assertSame;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * The registry owns runs from launch to removal (ADR-0037). Engine reports are applied
 * directly here: the test stands in for the event dispatch thread.
 */
class RunRegistryTest {

    private final FakeRunEngine engine = new FakeRunEngine();
    private final RunRegistry registry =
        new RunRegistry(engine, Runnable::run, Clock.fixed(Instant.EPOCH, ZoneOffset.UTC));
    private final List<String> events = new ArrayList<>();

    RunRegistryTest() {
        registry.addListener(new RunListener() {
            @Override
            public void runAdded(Run run) {
                events.add("added " + run.name());
            }

            @Override
            public void runChanged(Run run, RunState previous) {
                events.add(run.name() + " " + previous + "->" + run.state());
            }

            @Override
            public void runRenamed(Run run) {
                events.add("renamed " + run.name());
            }

            @Override
            public void runRemoved(Run run) {
                events.add("removed " + run.name());
            }
        });
    }

    private Run launch() {
        return registry.launch(new RunRequest(null, "[model]", null));
    }

    private Run launchAndFinish() {
        Run run = launch();
        engine.events(run).done(List.of("node.a.ds_1"));
        return run;
    }

    @Test
    void aRunExistsNamedAndIdentifiedBeforeItsEngineAnswers() {
        Run first = launch();
        Run second = launch();

        assertEquals("Run_1", first.name());
        assertEquals("Run_2", second.name());
        assertNotEquals(first.id(), second.id());
        assertEquals(RunState.LAUNCHING, first.state());
        assertEquals(List.of(first.id(), second.id()), engine.started);
        assertEquals(List.of(second, first), registry.runs(), "newest first");
        assertEquals(List.of("added Run_1", "added Run_2"), events);
    }

    @Test
    void engineReportsMoveTheRunThroughItsStates() {
        Run run = launch();
        events.clear();

        engine.events(run).loading();
        engine.events(run).running();
        engine.events(run).progress(0.5);
        assertEquals(0.5, run.progress());
        engine.events(run).done(List.of("node.a.ds_1"));

        assertEquals(RunState.DONE, run.state());
        assertEquals(1.0, run.progress());
        assertEquals(List.of("node.a.ds_1"), run.outputs());
        assertEquals(Instant.EPOCH, run.endedAt());
        assertEquals(List.of("Run_1 LAUNCHING->LOADING", "Run_1 LOADING->RUNNING",
            "Run_1 RUNNING->RUNNING", "Run_1 RUNNING->DONE"), events);
    }

    @Test
    void aFailedLaunchIsAFailedRun() {
        Run run = launch();
        engine.events(run).failed("Kalix was not found.");

        assertEquals(RunState.FAILED, run.state());
        assertEquals("Kalix was not found.", run.failure());
        assertEquals(List.of(run), registry.runs());
    }

    @Test
    void theFirstEndingIsKept() {
        Run run = launch();
        engine.events(run).running();
        engine.events(run).stopped();
        events.clear();

        // The engine exits later, and a late report says so.
        engine.events(run).failed("The engine exited before the run finished");
        engine.events(run).progress(0.9);

        assertEquals(RunState.STOPPED, run.state());
        assertTrue(events.isEmpty());
    }

    @Test
    void lastIsTheDoneRunLaunchedMostRecently() {
        assertEquals(Optional.empty(), registry.lastDone());

        Run slow = launch();
        Run quick = launch();
        engine.events(quick).done(List.of());
        assertSame(quick, registry.lastDone().orElseThrow());

        // The older run finishes later and does not take Last back.
        engine.events(slow).done(List.of());
        assertSame(quick, registry.lastDone().orElseThrow());

        registry.remove(quick);
        assertSame(slow, registry.lastDone().orElseThrow(), "Last heals to the survivor");
    }

    @Test
    void aStoppedOrFailedRunIsNeverLast() {
        Run done = launchAndFinish();
        Run stopped = launch();
        engine.events(stopped).stopped();
        Run failed = launch();
        engine.events(failed).failed("it failed");

        assertSame(done, registry.lastDone().orElseThrow());
    }

    @Test
    void stopReachesTheEngineOnlyForARunThatHasNotEnded() {
        Run running = launch();
        Run done = launchAndFinish();

        registry.stop(running);
        registry.stop(done);

        assertEquals(List.of(running.id()), engine.stopped);
    }

    @Test
    void removeWorksInAnyStateAndDropsLaterReports() {
        Run run = launch();
        engine.events(run).running();
        events.clear();

        registry.remove(run);
        engine.events(run).failed("The engine exited before the run finished");
        registry.remove(run);

        assertEquals(List.of("removed Run_1"), events);
        assertEquals(List.of(run.id()), engine.disposed, "disposed of once");
        assertTrue(registry.runs().isEmpty());
        assertEquals(Optional.empty(), registry.find(run.id()));
    }

    @Test
    void renameKeepsTheIdAndRefusesTakenEmptyAndReservedNames() {
        Run first = launch();
        Run second = launch();
        RunId id = first.id();
        events.clear();

        assertEquals(Optional.empty(), registry.rename(first, " baseline "));
        assertEquals("baseline", first.name());
        assertEquals(id, first.id());
        assertEquals(List.of("renamed baseline"), events);

        assertTrue(registry.rename(second, "baseline").isPresent());
        assertTrue(registry.rename(second, "  ").isPresent());
        assertTrue(registry.rename(second, "Last").isPresent());
        assertEquals("Run_2", second.name());
        assertEquals(Optional.empty(), registry.rename(second, "Run_2"), "its own name is no change");
        assertEquals(List.of("renamed baseline"), events);
    }

    @Test
    void aDefaultNameSkipsOneAModellerHasTaken() {
        Run first = launch();
        registry.rename(first, "Run_2");

        assertEquals("Run_3", launch().name());
    }
}
