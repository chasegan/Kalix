package com.kalix.ide.managers;

import com.kalix.ide.flowviz.data.LabelResolver;
import com.kalix.ide.flowviz.data.SeriesRef;
import com.kalix.ide.utils.Name;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import javax.swing.JTree;
import javax.swing.tree.DefaultMutableTreeNode;
import javax.swing.tree.DefaultTreeModel;
import javax.swing.tree.TreePath;
import java.util.ArrayList;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.function.BiFunction;
import java.util.function.Function;
import java.util.stream.Collectors;

/**
 * Builds and updates the timeseries tree (left-bottom panel) in RunManager.
 *
 * <h2>Tree Structure</h2>
 * Series names are dot-delimited (e.g., "node.mygr4j.ds_1") and displayed hierarchically:
 * <pre>
 * node
 * └── mygr4j
 *     ├── ds_1 [Last]           → SeriesLeafNode (single source)
 *     └── ds_2 [Last, Run_1]    → SeriesParentNode (multiple sources)
 *         ├── Last              → SeriesLeafNode (child)
 *         └── Run_1             → SeriesLeafNode (child)
 * </pre>
 *
 * <h2>Node Types</h2>
 * <ul>
 *   <li>{@link SeriesLeafNode} - Plottable leaf with seriesName and source reference</li>
 *   <li>{@link SeriesParentNode} - Parent when same series exists in multiple selected sources</li>
 *   <li>String nodes - Intermediate hierarchy levels (e.g., "node", "mygr4j")</li>
 * </ul>
 *
 * <h2>Rebuild Behavior</h2>
 * {@link #updateTree} does a full rebuild via {@code timeseriesTreeModel.reload()}.
 * Expansion state is preserved by recording expanded paths before rebuild and restoring after.
 * Checked state (what's plotted) is handled separately by RunManager via
 * {@code restoreTreeChecksForSeries()}, since a reload invalidates the old TreePaths.
 *
 * <h2>Data Source</h2>
 * Series names come from {@code getSeriesNamesCallback} which calls:
 * <ul>
 *   <li>For runs: {@link com.kalix.ide.cli.RunModelProgram#getOutputsGenerated()}</li>
 *   <li>For datasets: The loaded CSV/Pixie column names</li>
 * </ul>
 *
 * @see com.kalix.ide.windows.RunManager#onSourceTreeCheckedChanged
 * @see com.kalix.ide.windows.RunManager#restoreTreeChecksForSeries(Set)
 */
public class OutputsTreeBuilder {

    private static final Logger logger = LoggerFactory.getLogger(OutputsTreeBuilder.class);

    /** Placeholder shown in the outputs tree when no run or dataset is selected. */
    public static final String SELECT_SOURCES_MESSAGE = "Select one or more datasets";
    /** Shown when the filter is valid but no series of the checked sources matches it. */
    static final String NO_MATCH_MESSAGE = "No series match the filter";

    // Tree components
    private final JTree timeseriesTree;
    private final DefaultTreeModel timeseriesTreeModel;

    // Dependencies (callbacks to RunManager)
    private final Function<Object, List<String>> getSeriesNamesCallback;  // Gets series from a Run, LastRunAlias or LoadedDatasetInfo
    private final BiFunction<String, String, Integer> naturalCompareCallback;  // Natural sorting function
    private final BiFunction<String, Object, SeriesRef> refForSource;  // (seriesName, source) → SeriesRef
    private final LabelResolver labelResolver;  // Projects refs to display labels

    // Filter state
    private SeriesFilter filter = SeriesFilter.NONE;
    private List<TreePath> preFilterExpansionState = null;

