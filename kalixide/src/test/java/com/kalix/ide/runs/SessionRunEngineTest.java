package com.kalix.ide.runs;

import com.kalix.ide.cli.RecordingRunListener;
import com.kalix.ide.cli.StubSessionManager;
import org.junit.jupiter.api.Test;

import java.nio.file.Path;
import java.util.List;
import java.util.Optional;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.TimeUnit;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * A stop or a dispose that arrives while a run's engine is still starting is honoured
 * once there is something to stop or dispose of. The launch runs on its own thread and is
 * held at "the session has started" until the test lets it go.
 */
class SessionRunEngineTest {

    private final StubSessionManager sessions = new StubSessionManager();
    private final RecordingRunListener events = new RecordingRunListener();
    private final ExecutorService launcher = Executors.newSingleThreadExecutor();
    private final SessionRunEngine engine =
        new SessionRunEngine(sessions, launcher, workingDirectory -> Optional.of(Path.of("kalix")));
    private final RunId id = TestRunIds.of(1);

    /** Lets every launch submitted so far run to its end. */
    private void finishLaunch() throws Exception {
        launcher.shutdown();
        assertTrue(launcher.awaitTermination(10, TimeUnit.SECONDS));
    }

    @Test
    void aRunIsStartedUnderItsIdAndDriven() throws Exception {
        engine.start(id, "[model]", null, events);
        finishLaunch();

        assertEquals(List.of(id.uid()), sessions.startedSessions);
        assertEquals(1, sessions.installed.size());
        assertEquals(List.of("loading"), events.reports);
        assertEquals(1, sessions.sent.size(), "the model was sent");
    }

    @Test
    void aStopWhileTheEngineIsStartingMeansTheModelIsNeverSent() throws Exception {
        sessions.sessionStarted = new CompletableFuture<>();
        engine.start(id, "[model]", null, events);
        engine.stop(id);
        sessions.sessionStarted.complete(null);
        finishLaunch();

        assertEquals(List.of("stopped"), events.reports);
        assertTrue(sessions.sent.isEmpty());
    }

    @Test
    void aStopAfterTheLaunchReachesTheProgram() throws Exception {
        engine.start(id, "[model]", null, events);
        finishLaunch();
        engine.stop(id);

        // The model is loading, which cannot be interrupted: the stop is kept, not sent.
        assertEquals(0, sessions.stopsSent);
        assertEquals(List.of("loading"), events.reports);
    }

    @Test
    void aDisposeWhileTheEngineIsStartingEndsTheSessionOnceItExists() throws Exception {
        sessions.sessionStarted = new CompletableFuture<>();
        engine.start(id, "[model]", null, events);
        engine.dispose(id);
        assertEquals(List.of(id.uid()), sessions.disposedSessions, "asked for at once");

        sessions.sessionStarted.complete(null);
        finishLaunch();

        assertEquals(List.of(id.uid(), id.uid()), sessions.disposedSessions,
            "and again once the session it could not find then had started");
    }

    @Test
    void aLaunchThatFailsIsReportedAndItsSessionDisposedOf() throws Exception {
        sessions.sessionStarted = CompletableFuture.failedFuture(new IllegalStateException("no such file"));
        engine.start(id, "[model]", null, events);
        finishLaunch();

        assertEquals(List.of("failed The engine failed to start: no such file"), events.reports);
        assertEquals(List.of(id.uid()), sessions.disposedSessions);
    }

    @Test
    void anEngineThatIsNotFoundIsAFailedRun() throws Exception {
        SessionRunEngine noEngine = new SessionRunEngine(sessions, launcher, workingDirectory -> Optional.empty());
        noEngine.start(id, "[model]", null, events);
        finishLaunch();

        assertEquals(1, events.reports.size());
        assertTrue(events.reports.get(0).startsWith("failed Kalix was not found"), events.reports.get(0));
        assertTrue(sessions.startedSessions.isEmpty());
    }
}
