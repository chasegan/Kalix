package com.kalix.ide.statusbar;

import com.kalix.ide.runs.Run;
import com.kalix.ide.runs.RunState;

import java.time.Duration;
import java.time.Instant;

/** The words the status bar uses for a run: its state, how long it has taken, and its tooltip. */
final class RunDescriptions {

    private RunDescriptions() {
    }

    /** The run's state, with the percentage while the simulation runs: "Running 42%". */
    static String state(Run run) {
        if (run.state() == RunState.RUNNING) {
            return String.format("%s %.0f%%", run.state().displayName(), Math.floor(run.progress() * 100));
        }
        return run.state().displayName();
    }

    /** A duration as the modeller reads it: "8s", "3m 07s", "1h 02m". */
    static String elapsed(Duration duration) {
        long seconds = Math.max(0, duration.getSeconds());
        if (seconds < 60) {
            return seconds + "s";
        }
        if (seconds < 3600) {
            return String.format("%dm %02ds", seconds / 60, seconds % 60);
        }
        return String.format("%dh %02dm", seconds / 3600, (seconds % 3600) / 60);
    }

    /** One line under a run's name: its model, its state and how long it has taken. */
    static String summary(Run run, String modelLabel, Instant now) {
        return modelLabel + "  ·  " + state(run) + "  ·  " + elapsed(run.elapsed(now));
    }

    /** The tooltip for a run's ring. The id is last, for matching the run to its session log. */
    static String tooltip(Run run, String modelLabel, Instant now) {
        StringBuilder html = new StringBuilder("<html><b>").append(escape(run.name())).append("</b>");
        html.append("<br>").append(escape(modelLabel));
        html.append("<br>").append(escape(state(run))).append(", ").append(elapsed(run.elapsed(now)));
        if (run.failure() != null) {
            // An engine's message can be long, and can run over several lines.
            html.append("<br>").append(TooltipText.block(run.failure()));
        }
        html.append("<br><span style='font-size:90%'>").append(escape(run.id().uid())).append("</span>");
        return html.append("</html>").toString();
    }

    private static String escape(String text) {
        return TooltipText.escape(text);
    }
}
