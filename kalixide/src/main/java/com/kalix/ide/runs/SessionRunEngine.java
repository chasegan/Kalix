package com.kalix.ide.runs;

import com.kalix.ide.cli.KalixCliLocator;
import com.kalix.ide.cli.RunModelProgram;
import com.kalix.ide.cli.RunProgramListener;
import com.kalix.ide.cli.SessionManager;

import java.io.File;
import java.nio.file.Path;
import java.util.HashMap;
import java.util.HashSet;
import java.util.Map;
import java.util.Optional;
import java.util.Set;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.ExecutionException;
import java.util.concurrent.Executor;
import java.util.function.Supplier;

/**
 * Runs models on engine sessions: one {@code kalix} process for each run, started under
 * the run's id as its uid and driven by a {@link RunModelProgram} (ADR-0037 §2 and §3).
 *
 * <p>Thread-safe. {@link #start} returns at once and launches on the executor; reports
 * reach the run's listener from the launching thread and from the session's reader
 * threads.</p>
 */
public final class SessionRunEngine implements RunEngine {

    /** Finds the {@code kalix} binary for a run in the given working directory. */
    interface EngineLocator {
        Optional<Path> locate(File workingDirectory);
    }

    private final SessionManager sessionManager;
    private final Executor executor;
    private final EngineLocator engineLocator;

    private final Map<String, RunProgramListener> listeners = new ConcurrentHashMap<>();

    // A launch runs on its own thread while stop and dispose arrive from the event
    // dispatch thread. These four are read and written together, so one lock guards
    // them: a stop or a dispose either finds the program, or is left for the launch to
    // honour, and cannot fall between the two.
    private final Object lock = new Object();
    private final Map<String, RunModelProgram> programs = new HashMap<>();
    private final Set<String> launching = new HashSet<>();
    private final Set<String> stopWanted = new HashSet<>();
    private final Set<String> disposedWhileLaunching = new HashSet<>();

    /**
     * @param sessionManager   starts and ends the engine sessions
     * @param executor         runs each launch, which blocks until the engine is up
     * @param projectDirectory the open project folder, searched for a {@code kalix} binary
     */
    public SessionRunEngine(SessionManager sessionManager, Executor executor,
                            Supplier<File> projectDirectory) {
        this(sessionManager, executor, workingDirectory -> {
            File projectFolder = projectDirectory.get();
            return KalixCliLocator.findKalixCliWithPreferences(
                    workingDirectory != null ? workingDirectory.getAbsolutePath() : null,
                    projectFolder != null ? projectFolder.getAbsolutePath() : null)
                .map(KalixCliLocator.CliLocation::getPath);
        });
    }

    SessionRunEngine(SessionManager sessionManager, Executor executor, EngineLocator engineLocator) {
        this.sessionManager = sessionManager;
        this.executor = executor;
        this.engineLocator = engineLocator;
        sessionManager.addSessionEventListener(this::onSessionEvent);
    }

    @Override
    public void start(RunId id, String modelText, File workingDirectory, RunProgramListener events) {
        String uid = id.uid();
        listeners.put(uid, events);
        synchronized (lock) {
            launching.add(uid);
        }
        CompletableFuture.runAsync(() -> launch(uid, modelText, workingDirectory, events), executor);
    }

    private void launch(String uid, String modelText, File workingDirectory, RunProgramListener events) {
        try {
            Optional<Path> engine = engineLocator.locate(workingDirectory);
            if (engine.isEmpty()) {
                events.failed("Kalix was not found. Set its location in File > Preferences > Kalix.");
                return;
            }

            SessionManager.SessionConfig config = new SessionManager.SessionConfig();
            if (workingDirectory != null) {
                config.workingDirectory(workingDirectory.toPath());
            }
            sessionManager.startSession(uid, engine.get(), config).get();

            // No startup delay is needed: the program waits for the CLI's initial rdy
            // itself, and installProgram replays that signal if it already arrived.
            RunModelProgram program = new RunModelProgram(uid, sessionManager, events);
            program.start(modelText);
            boolean stopNow;
            synchronized (lock) {
                programs.put(uid, program);
                stopNow = stopWanted.remove(uid);
            }
            if (stopNow) {
                // Kept by the program, which then never sends the model.
                program.requestStop();
            }
            sessionManager.installProgram(uid, program);
        } catch (Exception e) {
            // ExecutionException's own message is its cause's class name; the cause says why
            Throwable why = e instanceof ExecutionException && e.getCause() != null ? e.getCause() : e;
            if (e instanceof InterruptedException) {
                Thread.currentThread().interrupt();
            }
            // Reported before the session is disposed of, so this is the reason kept.
            events.failed("The engine failed to start: " + why.getMessage());
            sessionManager.disposeSession(uid);
        } finally {
            boolean disposed;
            synchronized (lock) {
                launching.remove(uid);
                stopWanted.remove(uid);
                disposed = disposedWhileLaunching.remove(uid);
                if (disposed) {
                    programs.remove(uid);
                }
            }
            if (disposed) {
                // The session did not exist when dispose asked for it to be ended.
                sessionManager.disposeSession(uid);
            }
        }
    }

    @Override
    public void stop(RunId id) {
        String uid = id.uid();
        RunModelProgram program;
        synchronized (lock) {
            program = programs.get(uid);
            if (program == null) {
                if (launching.contains(uid)) {
                    stopWanted.add(uid);
                }
                return;
            }
        }
        program.requestStop();
    }

    @Override
    public CompletableFuture<Void> dispose(RunId id) {
        String uid = id.uid();
        listeners.remove(uid);
        synchronized (lock) {
            if (launching.contains(uid)) {
                disposedWhileLaunching.add(uid);
            }
            programs.remove(uid);
            stopWanted.remove(uid);
        }
        return sessionManager.disposeSession(uid);
    }

    /**
     * An engine that exits ends its run. The run's listener drops the report if the run
     * had already ended, so a session ended after its run is done changes nothing.
     */
    private void onSessionEvent(SessionManager.SessionEvent event) {
        SessionManager.SessionState state = event.getNewState();
        if (state != SessionManager.SessionState.ERROR && state != SessionManager.SessionState.TERMINATED) {
            return;
        }
        RunProgramListener events = listeners.get(event.getSessionKey());
        if (events != null) {
            String detail = state == SessionManager.SessionState.ERROR && event.getMessage() != null
                ? ": " + event.getMessage() : "";
            events.failed("The engine exited before the run finished" + detail);
        }
    }
}
