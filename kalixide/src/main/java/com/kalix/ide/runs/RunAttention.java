package com.kalix.ide.runs;

import java.util.HashSet;
import java.util.List;
import java.util.Set;
import java.util.concurrent.CopyOnWriteArrayList;
import java.util.function.BooleanSupplier;

/**
 * Which runs the modeller has yet to look at (ADR-0037 §7). A run wants attention while
 * it is going, and after it finishes or fails until the modeller next looks at the runs.
 * A run the modeller stopped is their own doing and is never news. This is view state: it
 * has this one owner, which the status bar and the Run Manager share, and it is not on
 * the run.
 *
 * <p>Its listeners are told after every change to a run and to what has been seen, so a
 * view that shows the runs wanting attention listens here alone. Confined to the event
 * dispatch thread.</p>
 */
public final class RunAttention {

    private final RunRegistry registry;
    private final BooleanSupplier runsInView;
    private final Set<RunId> unseen = new HashSet<>();
    private final List<Runnable> listeners = new CopyOnWriteArrayList<>();

    /**
     * @param registry   the runs
     * @param runsInView whether the modeller is looking at the runs now, so that a run
     *                   ending now has been seen
     */
    public RunAttention(RunRegistry registry, BooleanSupplier runsInView) {
        this.registry = registry;
        this.runsInView = runsInView;
        registry.addListener(new RunListener() {
            @Override
            public void runAdded(Run run) {
                changed();
            }

            @Override
            public void runChanged(Run run, RunState previous) {
                boolean endedByItself = run.state() == RunState.DONE || run.state() == RunState.FAILED;
                if (endedByItself && !previous.isFinal() && !runsInView.getAsBoolean()) {
                    unseen.add(run.id());
                }
                changed();
            }

            @Override
            public void runRenamed(Run run) {
                changed();
            }

            @Override
            public void runRemoved(Run run) {
                unseen.remove(run.id());
                changed();
            }
        });
    }

    /** Registers {@code listener} to run after every change to a run or to what has been seen. */
    public void addChangeListener(Runnable listener) {
        listeners.add(listener);
    }

    public void removeChangeListener(Runnable listener) {
        listeners.remove(listener);
    }

    /** Whether {@code run} is going, or has ended and not been seen. */
    public boolean wantsAttention(Run run) {
        return !run.state().isFinal() || unseen.contains(run.id());
    }

    /** The runs that want attention, newest first. */
    public List<Run> wantingAttention() {
        return registry.runs().stream().filter(this::wantsAttention).toList();
    }

    /** The number of runs that have not ended. */
    public int goingCount() {
        return (int) registry.runs().stream().filter(run -> !run.state().isFinal()).count();
    }

    /** The modeller has looked at {@code run}. */
    public void markSeen(Run run) {
        if (unseen.remove(run.id())) {
            changed();
        }
    }

    /** The modeller has looked at every run. */
    public void markAllSeen() {
        if (!unseen.isEmpty()) {
            unseen.clear();
            changed();
        }
    }

    private void changed() {
        listeners.forEach(Runnable::run);
    }
}
