package com.kalix.ide.runs;

import com.kalix.ide.document.ModelOrigin;

import java.time.Duration;
import java.time.Instant;
import java.util.List;

/**
 * One model run (ADR-0037). It is created by {@link RunRegistry#launch} when the modeller
 * presses Run and lives until it is removed. Its id, launch number, origin, model text and
 * start time never change. Its name, state, progress, end time, failure and outputs are
 * changed only by the registry, on the event dispatch thread, and each change is told to
 * the registry's listeners.
 *
 * <p>A run is confined to the event dispatch thread: read it there.</p>
 */
public final class Run {

    private final RunId id;
    private final int launchNumber;
    private final ModelOrigin origin;
    private final String modelText;
    private final Instant startedAt;

    private String name;
    private RunState state = RunState.LAUNCHING;
    private double progress;
    private Instant endedAt;
    private String failure;
    private List<String> outputs = List.of();

    Run(RunId id, int launchNumber, String name, ModelOrigin origin, String modelText, Instant startedAt) {
        this.id = id;
        this.launchNumber = launchNumber;
        this.name = name;
        this.origin = origin;
        this.modelText = modelText;
        this.startedAt = startedAt;
    }

    /** The run's identity, which is also its engine session's uid. */
    public RunId id() {
        return id;
    }

    /** The run's place in launch order: 1 for the first run of the application, and so on. */
    public int launchNumber() {
        return launchNumber;
    }

    /** The run's label. The modeller may change it; nothing is keyed by it. */
    public String name() {
        return name;
    }

    /** The model the run was launched from. */
    public ModelOrigin origin() {
        return origin;
    }

    /** The model's text as it was when the run was launched. */
    public String modelText() {
        return modelText;
    }

    public RunState state() {
        return state;
    }

    /** How far the simulation is through, from 0 to 1. A done run is at 1. */
    public double progress() {
        return progress;
    }

    /** Why the run failed, or {@code null} for a run that has not failed. */
    public String failure() {
        return failure;
    }

    /** The output series the simulation recorded. Empty until the run is done. */
    public List<String> outputs() {
        return outputs;
    }

    public Instant startedAt() {
        return startedAt;
    }

    /** When the run ended, or {@code null} while it has not. */
    public Instant endedAt() {
        return endedAt;
    }

    /** How long the run has taken: to its end if it has ended, otherwise to {@code now}. */
    public Duration elapsed(Instant now) {
        return Duration.between(startedAt, endedAt != null ? endedAt : now);
    }

    void setName(String name) {
        this.name = name;
    }

    void setState(RunState state) {
        this.state = state;
    }

    void setProgress(double progress) {
        this.progress = progress;
    }

    /** Ends the run. {@code state} is final. */
    void end(RunState state, Instant endedAt, String failure, List<String> outputs) {
        this.state = state;
        this.endedAt = endedAt;
        this.failure = failure;
        this.outputs = List.copyOf(outputs);
        if (state == RunState.DONE) {
            this.progress = 1.0;
        }
    }

    /** The name, so a tree node holding a run shows it. */
    @Override
    public String toString() {
        return name;
    }
}
