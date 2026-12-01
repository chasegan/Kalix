package com.kalix.ide;

import com.kalix.ide.document.ModelDocument;
import com.kalix.ide.interaction.LinkDragManager;
import com.kalix.ide.model.HydrologicalModel;
import com.kalix.ide.model.ModelNode;
import org.junit.jupiter.api.Test;

import java.awt.Point;
import java.util.List;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;

/**
 * The map's hit-tests with clusters (clusters.md, "Hit-testing"): a hidden member and its
 * links are never found, and of two overlapping shapes the one drawn on top is. At the
 * panel's starting zoom and pan, a screen point is the same as a map point.
 */
class MapPanelCollapseHitTest {

    /** Loose x at (0, 100), linked to n1 at (100, 100) in north; loose y at (300, 50) under m. */
    private static final String MODEL = """
            [node.x]
            type = gauge
            loc = 0, 100
            ds_1 = n1

            #@cluster = north
            [node.n1]
            type = gauge
            loc = 100, 100

            [node.y]
            type = gauge
            loc = 300, 50

            #@cluster = south
            [node.m]
            type = gauge
            loc = 305, 50
            """;

    private static MapPanel panel(boolean collapsed) {
        ModelDocument document = new ModelDocument();
        HydrologicalModel model = document.getModel();
        model.parseFromIniText(MODEL);
        MapPanel panel = document.getMapPanel();
        panel.getClusterCollapse().setCollapsed(List.of("north", "south"), collapsed);
        return panel;
    }

    @Test
    void aHiddenMemberIsNotFound() {
        assertNull(panel(true).getNodeAtPoint(new Point(100, 100)));
        assertEquals("n1", panel(false).getNodeAtPoint(new Point(100, 100)));
    }

    @Test
    void aLinkToAHiddenMemberIsNotFound() {
        assertNull(panel(true).getLinkAtPoint(new Point(50, 100)));
        assertNotNull(panel(false).getLinkAtPoint(new Point(50, 100)));
    }

    @Test
    void ofTwoOverlappingShapesTheOneOnTopIsFound() {
        // m is in a cluster, so its layer is drawn after loose y's; both reach (302, 50).
        assertEquals("m", panel(false).getNodeAtPoint(new Point(302, 50)));
        assertEquals("y", panel(true).getNodeAtPoint(new Point(302, 50)), "with m hidden, y");
    }

    @Test
    void ofTwoOverlappingLooseNodesTheOneDrawnLaterIsFound() {
        ModelDocument document = new ModelDocument();
        HydrologicalModel model = document.getModel();
        model.parseFromIniText(MODEL + "\n[node.z]\ntype = gauge\nloc = 302, 50\n");
        // South's m reaches the point too; collapsed, it is hidden and can't win.
        document.getMapPanel().getClusterCollapse().setCollapsed(List.of("south"), true);
        // Loose nodes are drawn in the model's node order, so the later of y and z is on top.
        List<String> drawn = model.getAllNodes().stream().map(ModelNode::getName)
                .filter(name -> name.equals("y") || name.equals("z")).toList();

        assertEquals(drawn.getLast(), document.getMapPanel().getNodeAtPoint(new Point(301, 50)));
    }

    @Test
    void ofTwoOverlappingExpandedClustersTheOneDrawnLaterIsFound() {
        ModelDocument document = new ModelDocument();
        // East is first mentioned after south, so its layer is drawn over south's.
        document.getModel().parseFromIniText(MODEL + "\n#@cluster = east\n[node.e]\ntype = gauge\nloc = 306, 50\n");
        document.getMapPanel().getClusterCollapse().setCollapsed(List.of("north", "south", "east"), false);

        assertEquals("e", document.getMapPanel().getNodeAtPoint(new Point(305, 50)));
    }

    @Test
    void aHiddenMemberOffersNoLinkRing() {
        assertNull(ringAt(true, new Point(100, 100)));
        assertEquals("n1", ringAt(false, new Point(100, 100)));
    }

    private static String ringAt(boolean collapsed, Point point) {
        ModelDocument document = new ModelDocument();
        document.getModel().parseFromIniText(MODEL);
        MapPanel panel = document.getMapPanel();
        panel.getClusterCollapse().setCollapsed(List.of("north", "south"), collapsed);
        return new LinkDragManager(panel, document.getModel(), null, null).ringNodeAt(point);
    }
}