    /**
     * Creates a new OutputsTreeBuilder.
     *
     * @param timeseriesTree The JTree to update
     * @param timeseriesTreeModel The tree's model
     * @param getSeriesNamesCallback Function to get series names from a source (Run, LastRunAlias or LoadedDatasetInfo)
     * @param naturalCompareCallback Function for natural string comparison
     */
    public OutputsTreeBuilder(
            JTree timeseriesTree,
            DefaultTreeModel timeseriesTreeModel,
            Function<Object, List<String>> getSeriesNamesCallback,
            BiFunction<String, String, Integer> naturalCompareCallback,
            BiFunction<String, Object, SeriesRef> refForSource,
            LabelResolver labelResolver) {
        this.timeseriesTree = timeseriesTree;
        this.timeseriesTreeModel = timeseriesTreeModel;
        this.getSeriesNamesCallback = getSeriesNamesCallback;
        this.naturalCompareCallback = naturalCompareCallback;
        this.refForSource = refForSource;
        this.labelResolver = labelResolver;
    }

    /**
     * Sets the filter. When active, only series it matches, and their ancestors,
     * are shown after rebuild.
     */
    public void setFilter(SeriesFilter filter) {
        this.filter = (filter == null) ? SeriesFilter.NONE : filter;
    }

    /** Whether the tree is currently narrowed by a filter. */
    public boolean isFiltered() {
        return filter.isActive();
    }

    /**
     * Updates the tree with the selected sources (runs, derived series and/or datasets).
     * Automatically handles single vs multi-source tree strategies.
     */
    public void updateTree(List<Object> sources) {
        if (sources.isEmpty()) {
            showEmptyTree(SELECT_SOURCES_MESSAGE);
            return;
        }

        updateTreeForSources(sources);
    }

    /**
     * Every series the given sources offer, as refs — what an unfiltered tree built
     * from them would hold as leaves. Deliberately blind to the filter: the filter
     * decides what the tree <em>shows</em>, never what the sources <em>offer</em>, so
     * callers pruning a tab's series must ask this rather than search the visible tree
     * (a series hidden by the filter is still offered, and must stay plotted).
     */
    public Set<SeriesRef> availableRefs(List<Object> sources) {
        Set<SeriesRef> refs = new HashSet<>();
        for (Object source : sources) {
            List<String> seriesNames = getSeriesNamesCallback.apply(source);
            if (seriesNames == null) continue;
            for (String seriesName : seriesNames) {
                SeriesRef ref = refForSource.apply(seriesName, source);
                if (ref != null) {
                    refs.add(ref);
                }
            }
        }
        return refs;
    }

    /**
     * Shows an empty tree with a message.
     */
    public void showEmptyTree(String message) {
        DefaultMutableTreeNode root = (DefaultMutableTreeNode) timeseriesTreeModel.getRoot();
        root.removeAllChildren();
        root.add(new DefaultMutableTreeNode(message));
        timeseriesTreeModel.reload();
    }

    /**
     * Updates the timeseries tree for the selected sources.
     * Series available in multiple sources become parent nodes with source children.
     * Series available in only one source become simple leaf nodes.
     */
    private void updateTreeForSources(List<Object> sources) {
        // Remember current expansion state
        List<TreePath> expandedPaths = new ArrayList<>();
        for (int i = 0; i < timeseriesTree.getRowCount(); i++) {
            TreePath path = timeseriesTree.getPathForRow(i);
            if (timeseriesTree.isExpanded(path)) {
                expandedPaths.add(path);
            }
        }

        DefaultMutableTreeNode root = (DefaultMutableTreeNode) timeseriesTreeModel.getRoot();
        root.removeAllChildren();

        // If only one source selected, use simplified structure
        if (sources.size() == 1) {
            updateTreeSingleSource(root, sources.get(0));
        } else {
            updateTreeMultiSource(root, sources);
        }

        timeseriesTreeModel.reload();

        // Save pre-filter expansion state when first entering filter mode
        if (filter.isActive() && preFilterExpansionState == null) {
            preFilterExpansionState = new ArrayList<>(expandedPaths);
        }

        // Expansion logic
        if (filter.isActive()) {
            // Filter active - expand all to show matches in context
            for (int i = 0; i < timeseriesTree.getRowCount(); i++) {
                timeseriesTree.expandRow(i);
            }
        } else if (preFilterExpansionState != null) {
            // Filter just cleared - restore pre-filter expansion state
            for (TreePath expandedPath : preFilterExpansionState) {
                TreePath newPath = findEquivalentPath(expandedPath);
                if (newPath != null) {
                    timeseriesTree.expandPath(newPath);
                }
            }
            preFilterExpansionState = null;
        } else if (expandedPaths.isEmpty()) {
            // First time - expand all nodes
            for (int i = 0; i < timeseriesTree.getRowCount(); i++) {
                timeseriesTree.expandRow(i);
            }
        } else {
            // Restore previous expansion state
            boolean restored = false;
            for (TreePath expandedPath : expandedPaths) {
                TreePath newPath = findEquivalentPath(expandedPath);
                if (newPath != null) {
                    timeseriesTree.expandPath(newPath);
                    restored = true;
                }
            }
            // Nothing carried over (e.g. a source with unrelated names) - expand all
            if (!restored) {
                for (int i = 0; i < timeseriesTree.getRowCount(); i++) {
                    timeseriesTree.expandRow(i);
                }
            }
        }
    }

