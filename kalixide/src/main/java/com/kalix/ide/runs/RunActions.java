package com.kalix.ide.runs;

import com.kalix.ide.utils.DialogUtils;
import com.kalix.ide.utils.StatusReporter;

import javax.swing.SwingUtilities;
import java.awt.Component;
import java.awt.Toolkit;
import java.awt.datatransfer.StringSelection;
import java.util.Collection;
import java.util.concurrent.CompletableFuture;
import java.util.function.Consumer;

/**
 * What the modeller can do to a run from any view of it: stop it, remove it, and go to it
 * in the Run Manager. The Run Manager's menu, the status-bar rings and the run list each
 * build their own items over this one implementation.
 */
public final class RunActions {

    private final RunRegistry registry;
    private final StatusReporter status;
    private final Consumer<Run> reveal;

    /**
     * @param registry the runs
     * @param status   where a removal is reported
     * @param reveal   brings the Run Manager forward with a run selected
     */
    public RunActions(RunRegistry registry, StatusReporter status, Consumer<Run> reveal) {
        this.registry = registry;
        this.status = status;
        this.reveal = reveal;
    }

    /** Whether {@link #stop} would do anything for {@code run}. */
    public boolean canStop(Run run) {
        return !run.state().isFinal();
    }

    /** Asks {@code run} to stop. The engine stops at its next timestep and the results so far stay. */
    public void stop(Run run) {
        registry.stop(run);
    }

    /**
     * Removes {@code run} once the modeller confirms. The run's engine process is ended,
     * which frees its results, and the run leaves every view. A run still going is ended
     * the same way.
     */
    public void remove(Component parent, Run run) {
        boolean going = !run.state().isFinal();
        // Says what is lost: removing a run is how its engine's memory is given back.
        String message = (going ? "Stop and remove " : "Remove ") + run.name() + "?\n\n"
            + "Its results are discarded and its engine is closed.";
        if (DialogUtils.showConfirmation(parent, message, "Remove Run")) {
            report(parent, registry.remove(run),
                (going ? "Stopped and removed run: " : "Removed run: ") + run.name());
        }
    }

    /** Removes {@code runs} without asking: the caller has confirmed. */
    public void removeAll(Component parent, Collection<Run> runs) {
        if (!runs.isEmpty()) {
            report(parent, registry.removeAll(runs),
                "Removed " + runs.size() + (runs.size() == 1 ? " run" : " runs"));
        }
    }

    /** Whether {@code run} failed, and so has a message for {@link #copyFailure}. */
    public boolean canCopyFailure(Run run) {
        return run.failure() != null;
    }

    /** Puts the reason {@code run} failed on the clipboard. */
    public void copyFailure(Run run) {
        if (run.failure() != null) {
            Toolkit.getDefaultToolkit().getSystemClipboard()
                .setContents(new StringSelection(run.failure()), null);
            status.accept("Copied the error message of " + run.name());
        }
    }

    /** Brings the Run Manager forward with {@code run} selected. */
    public void reveal(Run run) {
        reveal.accept(run);
    }

    /** Reports {@code done} in the status bar once {@code removal} completes, or its failure. */
    private void report(Component parent, CompletableFuture<Void> removal, String done) {
        removal.whenComplete((ignored, throwable) -> SwingUtilities.invokeLater(() -> {
            if (throwable == null) {
                status.accept(done);
            } else {
                DialogUtils.showError(parent,
                    "Failed to remove run: " + throwable.getMessage(), "Remove Run Error");
            }
        }));
    }
}
