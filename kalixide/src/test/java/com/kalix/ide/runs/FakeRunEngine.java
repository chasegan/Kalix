package com.kalix.ide.runs;

import com.kalix.ide.cli.RunProgramListener;

import java.io.File;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.CompletableFuture;

/** An engine that starts nothing: a test plays the engine's part through {@link #events}. */
final class FakeRunEngine implements RunEngine {

    final List<RunId> started = new ArrayList<>();
    final List<RunId> stopped = new ArrayList<>();
    final List<RunId> disposed = new ArrayList<>();
    private final Map<RunId, RunProgramListener> listeners = new HashMap<>();

    @Override
    public void start(RunId id, String modelText, File workingDirectory, RunProgramListener events) {
        started.add(id);
        listeners.put(id, events);
    }

    @Override
    public void stop(RunId id) {
        stopped.add(id);
    }

    @Override
    public CompletableFuture<Void> dispose(RunId id) {
        disposed.add(id);
        return CompletableFuture.completedFuture(null);
    }

    /** What the registry gave the engine to report {@code run}'s progress to. */
    RunProgramListener events(Run run) {
        return listeners.get(run.id());
    }
}
