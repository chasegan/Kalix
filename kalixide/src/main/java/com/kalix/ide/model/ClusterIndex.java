package com.kalix.ide.model;

import com.kalix.ide.utils.ClusterKey;
import com.kalix.ide.utils.EngineNames;

import java.util.ArrayList;
import java.util.Collection;
import java.util.HashMap;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;

/**
 * The clusters of a model, in order of first mention in the file, which is the order
 * overlapping boxes draw in. Rebuilt from the complete nodes at every parse, so it holds
 * nothing the text doesn't and a cluster with no members doesn't exist (clusters.md rule 4).
 * Immutable. Names are matched by {@link ClusterKey}; a cluster shows the spelling of its
 * first mention ({@link #of}). Which clusters share a node's name is worked out here too, so
 * a menu build never walks the model's nodes to find out (ADR-0025 §3).
 */
public final class ClusterIndex {

    public static final ClusterIndex EMPTY = new ClusterIndex(new LinkedHashMap<>(), Map.of(), Set.of());

    /** Insertion order is first mention. */
    private final Map<ClusterKey, List<String>> membersByKey;
    /** The name each cluster is shown with. */
    private final Map<ClusterKey, String> nameByKey;
    /** Clusters whose name is also a node's, ignoring case. */
    private final Set<ClusterKey> namedLikeANode;
    private final Map<String, String> clusterByNode = new HashMap<>();
    private final List<String> names;

    private ClusterIndex(LinkedHashMap<ClusterKey, List<String>> membersByKey, Map<ClusterKey, String> nameByKey,
                         Set<ClusterKey> namedLikeANode) {
        this.membersByKey = membersByKey;
        this.namedLikeANode = namedLikeANode;
        this.nameByKey = nameByKey;
        this.names = membersByKey.keySet().stream().map(nameByKey::get).toList();
        membersByKey.forEach((key, members) ->
                members.forEach(member -> clusterByNode.put(member, nameByKey.get(key))));
    }

    /**
     * Builds the index from nodes in file order. A node name that appears twice counts
     * once, at its last section, matching the model's last-wins view of a name.
     */
    public static ClusterIndex of(Collection<ModelNode> nodesInFileOrder) {
        LinkedHashMap<String, ModelNode> lastSections = new LinkedHashMap<>();
        for (ModelNode node : nodesInFileOrder) {
            lastSections.remove(node.getName());
            lastSections.put(node.getName(), node);
        }

        LinkedHashMap<ClusterKey, List<String>> membersByKey = new LinkedHashMap<>();
        Map<ClusterKey, String> nameByKey = new HashMap<>();
        for (ModelNode node : lastSections.values()) {
            String cluster = node.getCluster();
            if (cluster != null) {
                ClusterKey key = new ClusterKey(cluster);
                nameByKey.putIfAbsent(key, cluster);
                membersByKey.computeIfAbsent(key, k -> new ArrayList<>()).add(node.getName());
            }
        }
        membersByKey.replaceAll((key, members) -> List.copyOf(members));

        Set<String> nodeKeys = new HashSet<>();
        for (String name : lastSections.keySet()) {
            nodeKeys.add(EngineNames.nodeKey(name));
        }
        Set<ClusterKey> namedLikeANode = new HashSet<>();
        for (ClusterKey key : membersByKey.keySet()) {
            if (nodeKeys.contains(key.value())) {
                namedLikeANode.add(key);
            }
        }
        return new ClusterIndex(membersByKey, Map.copyOf(nameByKey), Set.copyOf(namedLikeANode));
    }

    /** Every cluster's name, in order of first mention. */
    public List<String> names() {
        return names;
    }

    /** The name a cluster is shown with, from any spelling, or {@code null} if there is none. */
    public String name(String anySpelling) {
        return nameByKey.get(new ClusterKey(anySpelling));
    }

    /** A cluster's members in file order, from any spelling; empty if there is no such cluster. */
    public List<String> members(String cluster) {
        return membersByKey.getOrDefault(new ClusterKey(cluster), List.of());
    }

    /** The name of the cluster a node belongs to, or {@code null} if it is loose or unknown. */
    public String clusterOf(String node) {
        return clusterByNode.get(node);
    }

    /**
     * Whether a node anywhere in the model has this cluster's name, ignoring case, from any
     * spelling of the cluster; {@code false} if there is no such cluster.
     */
    public boolean sharesANodeName(String cluster) {
        return namedLikeANode.contains(new ClusterKey(cluster));
    }

    public boolean isEmpty() {
        return names.isEmpty();
    }

    @Override
    public boolean equals(Object obj) {
        if (this == obj) return true;
        if (obj == null || getClass() != obj.getClass()) return false;

        ClusterIndex other = (ClusterIndex) obj;
        return names.equals(other.names) && membersByKey.equals(other.membersByKey)
                && namedLikeANode.equals(other.namedLikeANode);
    }

    @Override
    public int hashCode() {
        return 31 * (31 * names.hashCode() + membersByKey.hashCode()) + namedLikeANode.hashCode();
    }
}
