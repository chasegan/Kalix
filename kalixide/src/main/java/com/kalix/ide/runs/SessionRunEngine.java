package com.kalix.ide.runs;

import com.kalix.ide.cli.KalixCliLocator;
import com.kalix.ide.cli.RunModelProgram;
import com.kalix.ide.cli.RunProgramListener;
import com.kalix.ide.cli.SessionManager;

import java.io.File;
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

    private final SessionManager sessionManager;
    private final Executor executor;
    private final Supplier<File> projectDirectory;

    private final Map<String, RunProgramListener> listeners = new ConcurrentHashMap<>();
    private final Map<String, RunModelProgram> programs = new ConcurrentHashMap<>();
    // Runs asked to stop, or disposed of, while their launch was still in flight. The
    // launch honours each as soon as there is something to stop or dispose of.
    private final Set<String> launching = ConcurrentHashMap.newKeySet();
    private final Set<String> stopBeforeLaunched = ConcurrentHashMap.newKeySet();
    private final Set<String> disposedBeforeLaunched = ConcurrentHashMap.newKeySet();

    /**
     * @param sessionManager   starts and ends the engine sessions
     * @param executor         runs each launch, which blocks until the engine is up
     * @param projectDirectory the open project folder, searched for a {@code kalix} binary
     */
    public SessionRunEngine(SessionManager sessionManager, Executor executor,
                            Supplier<File> projectDirectory) {
        this.sessionManager = sessionManager;
        this.executor = executor;
        this.projectDirectory = projectDirectory;
        sessionManager.addSessionEventListener(this::onSessionEvent);
    }

    @Override
    public void start(RunId id, String modelText, File workingDirectory, RunProgramListener events) {
        String uid = id.uid();
        listeners.put(uid, events);
        launching.add(uid);
        CompletableFuture.runAsync(() -> launch(uid, modelText, workingDirectory, events), executor);
    }

    private void launch(String uid, String modelText, File workingDirectory, RunProgramListener events) {
        try {
            File projectFolder = projectDirectory.get();
            Optional<KalixCliLocator.CliLocation> cli = KalixCliLocator.findKalixCliWithPreferences(
                workingDirectory != null ? workingDirectory.getAbsolutePath() : null,
                projectFolder != null ? projectFolder.getAbsolutePath() : null);
            if (cli.isEmpty()) {
                events.failed("Kalix was not found. Set its location in File > Preferences > Kalix.");
                return;
            }

            SessionManager.SessionConfig config = new SessionManager.SessionConfig();
            if (workingDirectory != null) {
                config.workingDirectory(workingDirectory.toPath());
            }
            sessionManager.startSession(uid, cli.get().getPath(), config).get();

            // No startup delay is needed: the program waits for the CLI's initial rdy
            // itself, and installProgram replays that signal if it already arrived.
            RunModelProgram program = new RunModelProgram(uid, sessionManager, events);
            program.start(modelText);
            programs.put(uid, program);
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
            launching.remove(uid);
            if (disposedBeforeLaunched.remove(uid)) {
                forget(uid);
                sessionManager.disposeSession(uid);
            } else if (stopBeforeLaunched.remove(uid)) {
                stop(new RunId(uid));
            }
        }
    }

    @Override
    public void stop(RunId id) {
        String uid = id.uid();
        RunModelProgram program = programs.get(uid);
        if (program != null) {
            program.requestStop();
        } else if (launching.contains(uid)) {
            stopBeforeLaunched.add(uid);
            // The launch may have finished between the two lines above.
            program = programs.get(uid);
            if (program != null && stopBeforeLaunched.remove(uid)) {
                program.requestStop();
            }
        }
    }

    @Override
    public CompletableFuture<Void> dispose(RunId id) {
        String uid = id.uid();
        if (launching.contains(uid)) {
            disposedBeforeLaunched.add(uid);
        }
        forget(uid);
        return sessionManager.disposeSession(uid);
    }

    private void forget(String uid) {
        listeners.remove(uid);
        programs.remove(uid);
        stopBeforeLaunched.remove(uid);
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
