package com.kalix.ide.statusbar;

import com.kalix.ide.runs.FakeRunEngine;
import com.kalix.ide.runs.Run;
import com.kalix.ide.runs.RunRegistry;
import com.kalix.ide.runs.RunRequest;
import com.kalix.ide.runs.RunState;
import com.kalix.ide.runs.TestRuns;
import org.junit.jupiter.api.Test;

import java.time.Clock;
import java.time.Duration;
import java.time.Instant;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;

class RunDescriptionsTest {

    @Test
    void elapsedTimeReadsInTheLargestTwoUnits() {
        assertEquals("0s", RunDescriptions.elapsed(Duration.ofMillis(900)));
        assertEquals("59s", RunDescriptions.elapsed(Duration.ofSeconds(59)));
        assertEquals("3m 07s", RunDescriptions.elapsed(Duration.ofSeconds(187)));
        assertEquals("1h 02m", RunDescriptions.elapsed(Duration.ofSeconds(3725)));
    }

    @Test
    void aRunningRunGivesItsPercentageAndOtherStatesTheirName() {
        FakeRunEngine engine = new FakeRunEngine();
        RunRegistry registry = new RunRegistry(engine, Runnable::run, Clock.systemUTC());
        Run run = registry.launch(new RunRequest(null, "[model]", null));
        engine.events(run).running();
        engine.events(run).progress(0.429);

        assertEquals("Running 42%", RunDescriptions.state(run));
        assertEquals("Done", RunDescriptions.state(TestRuns.inState(RunState.DONE)));
    }

    @Test
    void theTooltipNamesTheRunItsModelItsFailureAndItsId() {
        Run failed = TestRuns.inState(RunState.FAILED);
        String tooltip = RunDescriptions.tooltip(failed, "a<b>.ini", Instant.EPOCH.plusSeconds(5));

        assertTrue(tooltip.contains("<b>Run</b>"));
        assertTrue(tooltip.contains("a&lt;b&gt;.ini"), "text is escaped");
        assertTrue(tooltip.contains("Failed, 0s"), "a run that has ended stops counting");
        assertTrue(tooltip.contains("it failed"));
        assertTrue(tooltip.contains(failed.id().uid()));
    }

    @Test
    void theSummaryGivesTheModelTheStateAndTheTimeTaken() {
        Run done = TestRuns.inState(RunState.DONE);

        assertEquals("model.ini  ·  Done  ·  0s",
            RunDescriptions.summary(done, "model.ini", Instant.EPOCH.plusSeconds(90)));
    }
}
