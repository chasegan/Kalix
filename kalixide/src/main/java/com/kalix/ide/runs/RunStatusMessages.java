package com.kalix.ide.runs;

import com.kalix.ide.utils.StatusReporter;

/**
 * Reports how each run ends in the status bar, and records a failed run in the error log.
 * This is the one place a run's failure is logged.
 */
public final class RunStatusMessages implements RunListener {

    private final StatusReporter status;

    public RunStatusMessages(StatusReporter status) {
        this.status = status;
    }

    @Override
    public void runChanged(Run run, RunState previous) {
        if (run.state() == previous) {
            return;
        }
        switch (run.state()) {
            case DONE -> status.accept(run.name() + " finished");
            case STOPPED -> status.accept(run.name() + " stopped");
            case FAILED -> status.error(run.name() + " failed: " + run.failure());
            default -> { }
        }
    }
}
