package com.kalix.ide.cli;

import com.fasterxml.jackson.databind.JsonNode;

import java.util.ArrayList;
import java.util.List;
import java.util.Map;

/**
 * Drives one model run on a session: waits for the engine's first {@code rdy}, sends
 * {@code load_model_string}, waits for its result and the next {@code rdy}, sends
 * {@code run_simulation}, and follows it to its result. Every transition is reported to
 * a {@link RunProgramListener} (ADR-0037 §5), and that is how a run's state is known.
 * {@link #getStateDescription} is the step of the protocol this program is at, which the
 * session window shows beside the session's own state; it is not the run's state.
 */
public class RunModelProgram extends AbstractSessionProgram {

    private enum ProgramState {
        WAITING_FOR_INITIAL_READY, // Waiting for the CLI's startup "rdy" before sending anything
        MODEL_LOADING,             // Sent load_model_string, waiting for its RESULT
        AWAITING_RUN_READY,        // Model loaded, waiting for "rdy" before run_simulation
        SIMULATION_RUNNING,        // Sent run_simulation, waiting for its RESULT
        COMPLETED,                 // The simulation finished
        STOPPED,                   // Stopped at the modeller's request
        FAILED                     // Program failed with error
    }

    // Written on monitor threads (handleMessage), the installer thread (onSessionReady),
    // send-failure callbacks and the thread that asks for a stop; read from the EDT
    // (the session window). Every transition is made in a synchronized method; volatile
    // covers the reads.
    private volatile ProgramState currentState = ProgramState.WAITING_FOR_INITIAL_READY;
    private volatile String modelText;

    private final RunProgramListener listener;
    // Guarded by this. A stop asked for before the engine has started the simulation
    // cannot be sent yet (load_model_string is not interruptible, and an stp that finds
    // no task is refused), so it is kept and honoured at the next point it can be.
    private boolean stopRequested;
    private boolean simulationBusy;
    // A stp has been sent and the engine has not yet answered it. Volatile: isActive
    // reads it from the session's reader threads without the monitor.
    private volatile boolean stopUnanswered;

    /**
     * Creates a new Run Model program instance.
     *
     * @param sessionKey the session key
     * @param sessionManager the session manager to use for sending commands
     * @param listener told of each transition of the run
     */
    public RunModelProgram(String sessionKey, SessionManager sessionManager,
                           RunProgramListener listener) {
        super(sessionKey, sessionManager);
        this.listener = listener;
    }

    /**
     * Gives the program the model to run. No command is sent yet: the program waits for
     * the CLI's initial {@code rdy} (delivered either as a live message or via
     * {@link #onSessionReady()} when the rdy arrived before installation), then drives
     * load -> ready -> run, matching each RESULT to its command. Treating just any
     * rdy/res as the awaited one used to mis-fire on slow starts: the run was marked
     * complete with the load result and the real outputs were dropped.
     *
     * @param modelText the model definition to load and run
     */
    public void start(String modelText) {
        this.modelText = modelText;
    }

    /**
     * Asks the run to stop. During the simulation this sends the protocol's {@code stp}
     * and the engine stops at its next timestep. Before the simulation has started the
     * request is kept: the simulation is then never sent, or is stopped as soon as the
     * engine reports it busy. A run that has ended ignores this.
     */
    public synchronized void requestStop() {
        if (isCompleted() || stopRequested) {
            return;
        }
        stopRequested = true;
        if (simulationBusy) {
            sendStop();
        }
    }

    private void sendStop() {
        stopUnanswered = true;
        sessionManager.stopSession(sessionKey, "User requested stop")
            .exceptionally(throwable -> {
                fail("Failed to stop the run: " + throwable.getMessage());
                return null;
            });
    }

    @Override
    public void onSessionReady() {
        handleInitialReady();
    }

