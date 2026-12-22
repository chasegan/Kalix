package com.kalix.ide.runs;

import com.kalix.ide.utils.StatusReporter;
import org.junit.jupiter.api.Test;

import java.time.Clock;
import java.util.ArrayList;
import java.util.List;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** Stop, remove, copy and reveal, as every view of a run does them. */
class RunActionsTest {

    private final FakeRunEngine engine = new FakeRunEngine();
    private final RunRegistry registry = new RunRegistry(engine, Runnable::run, Clock.systemUTC());
    private final FakeRunPrompts prompts = new FakeRunPrompts();
    private final List<String> status = new ArrayList<>();
    private final List<Run> revealed = new ArrayList<>();
    private final RunActions actions =
        new RunActions(registry, StatusReporter.statusOnly(status::add), prompts, revealed::add);

    private Run launch() {
        return registry.launch(new RunRequest(null, "[model]", null));
    }

    @Test
    void removeAsksFirstAndSaysWhatIsLost() {
        Run run = launch();
        engine.events(run).done(List.of());

        actions.remove(null, run);

        assertEquals(List.of("Remove Run_1?\n\nIts results are discarded and its engine is closed."),
            prompts.asked);
        assertTrue(registry.runs().isEmpty());
        assertEquals(List.of(run.id()), engine.disposed);
        assertEquals(List.of("Removed run: Run_1"), status);
    }

    @Test
    void removingARunThatIsGoingSaysItWillBeStopped() {
        Run run = launch();

        actions.remove(null, run);

        assertTrue(prompts.asked.get(0).startsWith("Stop and remove Run_1?"), prompts.asked.get(0));
        assertEquals(List.of("Stopped and removed run: Run_1"), status);
    }

    @Test
    void aRunIsKeptWhenTheModellerSaysNo() {
        Run run = launch();
        prompts.agree = false;

        actions.remove(null, run);

        assertEquals(List.of(run), registry.runs());
        assertTrue(engine.disposed.isEmpty());
        assertTrue(status.isEmpty());
    }

    @Test
    void removeAllDoesNotAskAgain() {
        Run first = launch();
        Run second = launch();

        actions.removeAll(null, List.of(first, second));

        assertTrue(prompts.asked.isEmpty(), "the caller confirmed");
        assertTrue(registry.runs().isEmpty());
        assertEquals(List.of("Removed 2 runs"), status);
    }

    @Test
    void onlyARunThatIsGoingCanBeStopped() {
        Run going = launch();
        Run done = launch();
        engine.events(done).done(List.of());

        assertTrue(actions.canStop(going));
        assertFalse(actions.canStop(done));
        actions.stop(going);
        assertEquals(List.of(going.id()), engine.stopped);
    }

    @Test
    void onlyAFailedRunHasAnErrorToCopy() {
        Run failed = launch();
        engine.events(failed).failed("The model failed to load: no such node");
        Run going = launch();

        assertFalse(actions.canCopyFailure(going));
        actions.copyFailure(going);
        assertTrue(prompts.copied.isEmpty());

        assertTrue(actions.canCopyFailure(failed));
        actions.copyFailure(failed);
        assertEquals(List.of("The model failed to load: no such node"), prompts.copied);
        assertEquals(List.of("Copied the error message of Run_1"), status);
    }

    @Test
    void revealGoesToTheRun() {
        Run run = launch();

        actions.reveal(run);

        assertEquals(List.of(run), revealed);
    }
}
