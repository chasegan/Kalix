package com.kalix.ide;

import com.kalix.ide.document.ModelDocument;
import com.kalix.ide.model.HydrologicalModel;
import com.kalix.ide.rendering.MapImage;
import com.kalix.ide.rendering.NodeLabelMode;
import org.junit.jupiter.api.Test;

import java.awt.event.MouseEvent;
import java.awt.event.MouseMotionListener;
import java.awt.image.BufferedImage;
import java.util.Arrays;
import java.util.List;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * Clusters in the image of a map's whole diagram: drawn as the map draws them, collapsed or
 * expanded and with or without boxes, and without what belongs to the moment (clusters.md,
 * "The diagram image").
 *
 * <p>The model: north's n1 and n2 at (0, 100) and (1000, 100), so its icon is at (500, 100).
 * At the starting zoom and pan a screen point is a map point.</p>
 */
class MapPanelImageClusterTest {

    private static final String MODEL = """
            #@cluster = north
            [node.n1]
            type = gauge
            loc = 0, 100

            #@cluster = north
            [node.n2]
            type = gauge
            loc = 1000, 100
            """;

    private final ModelDocument document = new ModelDocument();
    private final HydrologicalModel model = document.getModel();
    private final MapPanel map = document.getMapPanel();

    MapPanelImageClusterTest() {
        model.parseFromIniText(MODEL);
        map.setLabelMode(NodeLabelMode.NAMES);
        map.setShowClusterBoxes(true);
    }

    private BufferedImage image() throws MapImage.TooLargeException {
        return map.renderImage().image();
    }

    private int[] pixels() throws MapImage.TooLargeException {
        BufferedImage image = image();
        return image.getRGB(0, 0, image.getWidth(), image.getHeight(), null, 0, image.getWidth());
    }

    private void expand() {
        map.getCollapseManager().expand(List.of("north"));
    }

    private void selectEveryMember() {
        model.selectNodes(List.of("n1", "n2"));
        assertTrue(map.isClusterSelected("north"));
    }

    @Test
    void aCollapsedClusterIsDrawnAsItsIcon() throws MapImage.TooLargeException {
        // A cluster is collapsed on load. Its members stand 1000 apart, and the icon alone
        // between them is far narrower than that.
        assertTrue(map.getClusterCollapse().isCollapsed("north"));
        int collapsed = image().getWidth();

        expand();

        assertTrue(collapsed < 200 * MapImage.SCALE, "collapsed width " + collapsed);
        assertTrue(image().getWidth() >= 1000 * MapImage.SCALE, "expanded width " + image().getWidth());
    }

    @Test
    void aLinkToACollapsedClusterIsDrawnToItsIcon() throws MapImage.TooLargeException {
        // Loose x stands straight below the icon. Unlinked, then linked to n1.
        String loose = "\n[node.x]\ntype = gauge\nloc = 500, 600\n";
        model.parseFromIniText(MODEL + loose);
        int[] unlinked = pixels();

        model.parseFromIniText(MODEL + loose + "ds_1 = n1\n");
        assertEquals(1, model.getAllLinks().size());

        // The link is drawn, and to the icon above x: one drawn to n1, 500 to the left,
        // would make the image that much wider.
        assertFalse(Arrays.equals(unlinked, pixels()));
        assertTrue(image().getWidth() < 200 * MapImage.SCALE, "width " + image().getWidth());
    }

    @Test
    void anIconsNameIsDrawnWhenTheMapDrawsLabels() throws MapImage.TooLargeException {
        int named = image().getHeight();

        map.setLabelMode(NodeLabelMode.HIDDEN);

        // The name stands under the icon, so the image without it is shorter.
        assertTrue(image().getHeight() < named);
    }

    @Test
    void aBoxIsDrawnWhenTheMapShowsBoxes() throws MapImage.TooLargeException {
        expand();
        map.setShowClusterBoxes(false);
        BufferedImage plain = image();

        map.setShowClusterBoxes(true);

        // A box reaches beyond its members on every side.
        assertTrue(image().getWidth() > plain.getWidth());
        assertTrue(image().getHeight() > plain.getHeight());
    }

    @Test
    void aMemberWithNoPlaceOnTheMapDoesNotStopTheImage() throws MapImage.TooLargeException {
        // The parser reads this location as infinite. The icon and the box are placed by
        // n1 and n2 alone, so the image is as wide as it is without the third member.
        int collapsedWithout = image().getWidth();
        // It is linked to n1, and a link drawn to it would run off any image.
        model.parseFromIniText(MODEL
                + "\n#@cluster = north\n[node.lost]\ntype = gauge\nloc = 1e999, 100\nds_1 = n1\n");
        assertEquals(1, model.getAllLinks().size());
        assertEquals(3, model.getAllNodes().size());
        assertTrue(map.getClusterCollapse().isCollapsed("north"));
        int collapsed = image().getWidth();

        expand();
        int expanded = image().getWidth();
        model.parseFromIniText(MODEL);

        assertEquals(collapsedWithout, collapsed);
        assertEquals(image().getWidth(), expanded);
    }

    @Test
    void aSelectedIconIsNotDrawnAsSelected() throws MapImage.TooLargeException {
        int[] unselected = pixels();

        selectEveryMember();

        assertTrue(map.getClusterCollapse().isCollapsed("north"));
        assertArrayEquals(unselected, pixels());
    }

    @Test
    void aSelectedClustersBoxIsNotDrawnAsSelected() throws MapImage.TooLargeException {
        expand();
        int[] unselected = pixels();

        selectEveryMember();

        assertArrayEquals(unselected, pixels());
    }

    @Test
    void anIconsNameIsNotShownByTheMouseOverIt() throws MapImage.TooLargeException {
        // With labels hidden the map shows an icon's name only under the mouse.
        map.setLabelMode(NodeLabelMode.HIDDEN);
        int[] away = pixels();

        MouseEvent move = new MouseEvent(map, MouseEvent.MOUSE_MOVED, 0, 0, 500, 100, 0, false);
        for (MouseMotionListener listener : map.getMouseMotionListeners()) {
            listener.mouseMoved(move);
        }

        assertEquals("north", map.getHoveredClusterName());
        assertArrayEquals(away, pixels());
    }
}