    @Override
    public synchronized boolean handleMessage(JsonMessage.SystemMessage message) {
        JsonStdioTypes.SystemMessageType msgType = message.systemMessageType();
        if (msgType == null) {
            return false;
        }
        // The engine answers a stp it cannot act on with an err that names no command.
        if (stopUnanswered && msgType == JsonStdioTypes.SystemMessageType.ERROR
                && message.getCommand() == null) {
            stopUnanswered = false;
            if (isCompleted()) {
                // The stp crossed the simulation's own result and found no task. The run
                // has ended as it should, and the refusal is not an error to show.
                return true;
            }
            // The engine could not stop a simulation that is still running. The modeller
            // is shown why, and may ask again.
            stopRequested = false;
            return false;
        }
        if (answersAnotherCommand(message)) {
            return false;
        }

        return switch (currentState) {
            case WAITING_FOR_INITIAL_READY -> handleWaitingForInitialReady(msgType, message);
            case MODEL_LOADING -> handleModelLoadingState(msgType, message);
            case AWAITING_RUN_READY -> handleAwaitingRunReadyState(msgType, message);
            case SIMULATION_RUNNING -> handleSimulationRunningState(msgType, message);
            case COMPLETED, STOPPED, FAILED -> false; // The run has ended
        };
    }

    /** Ends the run as failed, unless it has already ended. */
    private synchronized void fail(String message) {
        if (isCompleted()) {
            return;
        }
        currentState = ProgramState.FAILED;
        listener.failed(message);
    }

    /** Ends the run as stopped, unless it has already ended. */
    private synchronized void stop() {
        if (isCompleted()) {
            return;
        }
        currentState = ProgramState.STOPPED;
        listener.stopped();
    }

    /**
     * The initial-ready transition, callable from both the live message path and
     * {@link #onSessionReady()}. Synchronized and state-guarded so the two paths
     * cannot both fire it.
     */
    private synchronized void handleInitialReady() {
        if (currentState != ProgramState.WAITING_FOR_INITIAL_READY || modelText == null) {
            return;
        }
        if (stopRequested) {
            stop();
            return;
        }
        currentState = ProgramState.MODEL_LOADING;
        listener.loading();
        send("load_model_string", Map.of("model_ini", modelText))
            .exceptionally(throwable -> {
                fail("Failed to send the model to the engine: " + throwable.getMessage());
                return null;
            });
    }

    /**
     * Handles messages while waiting for the CLI's startup rdy.
     */
    private boolean handleWaitingForInitialReady(JsonStdioTypes.SystemMessageType msgType,
                                                 JsonMessage.SystemMessage message) {
        switch (msgType) {
            case READY:
                handleInitialReady();
                return true;

            case ERROR:
                fail("The engine failed to start: " + extractErrorMessage(message));
                return true;

            default:
                return false;
        }
    }

    /**
     * Handles messages while waiting for load_model_string's RESULT.
     */
    private boolean handleModelLoadingState(JsonStdioTypes.SystemMessageType msgType,
                                          JsonMessage.SystemMessage message) {
        switch (msgType) {
            case RESULT:
                // Only the load command's own result advances the state machine.
                if (!"load_model_string".equals(message.getCommand())) {
                    return false;
                }
                currentState = ProgramState.AWAITING_RUN_READY;
                return true;

            case ERROR:
                fail("The model failed to load: " + extractErrorMessage(message));
                return true;

            default:
                // Other message types not relevant during model loading
                return false;
        }
    }

    /**
     * Handles messages after the model loaded, waiting for rdy to send run_simulation.
     */
    private boolean handleAwaitingRunReadyState(JsonStdioTypes.SystemMessageType msgType,
                                                JsonMessage.SystemMessage message) {
        switch (msgType) {
            case READY:
                if (stopRequested) {
                    stop();
                    // Left for the session manager, which marks the session ready.
                    return false;
                }
                currentState = ProgramState.SIMULATION_RUNNING;
                listener.running();
                send("run_simulation", Map.of())
                    .exceptionally(throwable -> {
                        fail("Failed to start the simulation: " + throwable.getMessage());
                        return null;
                    });
                return true;

            case ERROR:
                fail(extractErrorMessage(message));
                return true;

            default:
                return false;
        }
    }