    /**
     * Populates the tree for a single source (run or dataset) using SeriesLeafNode objects.
     */
    private void updateTreeSingleSource(DefaultMutableTreeNode root, Object source) {
        List<String> seriesNames = getSeriesNamesCallback.apply(source);

        if (seriesNames != null && !seriesNames.isEmpty()) {
            List<String> shown = matchingSeries(source, seriesNames);
            if (shown.isEmpty()) {
                root.add(new DefaultMutableTreeNode(NO_MATCH_MESSAGE));
                return;
            }
            shown.sort(naturalCompareCallback::apply);
            for (String seriesName : shown) {
                // Create standalone leaf node with showSeriesName=true (shows "ds_1 [Run_1]")
                SeriesLeafNode leafNode = new SeriesLeafNode(seriesName, source, true);
                DefaultMutableTreeNode node = new DefaultMutableTreeNode(leafNode);
                addHierarchicalNodeToTree(root, seriesName, node);
            }
        } else {
            String message = getNoOutputsMessage(source);
            root.add(new DefaultMutableTreeNode(message));
        }
    }

    /**
     * Populates the tree for multiple sources (runs and/or datasets) using smart hybrid structure.
     */
    private void updateTreeMultiSource(DefaultMutableTreeNode root, List<Object> sources) {
        // Map: series name -> the sources that have it, each with its own spelling.
        // Names match ignoring case across sources, as in the model; a series is shown as
        // first seen. A second spelling within one source is a series of its own.
        Map<SeriesKey, List<SourcedName>> seriesAvailability = new LinkedHashMap<>();

        boolean anyOutputs = false;
        for (Object source : sources) {
            List<String> seriesNames = getSeriesNamesCallback.apply(source);
            if (seriesNames != null && !seriesNames.isEmpty()) {
                anyOutputs = true;
                for (String seriesName : matchingSeries(source, seriesNames)) {
                    List<SourcedName> sourced =
                        seriesAvailability.computeIfAbsent(SeriesKey.shared(seriesName), k -> new ArrayList<>());
                    if (sourced.isEmpty() || sourced.get(sourced.size() - 1).source() != source) {
                        sourced.add(new SourcedName(source, seriesName));
                    } else if (!sourced.get(sourced.size() - 1).name().equals(seriesName)) {
                        // A dataset holding Flow and flow: kept apart, under a key of its own spelling
                        seriesAvailability.computeIfAbsent(SeriesKey.ownSpelling(seriesName), k -> new ArrayList<>())
                            .add(new SourcedName(source, seriesName));
                    }
                }
            }
        }

        if (!anyOutputs) {
            root.add(new DefaultMutableTreeNode("No outputs available from selected sources"));
            return;
        }
        if (seriesAvailability.isEmpty()) {
            root.add(new DefaultMutableTreeNode(NO_MATCH_MESSAGE));
            return;
        }

        // Sort series names using natural sorting, by the spelling shown
        List<List<SourcedName>> sortedSeries = new ArrayList<>(seriesAvailability.values());
        sortedSeries.sort((a, b) -> naturalCompareCallback.apply(a.get(0).name(), b.get(0).name()));

        // Build hybrid tree structure
        for (List<SourcedName> sourcesWithSeries : sortedSeries) {
            String seriesName = sourcesWithSeries.get(0).name();

            if (sourcesWithSeries.size() == 1) {
                // Only one source has this series - create standalone leaf node
                Object singleSource = sourcesWithSeries.get(0).source();
                SeriesLeafNode leafNode = new SeriesLeafNode(seriesName, singleSource, true);
                DefaultMutableTreeNode node = new DefaultMutableTreeNode(leafNode);
                addHierarchicalNodeToTree(root, seriesName, node);
            } else {
                // Multiple sources have this series - create parent with children
                List<Object> sourceList = sourcesWithSeries.stream().map(SourcedName::source).toList();
                SeriesParentNode parentNode = new SeriesParentNode(seriesName, sourceList);
                DefaultMutableTreeNode parentTreeNode = new DefaultMutableTreeNode(parentNode);

                // Add children for each source, each fetching the series as that source names it
                for (SourcedName sourced : sourcesWithSeries) {
                    SeriesLeafNode childLeafNode = new SeriesLeafNode(sourced.name(), sourced.source(), false);
                    parentTreeNode.add(new DefaultMutableTreeNode(childLeafNode));
                }

                addHierarchicalNodeToTree(root, seriesName, parentTreeNode);
            }
        }
    }

