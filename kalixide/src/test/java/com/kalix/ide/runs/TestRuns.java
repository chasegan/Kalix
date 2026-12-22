package com.kalix.ide.runs;

import java.time.Instant;
import java.util.List;

/** Runs for tests that need one in a given state without a registry or an engine. */
public final class TestRuns {

    private TestRuns() {
    }

    /** A run named "Run" in {@code state}. */
    public static Run inState(RunState state) {
        Run run = new Run(TestRunIds.of(1), 1, "Run", null, "[model]", Instant.EPOCH);
        if (state.isFinal()) {
            run.end(state, Instant.EPOCH, state == RunState.FAILED ? "it failed" : null, List.of());
        } else {
            run.setState(state);
        }
        return run;
    }
}
