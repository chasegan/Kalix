package com.kalix.ide.cli;

import com.fasterxml.jackson.databind.ObjectMapper;
import org.junit.jupiter.api.Test;

import java.util.List;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * A run program reports each transition of its run once, and ends it once (ADR-0037 §5).
 * A stop asked for before the simulation can be stopped is kept and honoured.
 */
class RunModelProgramTest {

    private static final ObjectMapper MAPPER = new ObjectMapper();
    private static final String LOADED = "{\"m\":\"res\",\"cmd\":\"load_model_string\",\"ok\":true,\"r\":{}}";
    private static final String READY = "{\"m\":\"rdy\",\"rc\":0}";
    private static final String BUSY = "{\"m\":\"bsy\",\"cmd\":\"run_simulation\",\"int\":true}";

    private final StubSessionManager sessions = new StubSessionManager();
    private final RecordingRunListener listener = new RecordingRunListener();
    private final RunModelProgram program = new RunModelProgram("s1", sessions, listener);

    private void receive(String json) throws Exception {
        program.handleMessage(MAPPER.readValue(json, JsonMessage.SystemMessage.class));
    }

    private void startAndLoad() throws Exception {
        program.start("[model]");
        program.onSessionReady();
        receive(LOADED);
    }

    @Test
    void aRunThatFinishesReportsEachTransitionInOrder() throws Exception {
        startAndLoad();
        receive(READY);
        receive(BUSY);
        receive("{\"m\":\"prg\",\"cmd\":\"run_simulation\",\"i\":25,\"n\":100}");
        receive("{\"m\":\"res\",\"cmd\":\"run_simulation\",\"ok\":true,"
            + "\"r\":{\"ts\":{\"outputs\":[\"node.a.ds_1\",\"node.b.ds_1\"]}}}");

        assertEquals(List.of("loading", "running", "progress 0.25",
            "done [node.a.ds_1, node.b.ds_1]"), listener.reports);
        assertTrue(program.isCompleted());
        assertFalse(program.isFailed());
    }

    @Test
    void aStoppedRunIsReportedAsStoppedAndNotAsDone() throws Exception {
        startAndLoad();
        receive(READY);
        receive(BUSY);
        program.requestStop();
        receive("{\"m\":\"stp\",\"cmd\":\"run_simulation\"}");

        assertEquals(1, sessions.stopsSent);
        assertEquals(List.of("loading", "running", "stopped"), listener.reports);
        assertEquals("Stopped", program.getStateDescription());
    }

    @Test
    void aStopDuringLoadingMeansTheSimulationIsNeverSent() throws Exception {
        program.start("[model]");
        program.onSessionReady();
        program.requestStop();
        receive(LOADED);
        receive(READY);

        assertEquals(0, sessions.stopsSent, "load_model_string cannot be interrupted");
        assertEquals(1, sessions.sent.size(), "only the load was sent");
        assertEquals(List.of("loading", "stopped"), listener.reports);
    }

    @Test
    void aStopBeforeTheEngineIsUpMeansNothingIsSent() {
        program.start("[model]");
        program.requestStop();
        program.onSessionReady();

        assertTrue(sessions.sent.isEmpty());
        assertEquals(List.of("stopped"), listener.reports);
    }

    @Test
    void aStopBeforeTheEngineReportsBusyIsSentOnceItDoes() throws Exception {
        startAndLoad();
        receive(READY);
        // run_simulation is sent but the engine has not started it: a stp now finds no task.
        program.requestStop();
        assertEquals(0, sessions.stopsSent);

        receive(BUSY);
        assertEquals(1, sessions.stopsSent);
    }

    @Test
    void aRunEndsOnce() throws Exception {
        startAndLoad();
        receive("{\"m\":\"err\",\"cmd\":\"load_model_string\",\"p\":{},\"msg\":\"bad model\"}");
        receive(READY);
        program.requestStop();

        // The error arrived after the load's result, so it is the next state's to claim.
        assertEquals(1, listener.reports.stream().filter(r -> r.startsWith("failed")).count());
        assertEquals("failed bad model", listener.reports.get(listener.reports.size() - 1));
        assertEquals(0, sessions.stopsSent);
    }

    private boolean offer(String json) throws Exception {
        // The session manager offers a message only to a program that is still active.
        return program.isActive()
            && program.handleMessage(MAPPER.readValue(json, JsonMessage.SystemMessage.class));
    }

    @Test
    void aStopThatCrossesTheResultIsRefusedByTheEngineAndTakenHere() throws Exception {
        startAndLoad();
        receive(READY);
        receive(BUSY);
        program.requestStop();
        // The simulation had already finished: the engine sends its result, says it is
        // ready, and only then reads the stp and refuses it.
        receive("{\"m\":\"res\",\"cmd\":\"run_simulation\",\"ok\":true,\"r\":{\"ts\":{\"outputs\":[]}}}");
        assertTrue(program.isCompleted());
        assertFalse(offer(READY), "the ready is the session manager's");

        assertTrue(offer("{\"m\":\"err\",\"msg\":\"No task is running\"}"),
            "the refusal still reaches the program, so it is not shown as an error");

        assertEquals("done []", listener.reports.get(listener.reports.size() - 1));
        assertFalse(program.isActive(), "and with the stop answered the program is finished with");
        assertFalse(offer("{\"m\":\"err\",\"msg\":\"No task is running\"}"), "one refusal for one stop");
    }

    @Test
    void aStopTheEngineCannotActOnIsShownAndCanBeAskedAgain() throws Exception {
        startAndLoad();
        receive(READY);
        receive(BUSY);
        program.requestStop();

        assertFalse(offer("{\"m\":\"err\",\"msg\":\"Cannot stop: Task is not interruptible\"}"),
            "the simulation is still running, so the modeller is shown why");
        assertEquals(List.of("loading", "running"), listener.reports);

        program.requestStop();
        assertEquals(2, sessions.stopsSent, "a second Stop is sent");
    }

    @Test
    void theReadyThatEndsAStoppedLoadIsLeftForTheSession() throws Exception {
        program.start("[model]");
        program.onSessionReady();
        program.requestStop();
        receive(LOADED);

        boolean taken = program.handleMessage(MAPPER.readValue(READY, JsonMessage.SystemMessage.class));

        assertFalse(taken, "the session manager marks the session ready");
        assertEquals(List.of("loading", "stopped"), listener.reports);
    }
}
