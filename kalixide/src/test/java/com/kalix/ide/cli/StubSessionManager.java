package com.kalix.ide.cli;

import com.kalix.ide.utils.StatusReporter;

import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.CompletableFuture;

/**
 * A session manager with no engine processes. Sends succeed and are recorded. A test
 * decides when a session has started by completing {@link #sessionStarted}, and an
 * installed program is told at once that its session is ready.
 */
public final class StubSessionManager extends SessionManager {
    public final List<String> sent = new ArrayList<>();
    public final List<String> startedSessions = new ArrayList<>();
    public final List<String> disposedSessions = new ArrayList<>();
    public final List<AbstractSessionProgram> installed = new ArrayList<>();
    public int stopsSent;
    /** Completes when a test lets the session start; already complete unless a test replaces it. */
    public CompletableFuture<Void> sessionStarted = CompletableFuture.completedFuture(null);

    public StubSessionManager() {
        super(new ProcessExecutor(), StatusReporter.of(s -> { }, s -> { }), null);
    }

    @Override
    public synchronized CompletableFuture<Void> sendCommand(String sessionKey, String command) {
        sent.add(command);
        return CompletableFuture.completedFuture(null);
    }

    @Override
    public synchronized CompletableFuture<Void> stopSession(String sessionKey, String reason) {
        stopsSent++;
        return CompletableFuture.completedFuture(null);
    }

    @Override
    public synchronized CompletableFuture<String> startSession(String sessionKey, Path cliPath, SessionConfig config) {
        startedSessions.add(sessionKey);
        return sessionStarted.thenApply(ignored -> sessionKey);
    }

    @Override
    public synchronized void installProgram(String sessionKey, AbstractSessionProgram program) {
        installed.add(program);
        program.onSessionReady();
    }

    @Override
    public synchronized CompletableFuture<Void> disposeSession(String sessionKey) {
        disposedSessions.add(sessionKey);
        return CompletableFuture.completedFuture(null);
    }
}
