package com.kalix.ide.runs;

import com.kalix.ide.cli.RunProgramListener;

import java.time.Clock;
import java.util.ArrayList;
import java.util.Collection;
import java.util.Collections;
import java.util.Comparator;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.CopyOnWriteArrayList;
import java.util.concurrent.Executor;
import java.util.function.Consumer;

/**
 * The owner of the application's model runs (ADR-0037 §1). A run is created here when the
 * modeller presses Run, before any engine process exists, and stays until it is removed.
 * Every view of runs listens here and none keeps its own copy (ADR-0037 §6).
 *
 * <p>The registry is confined to the event dispatch thread. What the engine reports on
 * its own threads crosses over through the executor given at construction, so each run's
 * changes are applied one at a time and in the order they were reported. A report for a
 * run that has ended or been removed is dropped.</p>
 */
public final class RunRegistry {

    /** The name of the "Last run" alias, which a run may not take (it would read as the alias). */
    public static final String RESERVED_NAME = "Last";

    private final RunEngine engine;
    private final Executor eventThread;
    private final Clock clock;
    // In launch order.
    private final Map<RunId, Run> runs = new LinkedHashMap<>();
    private final List<RunListener> listeners = new CopyOnWriteArrayList<>();
    private int launches;

    /**
     * @param engine      starts, stops and disposes of runs
     * @param eventThread runs a task on the event dispatch thread
     * @param clock       the time, for when a run starts and ends
     */
    public RunRegistry(RunEngine engine, Executor eventThread, Clock clock) {
        this.engine = engine;
        this.eventThread = eventThread;
        this.clock = clock;
    }

    public void addListener(RunListener listener) {
        listeners.add(listener);
    }

    /**
     * Launches a run. The run exists, named and identified, when this returns; its engine
     * starts in the background. A launch that fails is reported as a failed run.
     */
    public Run launch(RunRequest request) {
        launches++;
        Run run = new Run(RunId.generate(), launches, defaultName(launches),
            request.origin(), request.modelText(), clock.instant());
        runs.put(run.id(), run);
        listeners.forEach(listener -> listener.runAdded(run));
        engine.start(run.id(), request.modelText(), request.workingDirectory(), new EngineEvents(run.id()));
        return run;
    }

    /** The runs held, newest first. */
    public List<Run> runs() {
        List<Run> newestFirst = new ArrayList<>(runs.values());
        Collections.reverse(newestFirst);
        return newestFirst;
    }

    /** The number of runs that have not ended. */
    public int goingCount() {
        return (int) runs.values().stream().filter(run -> !run.state().isFinal()).count();
    }

    public Optional<Run> find(RunId id) {
        return Optional.ofNullable(runs.get(id));
    }

    /**
     * The run that "Last run" names: the done run that was launched most recently
     * (ADR-0037 §8). A stopped or failed run is never it.
     */
    public Optional<Run> lastDone() {
        return runs.values().stream()
            .filter(run -> run.state() == RunState.DONE)
            .max(Comparator.comparingInt(Run::launchNumber));
    }

    /**
     * Gives a run a new name (ADR-0037 §4).
     *
     * @return the reason the name was refused, or empty if the run now has it
     */
    public Optional<String> rename(Run run, String newName) {
        if (!runs.containsKey(run.id())) {
            return Optional.of("This run is no longer available.");
        }
        String name = newName == null ? "" : newName.trim();
        if (name.equals(run.name())) {
            return Optional.empty();
        }
        if (name.isEmpty()) {
            return Optional.of("Run name cannot be empty.");
        }
        if (RESERVED_NAME.equals(name)) {
            return Optional.of("'" + RESERVED_NAME + "' is reserved and cannot be used as a run name.");
        }
        if (isNameTaken(name)) {
            return Optional.of("A run with the name '" + name + "' already exists.");
        }
        run.setName(name);
        listeners.forEach(listener -> listener.runRenamed(run));
        return Optional.empty();
    }

    /** Asks a run to stop. A run that has ended is left alone. */
    public void stop(Run run) {
        if (runs.containsKey(run.id()) && !run.state().isFinal()) {
            engine.stop(run.id());
        }
    }

    /**
     * Removes a run, in any state. Listeners are told at once; the engine process is ended
     * in the background, and the returned future completes when it has been.
     */
    public CompletableFuture<Void> remove(Run run) {
        if (runs.remove(run.id()) == null) {
            return CompletableFuture.completedFuture(null);
        }
        listeners.forEach(listener -> listener.runRemoved(run));
        return engine.dispose(run.id());
    }

    /** Removes each of {@code toRemove}. */
    public CompletableFuture<Void> removeAll(Collection<Run> toRemove) {
        List<CompletableFuture<Void>> disposals = new ArrayList<>();
        for (Run run : List.copyOf(toRemove)) {
            disposals.add(remove(run));
        }
        return CompletableFuture.allOf(disposals.toArray(new CompletableFuture[0]));
    }

    /** {@code Run_N} for the Nth launch, or the next number along if a run already has that name. */
    private String defaultName(int launchNumber) {
        int number = launchNumber;
        while (isNameTaken("Run_" + number)) {
            number++;
        }
        return "Run_" + number;
    }

    private boolean isNameTaken(String name) {
        return runs.values().stream().anyMatch(run -> run.name().equals(name));
    }

    /** Applies a report from the engine to its run, unless the run has ended or gone. */
    private void apply(RunId id, Consumer<Run> change) {
        Run run = runs.get(id);
        if (run == null || run.state().isFinal()) {
            return;
        }
        RunState previous = run.state();
        change.accept(run);
        listeners.forEach(listener -> listener.runChanged(run, previous));
    }

    /** What one run's engine reports, carried onto the event dispatch thread. */
    private final class EngineEvents implements RunProgramListener {
        private final RunId id;

        EngineEvents(RunId id) {
            this.id = id;
        }

        private void post(Consumer<Run> change) {
            eventThread.execute(() -> apply(id, change));
        }

        @Override
        public void loading() {
            post(run -> run.setState(RunState.LOADING));
        }

        @Override
        public void running() {
            post(run -> run.setState(RunState.RUNNING));
        }

        @Override
        public void progress(double fraction) {
            post(run -> run.setProgress(fraction));
        }

        @Override
        public void done(List<String> outputs) {
            post(run -> run.end(RunState.DONE, clock.instant(), null, outputs));
        }

        @Override
        public void stopped() {
            post(run -> run.end(RunState.STOPPED, clock.instant(), null, List.of()));
        }

        @Override
        public void failed(String message) {
            post(run -> run.end(RunState.FAILED, clock.instant(), message, List.of()));
        }
    }
}
