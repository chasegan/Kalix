package com.kalix.ide.cli;

import java.util.ArrayList;
import java.util.List;

/** Records what a run program reports, in order. */
public final class RecordingRunListener implements RunProgramListener {
    public final List<String> reports = new ArrayList<>();

    @Override
    public void loading() {
        reports.add("loading");
    }

    @Override
    public void running() {
        reports.add("running");
    }

    @Override
    public void progress(double fraction) {
        reports.add("progress " + fraction);
    }

    @Override
    public void done(List<String> outputs) {
        reports.add("done " + outputs);
    }

    @Override
    public void stopped() {
        reports.add("stopped");
    }

    @Override
    public void failed(String message) {
        reports.add("failed " + message);
    }
}
