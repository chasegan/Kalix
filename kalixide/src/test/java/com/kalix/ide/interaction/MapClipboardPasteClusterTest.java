package com.kalix.ide.interaction;

import com.kalix.ide.MapPanel;
import com.kalix.ide.document.ModelDocument;
import com.kalix.ide.model.HydrologicalModel;
import org.junit.jupiter.api.Test;

import javax.swing.SwingUtilities;
import java.lang.reflect.InvocationTargetException;
import java.util.List;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * A paste keeps each node's {@code #@cluster} line, so the node joins or recreates that
 * cluster, and expands every cluster it pastes into and no other, so the pasted nodes can
 * be seen (clusters.md rule 16): through the map's Cut, Copy and Paste key actions, and the
 * reading of the pasted sections' {@code #@cluster} lines.
 */
class MapClipboardPasteClusterTest {

    private static final String MODEL = """
            [node.x]
            type = gauge
            loc = 0, 100

            #@cluster = north
            [node.n1]
            type = gauge
            loc = 100, 100

            #@cluster = north
            [node.n2]
            type = gauge
            loc = 140, 100
            """;

    /** Runs a test on the event thread, where the editor queues its reparse. */
    private static void onEdt(Runnable test) {
        try {
            SwingUtilities.invokeAndWait(test);
        } catch (InvocationTargetException e) {
            if (e.getCause() instanceof Error error) throw error;
            throw new RuntimeException(e.getCause());
        } catch (InterruptedException e) {
            throw new RuntimeException(e);
        }
    }

    private static ClipboardEntry.NodeSectionData section(String text) {
        return new ClipboardEntry.NodeSectionData("a", text, 0, 0, 0);
    }

    /**
     * Copies or cuts {@code nodes} from {@code text}, then pastes with north collapsed.
     * Selecting part of north expands it (rule 10), so it is collapsed again before the paste.
     */
    private static void copyAndPaste(String text, List<String> nodes, boolean cut, ModelDocument document) {
        HydrologicalModel model = document.getModel();
        MapPanel panel = document.getMapPanel();
        document.getEditor().getTextArea().setText(text);
        model.parseFromIniText(text);
        panel.getClusterCollapse().setCollapsed(List.of("north"), true);
        model.selectNodes(nodes);
        panel.getActionMap().get(cut ? "map.cut" : "map.copy").actionPerformed(null);
        model.clearSelection();
        panel.getClusterCollapse().setCollapsed(List.of("north"), true);
        panel.getActionMap().get("map.paste").actionPerformed(null);
    }

    @Test
    void aPasteIntoACollapsedClusterExpandsIt() {
        ModelDocument document = new ModelDocument();
        onEdt(() -> {
            copyAndPaste(MODEL, List.of("n1"), false, document);

            assertTrue(document.getEditor().getTextArea().getText().contains("[node.n1_"), "pasted");
            assertFalse(document.getMapPanel().getClusterCollapse().isCollapsed("north"), "expanded to show it");
        });
    }

    @Test
    void aCutThenPasteRecreatesTheNodeInItsCluster() {
        ModelDocument document = new ModelDocument();
        onEdt(() -> {
            copyAndPaste(MODEL, List.of("n1"), true, document);

            String after = document.getEditor().getTextArea().getText();
            assertTrue(after.contains("#@cluster = north\n[node.n1]\n"), after);
            document.getModel().parseFromIniText(after);
            assertEquals("north", document.getModel().getNode("n1").getCluster());
            assertFalse(document.getMapPanel().getClusterCollapse().isCollapsed("north"), "expanded to show it");
        });
    }

    @Test
    void aCutOfAWholeClusterThenPasteRecreatesItExpanded() {
        ModelDocument document = new ModelDocument();
        onEdt(() -> {
            copyAndPaste(MODEL, List.of("n1", "n2"), true, document);

            document.getModel().parseFromIniText(document.getEditor().getTextArea().getText());
            assertEquals(List.of("n1", "n2"), document.getModel().getClusters().members("north"));
            assertFalse(document.getMapPanel().getClusterCollapse().isCollapsed("north"),
                    "a recreated cluster would otherwise come back collapsed");
        });
    }

    @Test
    void aPasteSpellingTheClusterDifferentlyExpandsIt() {
        ModelDocument document = new ModelDocument();
        onEdt(() -> {
            copyAndPaste(MODEL.replace("#@cluster = north\n[node.n2]", "#@cluster = NORTH\n[node.n2]"),
                    List.of("n2"), false, document);

            assertTrue(document.getEditor().getTextArea().getText().contains("#@cluster = NORTH\n[node.n2_"), "pasted");
            assertFalse(document.getMapPanel().getClusterCollapse().isCollapsed("north"));
        });
    }

    @Test
    void aPasteWithNoClusterLeavesCollapsedClustersAlone() {
        ModelDocument document = new ModelDocument();
        onEdt(() -> {
            copyAndPaste(MODEL, List.of("x"), false, document);

            assertTrue(document.getEditor().getTextArea().getText().contains("[node.x_"), "pasted");
            assertTrue(document.getMapPanel().getClusterCollapse().isCollapsed("north"));
        });
    }

    @Test
    void theClustersNamedAreReadOnceEachInOrder() {
        assertEquals(List.of("north", "south"), MapClipboardManager.pastedClusters(List.of(
                section("#@cluster = north\n[node.a]\ntype = gauge"),
                section("#@cluster = south\r\n[node.b]"),
                section("#@cluster = north\n[node.c]"))));
    }

    @Test
    void theLastClusterLineCountsAndALooseNodeNamesNone() {
        assertEquals(List.of("second"), MapClipboardManager.pastedClusters(List.of(
                section("#@cluster = first\n#@cluster = second\n[node.a]"),
                section("#@aka = A\n[node.b]"))));
    }

    @Test
    void aLineBelowTheHeaderOrAnInvalidNameNamesNoClusterAsForTheParser() {
        assertEquals(List.of(), MapClipboardManager.pastedClusters(List.of(
                section("[node.a]\ntype = gauge\n#@cluster = stray\nloc = 0, 0"),
                section("#@cluster = not a name\n[node.b]"))));
    }
}
