package com.kalix.ide.runs;

/**
 * Where a run is in its life (ADR-0037 §5). A run moves forward through the first three
 * and ends in one of the last three, which are final.
 */
public enum RunState {
    /** Run has been pressed; the engine is starting. */
    LAUNCHING("Starting", false),
    /** The engine is up and is loading the model. */
    LOADING("Loading model", false),
    /** The simulation is running. */
    RUNNING("Running", false),
    /** The simulation finished. */
    DONE("Done", true),
    /** The modeller stopped the run, before or during the simulation. */
    STOPPED("Stopped", true),
    /** The run failed: the launch, the model, the simulation or the engine. */
    FAILED("Failed", true);

    private final String displayName;
    private final boolean isFinal;

    RunState(String displayName, boolean isFinal) {
        this.displayName = displayName;
        this.isFinal = isFinal;
    }

    /** The state as the modeller reads it. */
    public String displayName() {
        return displayName;
    }

    /** Whether a run in this state has ended. */
    public boolean isFinal() {
        return isFinal;
    }
}
