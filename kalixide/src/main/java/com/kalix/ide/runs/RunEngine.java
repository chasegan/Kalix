package com.kalix.ide.runs;

import com.kalix.ide.cli.RunProgramListener;

import java.io.File;
import java.util.concurrent.CompletableFuture;

/**
 * The engine side of a run, as {@link RunRegistry} sees it: start a run, ask it to stop,
 * and let go of it. {@link SessionRunEngine} is the real one; a test supplies its own.
 */
public interface RunEngine {

    /**
     * Starts the engine for a run and drives the run on it. Returns at once. Everything
     * that happens, a launch that fails included, is reported to {@code events}, from any
     * thread.
     *
     * @param id               the run's id, which the engine session takes as its uid
     * @param modelText        the model to run
     * @param workingDirectory the folder relative paths resolve against, or {@code null}
     * @param events           told of each transition of the run
     */
    void start(RunId id, String modelText, File workingDirectory, RunProgramListener events);

    /** Asks the run to stop. A run that has ended ignores this. */
    void stop(RunId id);

    /**
     * Lets go of the run: its engine process is ended and its session forgotten, whatever
     * state either is in. Nothing more is reported for the run.
     */
    CompletableFuture<Void> dispose(RunId id);
}
