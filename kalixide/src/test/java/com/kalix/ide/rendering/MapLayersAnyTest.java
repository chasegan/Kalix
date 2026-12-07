package com.kalix.ide.rendering;

import com.kalix.ide.model.ClusterCollapse;
import com.kalix.ide.model.HydrologicalModel;
import com.kalix.ide.model.ModelNode;
import org.junit.jupiter.api.Test;

import java.util.List;
import java.util.Set;
import java.util.function.Predicate;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * Whether any node is under the mouse: the answer {@link MapLayers#topmost} gives when asked
 * only for null or not, without finding which node is on top, and never a hidden one.
 */
class MapLayersAnyTest {

    /** A loose node, a member of a collapsed cluster and a member of an expanded one. */
    private static HydrologicalModel model() {
        HydrologicalModel model = new HydrologicalModel();
        model.parseFromIniText(
                "[node.loose]\ntype = storage\nloc = 0, 0\n\n"
                + "#@cluster = farm\n[node.hidden]\ntype = storage\nloc = 10, 0\n\n"
                + "#@cluster = dam\n[node.shown]\ntype = storage\nloc = 20, 0\n\n");
        return model;
    }

    /** farm collapsed, as every cluster starts; dam expanded. */
    private static ClusterCollapse damExpanded() {
        ClusterCollapse collapse = new ClusterCollapse();
        collapse.setCollapsed(List.of("dam"), false);
        return collapse;
    }

    private static Predicate<ModelNode> named(String... names) {
        Set<String> set = Set.copyOf(List.of(names)); // a pair may name one node twice
        return node -> set.contains(node.getName());
    }

    @Test
    void aLooseNodeOrAnExpandedMemberCounts() {
        assertTrue(MapLayers.any(model(), damExpanded(), named("loose")));
        assertTrue(MapLayers.any(model(), damExpanded(), named("shown")));
    }

    @Test
    void aHiddenMemberDoesNot() {
        assertFalse(MapLayers.any(model(), damExpanded(), named("hidden")));
    }

    @Test
    void nothingAcceptedIsNothingThere() {
        assertFalse(MapLayers.any(model(), damExpanded(), named()));
    }

    @Test
    void agreesWithTopmostForEveryNodeAndPair() {
        HydrologicalModel model = model();
        ClusterCollapse collapse = damExpanded();
        List<String> all = List.of("loose", "hidden", "shown");
        for (String a : all) {
            for (String b : all) {
                Predicate<ModelNode> hit = named(a, b);
                assertEquals(MapLayers.topmost(model, collapse, hit) != null, MapLayers.any(model, collapse, hit),
                        a + ", " + b);
            }
        }
    }
}
