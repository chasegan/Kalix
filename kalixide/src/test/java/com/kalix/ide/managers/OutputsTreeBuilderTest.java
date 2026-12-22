package com.kalix.ide.managers;

import com.kalix.ide.runs.TestRunIds;

import com.kalix.ide.flowviz.data.LabelResolver;
import com.kalix.ide.flowviz.data.RunSeries;
import com.kalix.ide.flowviz.data.SeriesRef;
import org.junit.jupiter.api.Test;

import javax.swing.JTree;
import javax.swing.tree.DefaultMutableTreeNode;
import javax.swing.tree.DefaultTreeModel;
import javax.swing.tree.TreePath;
import java.util.ArrayList;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * Pins the split between what the outputs tree <em>shows</em> and what the checked
 * sources <em>offer</em>. The filter narrows the first and must never narrow the
 * second: RunManager prunes a tab's plotted series against
 * {@link OutputsTreeBuilder#availableRefs}, so a filter leaking into it empties the
 * plot on the next source change (#431).
 */
class OutputsTreeBuilderTest {

    /** Sources are run ids; each offers the series named in the map. */
    private static final Map<Object, List<String>> OUTPUTS = Map.of(
        1L, List.of("node.a.ds_1", "node.b.ds_1"),
        2L, List.of("node.a.ds_1"));

    private final DefaultMutableTreeNode root = new DefaultMutableTreeNode("root");
    private final DefaultTreeModel model = new DefaultTreeModel(root);
    private final JTree tree = new JTree(model);
    private final OutputsTreeBuilder builder = new OutputsTreeBuilder(
        tree,
        model,
        // Immutable, as RunManager returns for a derived series: the builder must not sort in place.
        source -> OUTPUTS.getOrDefault(source, List.of()),
        String::compareTo,
        (seriesName, source) -> new RunSeries(TestRunIds.of(((Long) source).intValue()), seriesName),
        new LabelResolver() {
            @Override public String labelFor(SeriesRef ref) { return ref.toString(); }
            @Override public String sourceLabel(SeriesRef ref) {
                return "Run_" + TestRunIds.numberOf(((RunSeries) ref).runId());
            }
        });

    private void filter(String text) throws SeriesFilter.SyntaxException {
        builder.setFilter(SeriesFilter.parse(text));
    }

    private DefaultMutableTreeNode onlyChild() {
        assertEquals(1, root.getChildCount(), "the tree should hold one row");
        return (DefaultMutableTreeNode) root.getChildAt(0);
    }

    private Set<SeriesRef> refsInTree() {
        Set<SeriesRef> refs = new HashSet<>();
        var nodes = root.depthFirstEnumeration();
        while (nodes.hasMoreElements()) {
            Object userObject = ((DefaultMutableTreeNode) nodes.nextElement()).getUserObject();
            if (userObject instanceof OutputsTreeBuilder.SeriesLeafNode leaf) {
                refs.add(leaf.ref);
            }
        }
        return refs;
    }

    @Test
    void availableRefsMatchTheUnfilteredTree() {
        builder.updateTree(List.of(1L, 2L));

        assertEquals(
            Set.of(new RunSeries(TestRunIds.of(1), "node.a.ds_1"), new RunSeries(TestRunIds.of(1), "node.b.ds_1"),
                   new RunSeries(TestRunIds.of(2), "node.a.ds_1")),
            builder.availableRefs(List.of(1L, 2L)));
        assertEquals(refsInTree(), builder.availableRefs(List.of(1L, 2L)));
    }

    @Test
    void filterNarrowsTheTreeButNotWhatSourcesOffer() throws Exception {
        filter("nomatch");
        builder.updateTree(List.of(1L, 2L));
        assertTrue(refsInTree().isEmpty(), "filter should have hidden every series");
        assertEquals(OutputsTreeBuilder.NO_MATCH_MESSAGE, onlyChild().getUserObject());
        assertTrue(OutputsTreeBuilder.isSpecialMessageNode(onlyChild()));

        filter("nomatch");
        builder.updateTree(List.of(1L));
        assertEquals(OutputsTreeBuilder.NO_MATCH_MESSAGE, onlyChild().getUserObject(), "single-source tree");

        filter("node.b");  // matches across tree levels
        builder.updateTree(List.of(1L, 2L));
        assertEquals(Set.of(new RunSeries(TestRunIds.of(1), "node.b.ds_1")), refsInTree());

        // Hidden series are still offered — this is what keeps them plotted.
        assertEquals(3, builder.availableRefs(List.of(1L, 2L)).size());
    }

    @Test
    void filterMatchesSourceLabelsAndExcludes() throws Exception {
        filter("Run_2");
        builder.updateTree(List.of(1L, 2L));
        assertEquals(Set.of(new RunSeries(TestRunIds.of(2), "node.a.ds_1")), refsInTree());

        filter("!Run_2");
        builder.updateTree(List.of(1L, 2L));
        assertEquals(Set.of(new RunSeries(TestRunIds.of(1), "node.a.ds_1"), new RunSeries(TestRunIds.of(1), "node.b.ds_1")),
                     refsInTree());

        filter("node.*.ds_1 !a");
        builder.updateTree(List.of(1L, 2L));
        assertEquals(Set.of(new RunSeries(TestRunIds.of(1), "node.b.ds_1")), refsInTree());

        builder.setFilter(SeriesFilter.NONE);
        builder.updateTree(List.of(1L, 2L));
        assertEquals(3, refsInTree().size());
    }

    @Test
    void uncheckedSourcesOfferNothing() {
        assertEquals(Set.of(new RunSeries(TestRunIds.of(2), "node.a.ds_1")), builder.availableRefs(List.of(2L)));
        assertTrue(builder.availableRefs(List.of()).isEmpty());
    }

    @Test
    void rebuildKeepsCollapsedFolders() {
        builder.updateTree(List.of(1L, 2L));
        TreePath b = pathTo("node", "b");
        tree.collapsePath(b);

        builder.updateTree(List.of(1L, 2L));

        assertFalse(tree.isExpanded(pathTo("node", "b")), "b should stay collapsed");
        assertTrue(tree.isExpanded(pathTo("node", "a")), "a should stay expanded");
    }

    @Test
    void singleSourceWithImmutableNamesBuilds() {
        builder.updateTree(List.of(1L));
        assertEquals(Set.of(new RunSeries(TestRunIds.of(1), "node.a.ds_1"), new RunSeries(TestRunIds.of(1), "node.b.ds_1")),
            refsInTree());
    }

    private TreePath pathTo(String... names) {
        DefaultMutableTreeNode node = root;
        for (String name : names) {
            DefaultMutableTreeNode next = null;
            for (int i = 0; i < node.getChildCount() && next == null; i++) {
                DefaultMutableTreeNode child = (DefaultMutableTreeNode) node.getChildAt(i);
                if (name.equals(child.toString())) {
                    next = child;
                }
            }
            if (next == null) {
                throw new AssertionError("No node " + name + " under " + node);
            }
            node = next;
        }
        return new TreePath(node.getPath());
    }

    @Test
    void aSeriesNamedInAnotherCaseByAnotherRunIsOneSeriesShownAsFirstSeen() {
        Map<Object, List<String>> outputs = Map.of(1L, List.of("node.a.ds_1"), 2L, List.of("Node.A.ds_1"));
        DefaultMutableTreeNode caseRoot = new DefaultMutableTreeNode("root");
        DefaultTreeModel caseModel = new DefaultTreeModel(caseRoot);
        OutputsTreeBuilder caseBuilder = new OutputsTreeBuilder(new JTree(caseModel), caseModel,
            source -> outputs.getOrDefault(source, List.of()),
            String::compareTo,
            (seriesName, source) -> new RunSeries(TestRunIds.of(((Long) source).intValue()), seriesName),
            new LabelResolver() {
                @Override public String labelFor(SeriesRef ref) { return ref.toString(); }
                @Override public String sourceLabel(SeriesRef ref) {
                return "Run_" + TestRunIds.numberOf(((RunSeries) ref).runId());
            }
            });

        caseBuilder.updateTree(List.of(1L, 2L));

        assertEquals(1, caseRoot.getChildCount(), "one 'node' branch");
        DefaultMutableTreeNode node = (DefaultMutableTreeNode) caseRoot.getChildAt(0);
        assertEquals("node", node.getUserObject());
        DefaultMutableTreeNode a = (DefaultMutableTreeNode) node.getChildAt(0);
        assertEquals(1, node.getChildCount(), "one 'a' branch");
        DefaultMutableTreeNode parent = (DefaultMutableTreeNode) a.getChildAt(0);
        assertTrue(parent.getUserObject() instanceof OutputsTreeBuilder.SeriesParentNode);
        Set<SeriesRef> children = new HashSet<>();
        for (int i = 0; i < parent.getChildCount(); i++) {
            Object leaf = ((DefaultMutableTreeNode) parent.getChildAt(i)).getUserObject();
            children.add(((OutputsTreeBuilder.SeriesLeafNode) leaf).ref);
        }
        assertEquals(Set.of(new RunSeries(TestRunIds.of(1), "node.a.ds_1"), new RunSeries(TestRunIds.of(2), "Node.A.ds_1")), children,
            "each run's series is fetched as that run names it");
    }

    @Test
    void aSourceHoldingOneNameInTwoCasesShowsBoth() {
        Map<Object, List<String>> outputs = Map.of(1L, List.of("flow", "Flow"));
        DefaultMutableTreeNode caseRoot = new DefaultMutableTreeNode("root");
        DefaultTreeModel caseModel = new DefaultTreeModel(caseRoot);
        OutputsTreeBuilder caseBuilder = new OutputsTreeBuilder(new JTree(caseModel), caseModel,
            source -> outputs.getOrDefault(source, List.of()),
            String::compareTo,
            (seriesName, source) -> new RunSeries(TestRunIds.of(((Long) source).intValue()), seriesName),
            new LabelResolver() {
                @Override public String labelFor(SeriesRef ref) { return ref.toString(); }
                @Override public String sourceLabel(SeriesRef ref) {
                return "Run_" + TestRunIds.numberOf(((RunSeries) ref).runId());
            }
            });

        caseBuilder.updateTree(List.of(1L, 2L));

        // A dataset may hold columns that differ only in case: each stays plottable
        Set<SeriesRef> leaves = new HashSet<>();
        for (int i = 0; i < caseRoot.getChildCount(); i++) {
            Object leaf = ((DefaultMutableTreeNode) caseRoot.getChildAt(i)).getUserObject();
            assertTrue(leaf instanceof OutputsTreeBuilder.SeriesLeafNode, "a leaf, not a multi-source parent");
            leaves.add(((OutputsTreeBuilder.SeriesLeafNode) leaf).ref);
        }
        assertEquals(Set.of(new RunSeries(TestRunIds.of(1), "flow"), new RunSeries(TestRunIds.of(1), "Flow")), leaves);
        assertEquals(2, caseRoot.getChildCount());
    }
}