    /**
     * What the availability map is keyed by: a series name in any case, shared by every
     * source that has it, or one exact spelling of a name kept apart from the shared one.
     */
    private record SeriesKey(Name name, String ownSpelling) {
        static SeriesKey shared(String seriesName) {
            return new SeriesKey(Name.of(seriesName), null);
        }

        static SeriesKey ownSpelling(String seriesName) {
            return new SeriesKey(Name.of(seriesName), seriesName);
        }
    }

    /** A series as one source names it. */
    private record SourcedName(Object source, String name) {
    }

    /**
     * Adds a node to the tree while preserving hierarchical structure (dot-delimited paths).
     */
    private void addHierarchicalNodeToTree(DefaultMutableTreeNode root, String seriesName, DefaultMutableTreeNode nodeToAdd) {
        String[] parts = seriesName.split("\\.");
        if (parts.length == 1) {
            // No hierarchy, add directly
            root.add(nodeToAdd);
        } else {
            // Build hierarchy
            DefaultMutableTreeNode current = root;
            for (int i = 0; i < parts.length - 1; i++) {
                DefaultMutableTreeNode child = findOrCreateChild(current, parts[i]);
                current = child;
            }
            current.add(nodeToAdd);
        }
    }

    /**
     * Finds or creates a child node with the given name.
     */
    private DefaultMutableTreeNode findOrCreateChild(DefaultMutableTreeNode parent, String childName) {
        Name wanted = Name.of(childName);
        for (int i = 0; i < parent.getChildCount(); i++) {
            DefaultMutableTreeNode child = (DefaultMutableTreeNode) parent.getChildAt(i);
            Object userObject = child.getUserObject();
            if (userObject instanceof String name && Name.of(name).equals(wanted)) {
                return child;
            }
        }
        // Not found, create new
        DefaultMutableTreeNode newChild = new DefaultMutableTreeNode(childName);
        parent.add(newChild);
        return newChild;
    }

    /**
     * Finds an equivalent path in the current tree based on node names.
     */
    private TreePath findEquivalentPath(TreePath oldPath) {
        if (oldPath == null || oldPath.getPathCount() <= 1) {
            return null;
        }

        // Build path of node names
        String[] pathNames = new String[oldPath.getPathCount() - 1]; // Skip root
        for (int i = 1; i < oldPath.getPathCount(); i++) {
            DefaultMutableTreeNode node = (DefaultMutableTreeNode) oldPath.getPathComponent(i);
            pathNames[i - 1] = node.getUserObject().toString();
        }

        // Try to find equivalent path in current tree
        DefaultMutableTreeNode currentNode = (DefaultMutableTreeNode) timeseriesTreeModel.getRoot();
        List<Object> newPathComponents = new ArrayList<>();
        newPathComponents.add(currentNode);

        for (String pathName : pathNames) {
            DefaultMutableTreeNode foundChild = null;
            for (int i = 0; i < currentNode.getChildCount(); i++) {
                DefaultMutableTreeNode child = (DefaultMutableTreeNode) currentNode.getChildAt(i);
                if (child.getUserObject().toString().equals(pathName)) {
                    foundChild = child;
                    break;
                }
            }

            if (foundChild == null) {
                return null; // Path doesn't exist in new tree
            }

            newPathComponents.add(foundChild);
            currentNode = foundChild;
        }

        return new TreePath(newPathComponents.toArray());
    }

