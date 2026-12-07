package com.kalix.ide.interaction;

import com.kalix.ide.model.ClusterIndex;
import com.kalix.ide.model.ModelNode;
import com.kalix.ide.utils.ClusterKey;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.Timeout;

import java.util.ArrayList;
import java.util.HashSet;
import java.util.List;
import java.util.Set;

import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * Speed check for the cluster rules, which are worked out on every right-click and on every
 * mouse move while Ctrl is held: with 10,000 nodes selected across 5,000 clusters, a call must
 * take a small part of a frame, which needs the cost to grow with the selection, not with the
 * selection times the clusters it touches. Expanded and collapsed clusters take different
 * paths, so both are timed. The bound, over 50 calls, is generous so the test guards against
 * that complexity regression, not noise. The measured time is printed.
 */
class ClusterMenuRulesPerformanceTest {

    private static final int CLUSTERS = 5_000;
    private static final int CALLS = 50;
    /** About 65 ms (expanded) and 90 ms (collapsed) for the 50 calls with sets; about 3 s with lists. */
    private static final long BOUND_MS = 1_500;

    @Test
    @Timeout(120)
    void rulesForTenThousandSelectedNodesInExpandedClustersAreQuick() {
        timeRules(false);
    }

    @Test
    @Timeout(120)
    void rulesForTenThousandSelectedNodesInCollapsedClustersAreQuick() {
        timeRules(true);
    }

    private static void timeRules(boolean collapsed) {
        List<ModelNode> nodes = new ArrayList<>();
        List<String> selected = new ArrayList<>();
        for (int c = 0; c < CLUSTERS; c++) {
            for (int m = 0; m < 2; m++) {
                String name = "n" + c + "_" + m;
                nodes.add(new ModelNode(name, "storage", 0, 0, null, "c" + c));
                selected.add(name);
            }
        }
        ClusterIndex index = ClusterIndex.of(nodes);
        Set<ClusterKey> collapsedKeys = new HashSet<>();
        if (collapsed) {
            index.names().forEach(cluster -> collapsedKeys.add(new ClusterKey(cluster)));
        }

        long t0 = System.nanoTime();
        for (int i = 0; i < CALLS; i++) {
            assertTrue(ClusterMenuRules.of(selected, index, collapsedKeys).offersRotate());
        }
        long ms = (System.nanoTime() - t0) / 1_000_000;
        System.out.printf("Cluster perf: rules for %d selected in %d %s clusters, %d calls: %d ms%n",
                selected.size(), CLUSTERS, collapsed ? "collapsed" : "expanded", CALLS, ms);

        assertTrue(ms < BOUND_MS, () -> CALLS + " calls took " + ms + " ms (bound " + BOUND_MS + " ms)");
    }
}
