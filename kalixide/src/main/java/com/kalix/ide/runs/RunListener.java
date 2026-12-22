package com.kalix.ide.runs;

/**
 * Told of every change to the runs a {@link RunRegistry} holds, on the event dispatch
 * thread (ADR-0037 §6). A view implements the methods it needs.
 */
public interface RunListener {

    /** {@code run} was launched. It is in the registry and its engine has not yet answered. */
    default void runAdded(Run run) {
    }

    /**
     * {@code run} changed state or progress. {@code previous} is the state it had before,
     * which equals its state now when only the progress moved.
     */
    default void runChanged(Run run, RunState previous) {
    }

    /** {@code run} was given a new name. */
    default void runRenamed(Run run) {
    }

    /** {@code run} was removed. It is no longer in the registry. */
    default void runRemoved(Run run) {
    }
}