    /**
     * Gets an appropriate message when no outputs are available.
     */
    private String getNoOutputsMessage(Object source) {
        // This is a simplified version - RunManager can customize based on RunStatus
        return "No outputs available";
    }

    /**
     * Debug helper to log tree structure.
     */
    public void logTreeStructure(DefaultMutableTreeNode node, int depth) {
        String indent = "  ".repeat(depth);
        Object userObj = node.getUserObject();
        String nodeDesc;
        if (userObj instanceof SeriesLeafNode leaf) {
            nodeDesc = "SeriesLeafNode: displayString='" + leaf + "', fullName='" + leaf.seriesName + "'";
        } else if (userObj instanceof SeriesParentNode) {
            nodeDesc = "SeriesParentNode: " + userObj;
        } else {
            nodeDesc = "String: '" + userObj + "'";
        }
        logger.info("{}└─ {}", indent, nodeDesc);

        for (int i = 0; i < node.getChildCount(); i++) {
            DefaultMutableTreeNode child = (DefaultMutableTreeNode) node.getChildAt(i);
            logTreeStructure(child, depth + 1);
        }
    }

    /**
     * Recursively collects all SeriesLeafNode objects from a tree node.
     * If the node is a leaf, adds it directly. If it's a parent, recursively collects from children.
     * This enables selecting a parent node (like "node.node9") to plot all its children.
     *
     * Top-level folder nodes (direct children of root) are NOT recursively expanded to prevent
     * accidentally plotting hundreds of series.
     */
    public void collectLeafNodes(DefaultMutableTreeNode node, List<SeriesLeafNode> leaves) {
        if (node == null) return;

        Object userObject = node.getUserObject();

        // Check if this is a SeriesLeafNode (plottable leaf)
        if (userObject instanceof SeriesLeafNode) {
            leaves.add((SeriesLeafNode) userObject);
            return;
        }

        // Check if this is a SeriesParentNode (select all children)
        if (userObject instanceof SeriesParentNode) {
            // Add all runs for this series
            for (int i = 0; i < node.getChildCount(); i++) {
                DefaultMutableTreeNode child = (DefaultMutableTreeNode) node.getChildAt(i);
                collectLeafNodes(child, leaves);
            }
            return;
        }

        // For regular folder nodes (String user objects), check depth
        if (!node.isLeaf() && userObject instanceof String) {
            // Check if this is a top-level folder (direct child of invisible root)
            DefaultMutableTreeNode root = (DefaultMutableTreeNode) timeseriesTreeModel.getRoot();
            if (node.getParent() == root) {
                // Top-level folder - don't recurse to prevent accidental mass plotting
                // User must select specific sub-folders or series
                return;
            }

            // Not top-level - recurse normally
            for (int i = 0; i < node.getChildCount(); i++) {
                DefaultMutableTreeNode child = (DefaultMutableTreeNode) node.getChildAt(i);
                collectLeafNodes(child, leaves);
            }
        }
    }

    /**
     * Check if a node represents a special message (like "No outputs available")
     */
    public static boolean isSpecialMessageNode(DefaultMutableTreeNode node) {
        String variableName = node.getUserObject().toString();
        return variableName.equals("No outputs available") ||
               variableName.equals("Outputs will appear when simulation completes") ||
               variableName.equals("No outputs available from selected runs") ||
               variableName.equals("No outputs available from selected sources") ||
               variableName.equals("No series available from this dataset") ||
               variableName.equals(NO_MATCH_MESSAGE) ||
               variableName.equals(SELECT_SOURCES_MESSAGE);
    }

    // ========== Filtering ==========

