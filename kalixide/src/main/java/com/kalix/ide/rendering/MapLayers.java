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
     * A collapsed cluster as drawn: at the centroid of its members that have a place on the
     * map ({@link #hasPlace}), in map coordinates, with the number of its members on the map.
     * {@code clusterName} is the spelling shown under it. {@code selected} when all of those
     * members are (clusters.md rule 10).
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
     * One layer for each expanded cluster with members on the map, in the order they are drawn
     * (the order of first mention): the layers {@link #of} returns after its layer of loose
     * nodes. Hit-tests that run on every mouse move use this, so they don't build a list of
     * every loose node only to ignore it.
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
        // Only for speed: on every mouse move, a model with no clusters pays nothing for them.
        // The same applies to the other returns on an empty index in the map's hit-tests.
        if (clusters.isEmpty()) {
            return top;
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

    /**
     * Whether {@code hit} accepts a node that isn't hidden. The same answer as asking
     * {@link #topmost} for null, but it stops at the first such node, so it suits a caller
     * asked on every mouse move that doesn't need to know which node.
     */
    public static boolean any(HydrologicalModel model, ClusterCollapse collapse, Predicate<ModelNode> hit) {
        ClusterIndex clusters = model.getClusters();
        for (ModelNode node : model.getAllNodes()) {
            if (hit.test(node) && !collapse.isHidden(node.getName(), clusters)) {
                return true;
            }
        }
        return false;
    }

    /**
     * The icons of {@code model}'s collapsed clusters, in order of first mention. A cluster
     * with no member that has a place on the map has no icon.
     */
    public static List<Icon> icons(HydrologicalModel model, ClusterCollapse collapse) {
        List<Icon> icons = new ArrayList<>();
        for (String cluster : model.getClusters().names()) {
            List<ModelNode> members = membersOnTheMap(model, cluster);
            if (!members.isEmpty() && collapse.isCollapsed(cluster)) {
                double x = 0;
                double y = 0;
                int placed = 0;
                boolean selected = true;
                for (ModelNode member : members) {
                    // A member with no place is still counted and selected with the rest, but
                    // it can't say where the icon goes: one infinite location would make the
                    // centroid infinite, and take the whole cluster off the map.
                    if (hasPlace(member)) {
                        x += member.getX();
                        y += member.getY();
                        placed++;
                    }
                    selected &= model.isNodeSelected(member.getName());
                }
                if (placed > 0) {
                    icons.add(new Icon(cluster, x / placed, y / placed, members.size(), selected));
                }
            }
        }
        return icons;
    }

    /**
     * Whether a node's location is a finite number. One that isn't has no place on the map,
     * can't help place an icon or a box, and has no link drawn to it. The parser reads a {@code loc} whose exponent is
     * too large to hold, such as {@code 1e999}, as infinity.
     */
    static boolean hasPlace(ModelNode node) {
        return Double.isFinite(node.getX()) && Double.isFinite(node.getY());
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
