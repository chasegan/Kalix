package com.kalix.ide.runs;

import com.kalix.ide.utils.StatusReporter;
import org.junit.jupiter.api.Test;

import java.time.Clock;
import java.util.ArrayList;
import java.util.List;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** How a run ends is said once, and only a failure is logged as an error. */
class RunStatusMessagesTest {

    private final FakeRunEngine engine = new FakeRunEngine();
    private final RunRegistry registry = new RunRegistry(engine, Runnable::run, Clock.systemUTC());
    private final List<String> status = new ArrayList<>();
    private final List<String> errors = new ArrayList<>();

    RunStatusMessagesTest() {
        registry.addListener(new RunStatusMessages(StatusReporter.of(status::add, errors::add)));
    }

    private Run launch() {
        return registry.launch(new RunRequest(null, "[model]", null));
    }

    @Test
    void aRunThatFinishesOrIsStoppedIsAStatusMessage() {
        Run done = launch();
        engine.events(done).running();
        engine.events(done).progress(0.5);
        engine.events(done).done(List.of());
        Run stopped = launch();
        engine.events(stopped).stopped();

        assertEquals(List.of("Run_1 finished", "Run_2 stopped"), status);
        assertTrue(errors.isEmpty());
    }

    @Test
    void aRunThatFailsIsLoggedAsAnErrorWithItsReasonOnce() {
        Run run = launch();
        engine.events(run).failed("The model failed to load: no such node");
        engine.events(run).failed("The engine exited before the run finished");

        assertEquals(List.of("Run_1 failed: The model failed to load: no such node"), errors);
        assertTrue(status.isEmpty());
    }
}
