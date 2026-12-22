package com.kalix.ide.windows;

import com.kalix.ide.components.JCheckboxTree;
import com.kalix.ide.flowviz.VisualizationTabManager;
import com.kalix.ide.flowviz.data.DataSet;
import com.kalix.ide.flowviz.data.RunSeries;
import com.kalix.ide.flowviz.data.RunSource;
import com.kalix.ide.flowviz.data.SeriesRef;
import com.kalix.ide.flowviz.data.SourceRef;
import com.kalix.ide.managers.TimeSeriesRequestManager;
import com.kalix.ide.runs.Run;
import com.kalix.ide.runs.RunId;
import com.kalix.ide.runs.RunListener;
import com.kalix.ide.runs.RunRegistry;
import com.kalix.ide.runs.RunState;

import javax.swing.tree.DefaultMutableTreeNode;
import javax.swing.tree.DefaultTreeModel;
import javax.swing.tree.TreePath;
import java.util.ArrayList;
import java.util.Collections;
import java.util.HashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.function.BiConsumer;
import java.util.function.Consumer;

/**
 * Shows the registry's runs under "Current runs" in {@link RunManager}'s source tree. It
 * is a view of {@link RunRegistry} (ADR-0037 §6): it adds a node when a run is launched,
 * repaints it when the run changes, and drops it when the run is removed. It discovers
 * nothing and holds no copy of a run's name or state.
 *
 * <p>What the window owns follows from those events here: a run that finishes is offered
 * to {@link LastRunTracker}, and a removed run's plotted series and cached results are
 * purged. All methods are EDT-only, as the registry's events are.</p>
 */
class RunTreeController implements RunListener {

    private final RunManager window;
    private final RunRegistry runRegistry;
    private final JCheckboxTree timeseriesSourceTree;
    private final DefaultTreeModel treeModel;
    private final DefaultMutableTreeNode currentRunsNode;
    private final VisualizationTabManager tabManager;
    private final DataSet plotDataSet;
    private final TimeSeriesRequestManager timeSeriesRequestManager;
    private final LastRunTracker lastRunTracker;
    // Told of each renamed run's source.
    private final Consumer<SourceRef> sourceRenamed;
    // Told of each removed run and its last display name.
    private final BiConsumer<SourceRef, String> sourceRemoved;

    private final Map<RunId, DefaultMutableTreeNode> nodes = new HashMap<>();

    RunTreeController(RunManager window,
                      RunRegistry runRegistry,
                      JCheckboxTree timeseriesSourceTree,
                      DefaultTreeModel treeModel,
                      DefaultMutableTreeNode currentRunsNode,
                      VisualizationTabManager tabManager,
                      DataSet plotDataSet,
                      TimeSeriesRequestManager timeSeriesRequestManager,
                      LastRunTracker lastRunTracker,
                      Consumer<SourceRef> sourceRenamed,
                      BiConsumer<SourceRef, String> sourceRemoved) {
        this.window = window;
        this.runRegistry = runRegistry;
        this.timeseriesSourceTree = timeseriesSourceTree;
        this.treeModel = treeModel;
        this.currentRunsNode = currentRunsNode;
        this.tabManager = tabManager;
        this.plotDataSet = plotDataSet;
        this.timeSeriesRequestManager = timeSeriesRequestManager;
        this.lastRunTracker = lastRunTracker;
        this.sourceRenamed = sourceRenamed;
        this.sourceRemoved = sourceRemoved;
    }

    /**
     * Starts following the registry: shows the runs it already holds, oldest first, and
     * the run that is Last among them, then listens. The window can be built after runs
     * have been launched and have finished.
     */
    void attach() {
        List<Run> oldestFirst = new ArrayList<>(runRegistry.runs());
        Collections.reverse(oldestFirst);
        oldestFirst.forEach(this::runAdded);
        runRegistry.lastDone().ifPresent(lastRunTracker::rebindLast);
        runRegistry.addListener(this);
    }

    @Override
    public void runAdded(Run run) {
        DefaultMutableTreeNode node = new DefaultMutableTreeNode(run);
        int index = currentRunsNode.getChildCount();
        currentRunsNode.add(node);
        nodes.put(run.id(), node);
        // Told as an insertion, which keeps the tree's selection.
        treeModel.nodesWereInserted(currentRunsNode, new int[] {index});
        timeseriesSourceTree.expandPath(new TreePath(currentRunsNode.getPath()));
    }

