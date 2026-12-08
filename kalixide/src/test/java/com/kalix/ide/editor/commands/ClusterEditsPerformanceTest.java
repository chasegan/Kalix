package com.kalix.ide.editor.commands;

import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.Timeout;

import java.util.ArrayList;
import java.util.List;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * Speed check for a cluster edit on many nodes: putting 4,000 of 10,000 nodes in a new cluster
 * must take well under a second, which needs the text scanned once, not once per node. The
 * bound is generous so the test guards against that complexity regression, not noise. The
 * measured time is printed.
 */
class ClusterEditsPerformanceTest {

    private static final int NODES = 10_000;
    private static final int SELECTED = 4_000;
    /** About 50 ms when the text is scanned once; about 12 s when it was scanned once per node. */
    private static final long BOUND_MS = 1_000;

    @Test
    @Timeout(120)
    void aCreateOnFourThousandOfTenThousandNodesTakesWellUnderASecond() {
        StringBuilder model = new StringBuilder();
        for (int i = 0; i < NODES; i++) {
            model.append("[node.n").append(i).append("]\ntype = gauge\nloc = ").append(i).append(", 0\n\n");
        }
        String text = model.toString();
        List<String> nodes = new ArrayList<>();
        for (int i = 0; i < SELECTED; i++) {
            nodes.add("n" + (NODES / 2 + i));
        }

        long t0 = System.nanoTime();
        List<CommandExecutor.TextEdit> edits = ClusterEdits.create(text, nodes, "big");
        long ms = (System.nanoTime() - t0) / 1_000_000;
        System.out.printf("Cluster perf: create on %d of %d nodes: %d ms%n", SELECTED, NODES, ms);

        assertEquals(SELECTED, edits.size(), "one new line per node");
        assertTrue(ms < BOUND_MS, () -> "create took " + ms + " ms (bound " + BOUND_MS + " ms)");
    }
}
