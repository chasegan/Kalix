package com.kalix.ide.cli;

import com.kalix.ide.utils.StatusReporter;

import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.CompletableFuture;

/** A session manager whose sends succeed without a process, recording what was sent. */
final class StubSessionManager extends SessionManager {
    final List<String> sent = new ArrayList<>();
    int stopsSent;

    StubSessionManager() {
        super(new ProcessExecutor(), StatusReporter.of(s -> { }, s -> { }), null);
    }

    @Override
    public CompletableFuture<Void> sendCommand(String sessionKey, String command) {
        sent.add(command);
        return CompletableFuture.completedFuture(null);
    }

    @Override
    public CompletableFuture<Void> stopSession(String sessionKey, String reason) {
        stopsSent++;
        return CompletableFuture.completedFuture(null);
    }
}