    /**
     * Handles messages while simulation is running.
     */
    private boolean handleSimulationRunningState(JsonStdioTypes.SystemMessageType msgType,
                                                JsonMessage.SystemMessage message) {
        switch (msgType) {
            case BUSY:
                // The engine has started the simulation, so a stop can now reach it.
                simulationBusy = true;
                if (stopRequested) {
                    sendStop();
                }
                return true;

            case PROGRESS:
                Integer current = message.getCurrent();
                Integer total = message.getTotal();
                if (current != null && total != null && total > 0) {
                    listener.progress(Math.max(0.0, Math.min(1.0, current.doubleValue() / total)));
                }
                return true;

            case RESULT:
                // Only run_simulation's own result completes the run.
                if (!"run_simulation".equals(message.getCommand())) {
                    return false;
                }
                currentState = ProgramState.COMPLETED;
                listener.done(outputsOf(message.getResult()));
                return true;

            case STOPPED:
                stopUnanswered = false;
                stop();
                return true;

            case ERROR:
                fail(extractErrorMessage(message));
                return true;

            default:
                // Other message types not relevant during simulation (including READY, which is handled by SessionManager)
                return false;
        }
    }

    /**
     * The output series named in a run_simulation result: {@code r.ts.outputs}, or the
     * older {@code r.outputs_generated}. A result that names none gives an empty list.
     */
    private static List<String> outputsOf(JsonNode result) {
        List<String> outputs = new ArrayList<>();
        if (result == null) {
            return outputs;
        }
        JsonNode names = result.has("ts") ? result.get("ts").get("outputs") : result.get("outputs_generated");
        if (names != null && names.isArray()) {
            for (JsonNode name : names) {
                if (name.isTextual()) {
                    outputs.add(name.asText());
                }
            }
        }
        return outputs;
    }

    /**
     * Extracts error message from JSON error response.
     * Overrides base class to provide more detailed error extraction.
     */
    @Override
    protected String extractErrorMessage(JsonMessage.SystemMessage message) {
        String errorMsg = null;
        try {
            // In compact protocol, error message is in the errorMessage field
            errorMsg = message.getErrorMessage();
            if (errorMsg == null || errorMsg.isEmpty()) {
                // Fallback: check if error info is in the result field
                if (message.getResult() != null && message.getResult().has("error")) {
                    var errorNode = message.getResult().get("error");
                    // Check if error is an object with a message property
                    if (errorNode.has("message")) {
                        errorMsg = errorNode.get("message").asText();
                    } else {
                        // Fallback to treating error as a string
                        errorMsg = errorNode.asText();
                    }
                }
            }
        } catch (Exception e) {
            // If we can't parse error details, use the raw message
        }

        if (errorMsg == null || errorMsg.isEmpty()) {
            errorMsg = message.toString();
        }

        return cleanupErrorMessage(errorMsg);
    }

    /**
     * Cleans up error messages by removing redundant prefixes and normalizing format.
     * The CLI backend often wraps errors with repetitive prefixes like "Command execution error:".
     */
    private String cleanupErrorMessage(String errorMsg) {
        if (errorMsg == null) {
            return "Unknown error";
        }

        // Prefixes to strip (in order of priority)
        String[] redundantPrefixes = {
            "Command execution error: ",
            "Configuration failed: ",
            "Simulation error: "
        };

        String cleaned = errorMsg;
        boolean changed;

        // Keep stripping prefixes until no more changes (handles "Prefix: Prefix: actual message")
        do {
            changed = false;
            for (String prefix : redundantPrefixes) {
                if (cleaned.startsWith(prefix)) {
                    cleaned = cleaned.substring(prefix.length());
                    changed = true;
                }
            }
        } while (changed);

        return cleaned.isEmpty() ? errorMsg : cleaned;
    }
    
    /**
     * Whether the session manager should still offer this program the session's
     * messages: until the run has ended, and after that until the engine has answered a
     * stp that was on its way when the run ended.
     */
    @Override
    public boolean isActive() {
        return !isCompleted() || stopUnanswered;
    }

    @Override
    public boolean isCompleted() {
        ProgramState state = currentState;
        return state == ProgramState.COMPLETED || state == ProgramState.STOPPED
            || state == ProgramState.FAILED;
    }

    @Override
    public boolean isFailed() {
        return currentState == ProgramState.FAILED;
    }

    @Override
    public String getStateDescription() {
        return switch (currentState) {
            case WAITING_FOR_INITIAL_READY -> "Starting";
            case MODEL_LOADING -> "Loading Model";
            case AWAITING_RUN_READY -> "Loading Model";
            case SIMULATION_RUNNING -> "Running Simulation";
            case COMPLETED -> "Completed";
            case STOPPED -> "Stopped";
            case FAILED -> "Failed";
        };
    }
}
