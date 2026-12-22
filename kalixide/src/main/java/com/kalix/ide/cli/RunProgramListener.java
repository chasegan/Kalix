package com.kalix.ide.cli;

import java.util.List;

/**
 * What a {@link RunModelProgram} reports as it drives a run (ADR-0037 §5). Each method is
 * one transition of the run, called on the thread that read the engine's message, so a
 * listener that touches Swing state marshals itself.
 *
 * <p>{@link #done}, {@link #stopped} and {@link #failed} end the run; the program reports
 * exactly one of them, once, and nothing after it.</p>
 */
public interface RunProgramListener {

    /** The engine is up and the model has been sent to it. */
    void loading();

    /** The model loaded and the simulation has been sent. */
    void running();

    /** The simulation is this far through, from 0 to 1. */
    void progress(double fraction);

    /** The simulation finished and recorded these output series. */
    void done(List<String> outputs);

    /** The run was stopped at the modeller's request, before or during the simulation. */
    void stopped();

    /** The run failed, for this reason. */
    void failed(String message);
}
