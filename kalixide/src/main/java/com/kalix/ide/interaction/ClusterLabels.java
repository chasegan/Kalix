package com.kalix.ide.interaction;

import com.kalix.ide.utils.EngineNames;

import java.util.Collection;
import java.util.HashSet;
import java.util.Set;

/**
 * The one place a menu label that names a cluster is made (ADR-0003 §2.3). A cluster whose
 * name is also a node's, anywhere in the model and ignoring case, gets {@code (cluster)}
 * after the name, outside any quotes, so one menu never holds two items that read the
 * same: {@code Rename "farm_3"} and {@code Rename "farm_3" (cluster)…}.
 * Compared against the whole model, not the selection, so a cluster's label doesn't
 * change with what is selected.
 */
final class ClusterLabels {

    private static final String SUFFIX = " (cluster)";

    private final Set<String> nodeKeys = new HashSet<>();

    ClusterLabels(Collection<String> nodeNames) {
        for (String name : nodeNames) {
            nodeKeys.add(EngineNames.nodeKey(name));
        }
    }

    /** The name without quotes, as a child of {@code Add to cluster ▸}. */
    String name(String cluster) {
        return cluster + suffix(cluster);
    }

    /** {@code Rename "x"…}: the ellipsis because it asks for the new name (ADR-0002 §2.4). */
    String rename(String cluster) {
        return "Rename " + quoted(cluster) + "…";
    }

    /** {@code Add to "x"}, for a single target (ADR-0002 §5). */
    String addTo(String cluster) {
        return "Add to " + quoted(cluster);
    }

    /** {@code Disband cluster}, or {@code Disband clusters} for more than one. */
    static String disband(int clusters) {
        return counted("Disband", clusters);
    }

    /** {@code Collapse cluster}, or {@code Collapse clusters} for more than one. */
    static String collapse(int clusters) {
        return counted("Collapse", clusters);
    }

    /** {@code Expand cluster}, or {@code Expand clusters} for more than one. */
    static String expand(int clusters) {
        return counted("Expand", clusters);
    }

    private String quoted(String cluster) {
        return "\"" + cluster + "\"" + suffix(cluster);
    }

    private String suffix(String cluster) {
        return nodeKeys.contains(EngineNames.nodeKey(cluster)) ? SUFFIX : "";
    }

    private static String counted(String verb, int clusters) {
        return verb + (clusters == 1 ? " cluster" : " clusters");
    }
}
