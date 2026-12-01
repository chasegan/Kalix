package com.kalix.ide.rendering;

import com.kalix.ide.model.ClusterCollapse;
import com.kalix.ide.model.ClusterIndex;
import com.kalix.ide.model.HydrologicalModel;
import com.kalix.ide.model.ModelNode;
import com.kalix.ide.utils.ClusterKey;

import java.util.ArrayList;
import java.util.List;
import java.util.function.Predicate;

/**
 * The one place that decides the order the map draws its nodes in, as layers (clusters.md,
 * "Drawing order", says why): the loose nodes, then each expanded cluster in
 * order of first mention, its members in file order. A collapsed cluster has no layer; it
 * is drawn as an {@link Icon}, after every layer.
 *
 * <p>The renderer draws every shape in a layer before any of its labels, so within a
 * layer no shape covers a label (#495). A single labels-last pass over the whole map
 * would put loose labels on top of boxes and lose the tint.</p>
 */
public final class MapLayers {

    /** One layer: a cluster's members, or the loose nodes when {@code clusterName} is null. */
    public record Layer(String clusterName, List<ModelNode> nodes) {
    }

    /**
     * A collapsed cluster as drawn: at its members' centroid, in map coordinates, with the
     * number of its members on the map. {@code clusterName} is the spelling shown under it.
     * {@code selected} when all of those members are (clusters.md rule 10).
     */
    public record Icon(String clusterName, double x, double y, int count, boolean selected) {

        /** The cluster's key, which a link's end names it by. */
        public ClusterKey key() {
            return new ClusterKey(clusterName);
        }
    }

    private MapLayers() {
    }

    /**
     * The layers of {@code model}, in drawing order, leaving out the collapsed clusters; a
     * model with no nodes has none.
     */
    public static List<Layer> of(HydrologicalModel model, ClusterCollapse collapse) {
        ClusterIndex clusters = model.getClusters();
        List<Layer> layers = new ArrayList<>();

        List<ModelNode> loose = new ArrayList<>();
        for (ModelNode node : model.getAllNodes()) {
            if (clusters.clusterOf(node.getName()) == null) {
                loose.add(node);
            }
        }
        if (!loose.isEmpty()) {
            layers.add(new Layer(null, loose));
        }
        layers.addAll(clusterLayers(model, collapse));
        return layers;
    }

    /**
     * The expanded clusters' layers, in drawing order: {@link #of} without the loose nodes,
     * for a caller that needs only the boxes. It costs nothing on a model with no clusters.
     */
    public static List<Layer> clusterLayers(HydrologicalModel model, ClusterCollapse collapse) {
        List<Layer> layers = new ArrayList<>();
        for (String cluster : model.getClusters().names()) {
            if (collapse.isCollapsed(cluster)) {
                continue;
            }
            List<ModelNode> members = membersOnTheMap(model, cluster);
            if (!members.isEmpty()) {
                layers.add(new Layer(cluster, members));
            }
        }
        return layers;
    }

    /**
     * The node drawn on top among those {@code hit} accepts, or null; never a hidden one. The
     * same order as {@link #of}, read without building it: on every mouse move it has to cost
     * little more than one pass over the nodes, with the cheap {@code hit} tested first.
     */
    public static ModelNode topmost(HydrologicalModel model, ClusterCollapse collapse, Predicate<ModelNode> hit) {
        ClusterIndex clusters = model.getClusters();
        ModelNode top = null;
        // Within a layer, a later node is drawn over an earlier one, so the last hit wins.
        for (ModelNode node : model.getAllNodes()) {
            if (hit.test(node) && clusters.clusterOf(node.getName()) == null) {
                top = node;
            }
        }
        // Expanded clusters are drawn after the loose nodes, so over them.
        for (Layer layer : clusterLayers(model, collapse)) {
            for (ModelNode node : layer.nodes()) {
                if (hit.test(node)) {
                    top = node;
                }
            }
        }
        return top;
    }

    /** The icons of {@code model}'s collapsed clusters, in order of first mention. */
    public static List<Icon> icons(HydrologicalModel model, ClusterCollapse collapse) {
        List<Icon> icons = new ArrayList<>();
        for (String cluster : model.getClusters().names()) {
            List<ModelNode> members = membersOnTheMap(model, cluster);
            if (!members.isEmpty() && collapse.isCollapsed(cluster)) {
                double x = 0;
                double y = 0;
                boolean selected = true;
                for (ModelNode member : members) {
                    x += member.getX();
                    y += member.getY();
                    selected &= model.isNodeSelected(member.getName());
                }
                icons.add(new Icon(cluster, x / members.size(), y / members.size(), members.size(), selected));
            }
        }
        return icons;
    }

    private static List<ModelNode> membersOnTheMap(HydrologicalModel model, String cluster) {
        List<ModelNode> members = new ArrayList<>();
        for (String name : model.getClusters().members(cluster)) {
            // Defensive: the index and the node map are replaced at different moments.
            ModelNode node = model.getNode(name);
            if (node != null) {
                members.add(node);
            }
        }
        return members;
    }
}
