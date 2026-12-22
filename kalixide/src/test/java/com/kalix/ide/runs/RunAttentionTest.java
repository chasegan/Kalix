package com.kalix.ide.runs;

import org.junit.jupiter.api.Test;

import java.time.Clock;
import java.util.List;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** A run wants attention while it is going, and after it ends until it is seen (ADR-0037 §7). */
class RunAttentionTest {

    private final FakeRunEngine engine = new FakeRunEngine();
    private final RunRegistry registry = new RunRegistry(engine, Runnable::run, Clock.systemUTC());
    private boolean runsInView;
    private final RunAttention attention = new RunAttention(registry, () -> runsInView);
    private int changes;

    RunAttentionTest() {
        attention.addChangeListener(() -> changes++);
    }

    private Run launch() {
        return registry.launch(new RunRequest(null, "[model]", null));
    }

    @Test
    void aRunWantsAttentionUntilItHasEndedAndBeenSeen() {
        Run run = launch();
        assertTrue(attention.wantsAttention(run));
        assertEquals(1, attention.goingCount());

        engine.events(run).done(List.of());
        assertTrue(attention.wantsAttention(run), "ended, not yet seen");
        assertEquals(0, attention.goingCount());

        attention.markSeen(run);
        assertFalse(attention.wantsAttention(run));
        assertTrue(attention.wantingAttention().isEmpty());
    }

    @Test
    void aRunThatIsStillGoingCannotBeSeenAway() {
        Run run = launch();
        attention.markAllSeen();
        attention.markSeen(run);

        assertTrue(attention.wantsAttention(run));
    }

    @Test
    void aRunThatEndsWhileTheRunsAreInViewHasBeenSeen() {
        Run run = launch();
        runsInView = true;
        engine.events(run).failed("it failed");

        assertFalse(attention.wantsAttention(run));
    }

    @Test
    void markAllSeenClearsEveryEndedRunAndLeavesThoseGoing() {
        Run done = launch();
        engine.events(done).done(List.of());
        Run failed = launch();
        engine.events(failed).failed("it failed");
        Run going = launch();
        assertEquals(List.of(going, failed, done), attention.wantingAttention());

        attention.markAllSeen();

        assertEquals(List.of(going), attention.wantingAttention());
    }

    @Test
    void aRunTheModellerStoppedIsNotNews() {
        Run run = launch();
        engine.events(run).running();
        engine.events(run).stopped();

        assertFalse(attention.wantsAttention(run));
    }

    @Test
    void listenersAreToldOfEveryChangeToARunAndToWhatIsSeen() {
        Run run = launch();
        assertEquals(1, changes);
        engine.events(run).progress(0.5);
        assertEquals(2, changes);
        engine.events(run).done(List.of());
        assertEquals(3, changes);
        attention.markSeen(run);
        assertEquals(4, changes);
        attention.markSeen(run);
        assertEquals(4, changes, "nothing changed the second time");
        registry.remove(run);
        assertEquals(5, changes);
    }
}