    @Override
    public void runChanged(Run run, RunState previous) {
        DefaultMutableTreeNode node = nodes.get(run.id());
        if (node == null) {
            return;
        }
        treeModel.nodeChanged(node);
        if (run.state() == previous) {
            return; // progress alone
        }
        if (run.state() == RunState.DONE) {
            // The registry says which run is Last (ADR-0037 §8). A run that finishes after
            // a newer one has is not it, and Last stays where it is.
            runRegistry.lastDone()
                .filter(last -> !lastRunTracker.isLast(last))
                .ifPresent(lastRunTracker::rebindLast);
        }
        // A checked run's outputs appear when it finishes.
        if (timeseriesSourceTree.isPathChecked(new TreePath(node.getPath()))) {
            window.updateOutputsTree();
        }
    }

    /**
     * Series identity in the pool, colour map, tab selections, stats models and undo
     * history is the run's id on {@link RunSeries}, which a rename does not touch, so no
     * data structure needs propagation. The outputs tree is rebuilt so its leaf labels
     * re-render, and a repaint picks the new name up in legends and stats headers.
     */
    @Override
    public void runRenamed(Run run) {
        DefaultMutableTreeNode node = nodes.get(run.id());
        if (node == null) {
            return;
        }
        treeModel.nodeChanged(node);
        window.rebuildOutputsTree();
        tabManager.updateAllTabs(false);
        sourceRenamed.accept(new RunSource(run.id()));
    }

    @Override
    public void runRemoved(Run run) {
        DefaultMutableTreeNode node = nodes.remove(run.id());
        if (node == null) {
            return;
        }
        int index = currentRunsNode.getIndex(node);
        timeseriesSourceTree.removePath(new TreePath(node.getPath()));
        currentRunsNode.remove(node);

        purge(run);

        // Last is a standing subscription to "whichever done run is newest": if its run
        // was removed, it heals to the survivor the same rule names, silently, as when a
        // new run arrives. With no done survivor it returns to the state before any run.
        if (lastRunTracker.isLast(run)) {
            runRegistry.lastDone().ifPresentOrElse(lastRunTracker::rebindLast, lastRunTracker::clearLast);
        }

        treeModel.nodesWereRemoved(currentRunsNode, new int[] {index}, new Object[] {node});

        // After the tree has finished changing: the derived series of a removed run go
        // with it, and deleting them rebuilds the outputs tree.
        sourceRemoved.accept(new RunSource(run.id()), run.name());
    }

    /**
     * Selects and checks {@code run}, so its outputs are shown. Expands the tree, selects
     * the run node (visual focus only; selection drives nothing), and checks it. The check
     * goes through the normal check-change event, so
     * {@code RunManager.onSourceTreeCheckedChanged} does everything a user click would.
     */
    void selectRun(Run run) {
        DefaultMutableTreeNode node = nodes.get(run.id());
        if (node == null) {
            return;
        }
        TreePath path = new TreePath(node.getPath());
        timeseriesSourceTree.expandPath(new TreePath(currentRunsNode.getPath()));
        timeseriesSourceTree.setSelectionPath(path);
        timeseriesSourceTree.addCheckedPaths(List.of(path));
        timeseriesSourceTree.scrollPathToVisible(path);
    }

    /**
     * Scrubs a removed run's data everywhere outside the source tree: the shared
     * {@code plotDataSet} pool, slot assignments, every tab's selections, and both
     * levels of the fetch cache. Without it a day of modelling retains every removed
     * run's series (multi-decade double[]s) until application exit.
     */
    private void purge(Run run) {
        // The pool holds only what has loaded: a selected series still loading, failed, or
        // restored by undo before its refetch is in a tab's selection alone.
        Set<SeriesRef> candidates = new LinkedHashSet<>(plotDataSet.getSeriesRefs());
        candidates.addAll(tabManager.getAllSelectedSeriesAcrossTabs());
        List<SeriesRef> refs = new ArrayList<>();
        for (SeriesRef ref : candidates) {
            if (ref instanceof RunSeries runSeries && runSeries.runId().equals(run.id())) {
                refs.add(ref);
            }
        }
        // Run ids are never reused, so no tab should try to restore this source again.
        window.purgeSeries(refs, new RunSource(run.id()));
        timeSeriesRequestManager.clearCacheForSession(run.id().uid());
    }
}