    /**
     * The series of {@code source} the filter shows (all of them, as is, when no filter is
     * active). Each is matched on its full name and the source label, so patterns can span
     * levels ({@code inflow_*.ds_1}); the label is resolved once per source.
     */
    private List<String> matchingSeries(Object source, List<String> seriesNames) {
        // Always a fresh list: the caller sorts it, and the callback's list may be
        // immutable (a derived series offers List.of) or owned by the source.
        if (!filter.isActive()) return new ArrayList<>(seriesNames);
        String sourceLabel = sourceLabelOf(source, seriesNames.get(0));
        return seriesNames.stream()
            .filter(seriesName -> filter.matches(seriesName, sourceLabel))
            .collect(Collectors.toCollection(ArrayList::new));
    }

    /**
     * The label the tree shows for {@code source}, or null for a source of unknown
     * type. Every series of a source projects to the same label, so any one of
     * its series will do; it goes through a ref so that the resolver stays the
     * only author of labels (ADR-0003 §2.3).
     */
    private String sourceLabelOf(Object source, String anySeriesName) {
        SeriesRef ref = refForSource.apply(anySeriesName, source);
        return ref == null ? null : labelResolver.sourceLabel(ref);
    }

    // ========== Inner Classes ==========

    /**
     * Extracts the last dot-delimited segment from {@code seriesName} (e.g. {@code "ds_1"}
     * from {@code "node.node9.ds_1"}). Returns the input unchanged if no dot is present.
     */
    private static String lastSegmentOf(String seriesName) {
        return seriesName.contains(".")
            ? seriesName.substring(seriesName.lastIndexOf('.') + 1)
            : seriesName;
    }

    /**
     * Represents a leaf node that is a plottable series from a specific source (run or dataset).
     *
     * <p>Non-static so it can read {@link OutputsTreeBuilder#labelResolver} from the enclosing
     * builder. Display labels are projected via the resolver (so renames are reflected
     * automatically); {@link #source} remains for callers that still need the original
     * runtime object (e.g. session lookup for run series).</p>
     */
    public class SeriesLeafNode {
        public final String seriesName;
        public final Object source;  // The source object (Run, LastRunAlias, LoadedDatasetInfo, etc.)
        public final boolean showSeriesName;  // If true, show "ds_1 [Run_1]", else just "Run_1"
        public final SeriesRef ref;  // Stable identity; consumed by RunManager and the pool

        public SeriesLeafNode(String seriesName, Object source, boolean showSeriesName) {
            this.seriesName = seriesName;
            this.source = source;
            this.showSeriesName = showSeriesName;
            this.ref = refForSource.apply(seriesName, source);
        }

        @Override
        public String toString() {
            String sourceName = labelResolver.sourceLabel(ref);
            if (showSeriesName) {
                // Standalone leaf: show "ds_1 [Run_1]" or "ds_1 [data.csv]"
                return lastSegmentOf(seriesName) + " [" + sourceName + "]";
            }
            // Child of parent node: just show "Run_1" or "data.csv"
            return sourceName;
        }
    }

    /**
     * Represents a parent node for a series available in multiple sources (runs and/or datasets).
     *
     * <p>Non-static so it can read {@link OutputsTreeBuilder#labelResolver} from the enclosing
     * builder. The per-source refs are pre-computed so the display projection is just a
     * map over {@link LabelResolver#sourceLabel} — no reflection, no string parsing.</p>
     */
    public class SeriesParentNode {
        public final String seriesName;
        public final List<Object> sourcesWithSeries;  // List of source objects
        public final List<SeriesRef> refs;  // Refs per source, in the same order

        public SeriesParentNode(String seriesName, List<Object> sourcesWithSeries) {
            this.seriesName = seriesName;
            this.sourcesWithSeries = sourcesWithSeries;
            this.refs = sourcesWithSeries.stream()
                .map(s -> refForSource.apply(seriesName, s))
                .collect(Collectors.toList());
        }

        @Override
        public String toString() {
            String joined = refs.stream()
                .map(labelResolver::sourceLabel)
                .collect(Collectors.joining(", "));
            return lastSegmentOf(seriesName) + " [" + joined + "]";
        }
    }
}
