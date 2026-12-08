package com.kalix.ide.interaction;

import com.kalix.ide.model.ClusterCollapse;
import com.kalix.ide.model.ClusterIndex;
import com.kalix.ide.model.HydrologicalModel;
import com.kalix.ide.model.ModelChangeEvent;
import com.kalix.ide.model.ModelLink;
import com.kalix.ide.utils.ClusterKey;

import java.util.ArrayList;
import java.util.Collection;
import java.util.List;
import java.util.Set;
import java.util.concurrent.CopyOnWriteArrayList;

/**
 * Collapses and expands the map's clusters, and holds the selection to clusters.md rule 10.
 * It is the one writer of the {@link ClusterCollapse} (clusters.md, "Collapse
 * state"): each command writes it, keeps the selection to the rule and tells the listeners
 * once.
 *
 * <p>It listens to the model and never stops, so there is one per model, as there is one map
 * panel; a second would run the rule twice. The rule runs after every selection change and
 * every reparse, so undo, redo and hand edits are held to it as well as the map.</p>
 */
public final class ClusterCollapseManager {

    private final HydrologicalModel model;
    private final ClusterCollapse collapse;
    // Copy-on-write, as the model's listeners are: a listener may add a listener while it is
    // being told, which a plain list being iterated would refuse.
    private final List<Runnable> listeners = new CopyOnWriteArrayList<>();

    public ClusterCollapseManager(HydrologicalModel model, ClusterCollapse collapse) {
        this.model = model;
        this.collapse = collapse;
        model.addChangeListener(this::modelChanged);
    }

    /**
     * Runs {@code listener} once after every command but {@link #added}, whether or not the
     * state changed, and after the selection rule expands a cluster. The selection is final
     * when a listener runs.
     */
    public void addListener(Runnable listener) {
        listeners.add(listener);
    }

    /** The keys of the collapsed clusters of {@code index}: what the menu's rules are given. */
    public Set<ClusterKey> collapsedKeys(ClusterIndex index) {
        return collapse.collapsedKeys(index);
    }

    /**
     * Collapses the clusters, by any spelling. A partly selected one has its members
     * deselected, in one batch, or the selection rule would expand it straight back; a wholly
     * selected one stays selected.
     */
    public void collapse(Collection<String> clusters) {
        collapse.setCollapsed(clusters, true);
        ClusterIndex index = model.getClusters();
        List<String> deselect = new ArrayList<>();
        for (String cluster : clusters) {
            if (selection(index.members(cluster)) == Selection.SOME) {
                deselect.addAll(index.members(cluster));
            }
        }
        model.deselectNodes(deselect);
        applySelectionRule();
        changed();
    }

    /** Expands the clusters, by any spelling. Nothing is hidden, so the selection is left alone. */
    public void expand(Collection<String> clusters) {
        collapse.setCollapsed(clusters, false);
        changed();
    }

    /** Expands every cluster of the model. */
    public void expandAll() {
        expand(model.getClusters().names());
    }

    /**
     * After a Create named {@code name} that put {@code nodes} in it. A new name starts
     * collapsed, its nodes still selected; a join leaves the cluster's state alone and
     * deselects as {@link #added} does.
     *
     * @param before the clusters before the edit, read at the click: only they say whether
     *               the name is new, since the model is reparsed only later, on the event thread
     */
    public void created(ClusterIndex before, String name, Collection<String> nodes) {
        collapse.created(before, name);
        if (before.name(name) != null) {
            deselectIfJoiningUnselected(before, nodes, name);
        }
        changed();
    }

    /**
     * After a Rename of {@code oldName} to {@code newName}. A merge into another cluster is
     * treated as an {@link #added} of the members moved in (clusters.md rule 13); any other
     * rename leaves the selection alone.
     */
    public void renamed(ClusterIndex before, String oldName, String newName) {
        collapse.renamed(before, oldName, newName);
        boolean merge = before.name(newName) != null
                && !new ClusterKey(oldName).equals(new ClusterKey(newName));
        if (merge) {
            deselectIfJoiningUnselected(before, before.members(oldName), newName);
        }
        changed();
    }

    /**
     * After an Add that put {@code nodes} in {@code cluster}. If the cluster is collapsed and
     * not selected, the nodes and their selected links are deselected (clusters.md rule 15),
     * so it stays as it was and the nodes vanishing into it show the Add worked.
     */
    public void added(Collection<String> nodes, String cluster) {
        deselectIfJoiningUnselected(model.getClusters(), nodes, cluster);
    }

    /**
     * Deselects {@code nodes}, and the selected links that end at them, if {@code cluster} is
     * collapsed and not wholly selected in {@code before}.
     */
    private void deselectIfJoiningUnselected(ClusterIndex before, Collection<String> nodes, String cluster) {
        if (!collapse.isCollapsed(cluster) || selection(before.members(cluster)) == Selection.ALL) {
            return;
        }
        model.deselectNodes(nodes);
        for (ModelLink link : model.getAllLinks()) {
            if (model.isLinkSelected(link)
                    && (nodes.contains(link.getUpstreamTerminus())
                        || nodes.contains(link.getDownstreamTerminus()))) {
                model.deselectLink(link);
            }
        }
    }

    private void modelChanged(ModelChangeEvent event) {
        switch (event.getType()) {
            case NODE_SELECTED, NODE_DESELECTED, LINK_SELECTED, MODEL_RELOADED -> {
                if (applySelectionRule()) {
                    changed();
                }
            }
            default -> { }
        }
    }

    /**
     * Holds the selection to clusters.md rule 10: expands every collapsed cluster that is
     * partly selected, then deselects every selected link with a hidden end.
     *
     * @return whether a cluster was expanded
     */
    private boolean applySelectionRule() {
        ClusterIndex index = model.getClusters();
        List<String> partly = new ArrayList<>();
        for (String cluster : index.names()) {
            if (collapse.isCollapsed(cluster) && selection(index.members(cluster)) == Selection.SOME) {
                partly.add(cluster);
            }
        }
        collapse.setCollapsed(partly, false);
        for (ModelLink link : model.getAllLinks()) {
            if (model.isLinkSelected(link)
                    && (collapse.isHidden(link.getUpstreamTerminus(), index)
                        || collapse.isHidden(link.getDownstreamTerminus(), index))) {
                model.deselectLink(link);
            }
        }
        return !partly.isEmpty();
    }

    private enum Selection { NONE, SOME, ALL }

    /** How many of {@code members} are selected; no members counts as none. */
    private Selection selection(Collection<String> members) {
        int selected = 0;
        for (String member : members) {
            if (model.isNodeSelected(member)) {
                selected++;
            }
        }
        if (selected == 0) {
            return Selection.NONE;
        }
        return selected == members.size() ? Selection.ALL : Selection.SOME;
    }

    private void changed() {
        for (Runnable listener : listeners) {
            listener.run();
        }
    }
}
