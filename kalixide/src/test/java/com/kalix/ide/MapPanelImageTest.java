package com.kalix.ide;

import com.kalix.ide.constants.UIConstants;
import com.kalix.ide.document.ModelDocument;
import com.kalix.ide.model.ModelLink;
import com.kalix.ide.model.ModelNode;
import com.kalix.ide.rendering.MapImage;
import com.kalix.ide.rendering.NodeLabelMode;
import org.junit.jupiter.api.Test;

import java.awt.Color;
import java.awt.image.BufferedImage;
import java.util.Arrays;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** The image of a map's whole diagram (#550). */
class MapPanelImageTest {

    private static ModelDocument documentWith(ModelNode... nodes) {
        ModelDocument doc = new ModelDocument();
        for (ModelNode node : nodes) {
            doc.getModel().addNode(node);
        }
        return doc;
    }

    private static int[] pixels(BufferedImage image) {
        return image.getRGB(0, 0, image.getWidth(), image.getHeight(), null, 0, image.getWidth());
    }

    @Test
    void aModelWithNoNodesHasNoImage() throws MapImage.TooLargeException {
        assertNull(new ModelDocument().getMapPanel().renderImage());
    }

    @Test
    void theImageSpansEveryNodeWhateverTheMapShows() throws MapImage.TooLargeException {
        // The map has never been laid out, so it shows nothing at all.
        ModelDocument doc = documentWith(
                new ModelNode("upstream", "inflow", -1500, 0, null, null),
                new ModelNode("downstream", "storage", 1500, 800, null, null));

        BufferedImage image = doc.getMapPanel().renderImage().image();

        assertTrue(image.getWidth() >= 3000 * MapImage.SCALE, "width " + image.getWidth());
        assertTrue(image.getHeight() >= 800 * MapImage.SCALE, "height " + image.getHeight());
    }

    @Test
    void aNodeWithNoPlaceOnTheMapDoesNotStopTheOthersBeingDrawn() throws MapImage.TooLargeException {
        ModelDocument placed = documentWith(new ModelNode("a", "storage", 0, 0, null, null));
        ModelDocument withOneLost = documentWith(
                new ModelNode("a", "storage", 0, 0, null, null),
                new ModelNode("lost", "storage", Double.NaN, Double.POSITIVE_INFINITY, null, null));

        BufferedImage image = withOneLost.getMapPanel().renderImage().image();

        assertArrayEquals(pixels(placed.getMapPanel().renderImage().image()), pixels(image));
        assertNull(documentWith(new ModelNode("lost", "storage", Double.NaN, 0, null, null)).getMapPanel().renderImage());
    }

    @Test
    void theImageIsOnlyTheDiagram() throws MapImage.TooLargeException {
        // The map's zoom and location readout is drawn well away from a lone node, so
        // an image that held it would be far larger than the node and its label.
        ModelDocument doc = documentWith(new ModelNode("a", "storage", 0, 0, null, null));

        BufferedImage image = doc.getMapPanel().renderImage().image();

        assertTrue(image.getWidth() < 150 * MapImage.SCALE, "width " + image.getWidth());
        assertTrue(image.getHeight() < 150 * MapImage.SCALE, "height " + image.getHeight());
    }

    @Test
    void aSelectedNodeIsNotDrawnAsSelected() throws MapImage.TooLargeException {
        ModelDocument doc = documentWith(
                new ModelNode("a", "storage", 0, 0, null, null),
                new ModelNode("b", "storage", 200, 100, null, null));
        MapPanel map = doc.getMapPanel();
        int[] unselected = pixels(map.renderImage().image());

        doc.getModel().selectNode("a", false);

        assertArrayEquals(unselected, pixels(map.renderImage().image()));
    }

    @Test
    void aSelectedLinkIsNotDrawnAsSelected() throws MapImage.TooLargeException {
        ModelDocument doc = documentWith(
                new ModelNode("a", "storage", 0, 0, null, null),
                new ModelNode("b", "storage", 200, 100, null, null));
        ModelLink link = new ModelLink("a", "b", true);
        doc.getModel().addLink(link);
        MapPanel map = doc.getMapPanel();
        int[] unselected = pixels(map.renderImage().image());

        doc.getModel().selectLink(link, false);

        assertArrayEquals(unselected, pixels(map.renderImage().image()));
    }

    @Test
    void theImageIsAtTheMapsZoom() throws MapImage.TooLargeException {
        ModelDocument doc = documentWith(
                new ModelNode("a", "storage", 0, 0, null, null),
                new ModelNode("b", "storage", 1000, 0, null, null));
        MapPanel map = doc.getMapPanel();
        int before = map.renderImage().image().getWidth();

        int steps = 6;
        for (int step = 0; step < steps; step++) {
            map.zoomIn();
        }

        // The nodes stand further apart by the zoom; the nodes and labels at each end
        // are the size they were.
        double zoom = Math.pow(UIConstants.Zoom.ZOOM_FACTOR, steps);
        int grown = (int) Math.round(1000 * (zoom - 1) * MapImage.SCALE);
        assertEquals(before + grown, map.renderImage().image().getWidth(), 2 * MapImage.SCALE);
    }

    @Test
    void gridlinesAreDrawnWhenTheMapShowsThem() throws MapImage.TooLargeException {
        ModelDocument doc = documentWith(new ModelNode("a", "storage", 0, 0, null, null));
        MapPanel map = doc.getMapPanel();
        map.setShowGridlines(false);
        BufferedImage plain = map.renderImage().image();

        map.setShowGridlines(true);
        BufferedImage gridded = map.renderImage().image();

        assertEquals(plain.getWidth(), gridded.getWidth());
        assertEquals(plain.getHeight(), gridded.getHeight());
        assertFalse(Arrays.equals(pixels(plain), pixels(gridded)));
    }

    @Test
    void theBackgroundIsTheMaps() throws MapImage.TooLargeException {
        ModelDocument doc = documentWith(new ModelNode("a", "storage", 0, 0, null, null));
        MapPanel map = doc.getMapPanel();
        map.setShowGridlines(false);
        Color background = new Color(0x123456);
        map.setBackground(background);

        assertEquals(background.getRGB(), map.renderImage().image().getRGB(0, 0));
    }

    @Test
    void labelsFollowTheMapsLabelMode() throws MapImage.TooLargeException {
        ModelDocument doc = documentWith(new ModelNode("a_node_with_a_long_name", "storage", 0, 0, null, null));
        MapPanel map = doc.getMapPanel();
        map.setLabelMode(NodeLabelMode.NAMES);
        int named = map.renderImage().image().getWidth();

        map.setLabelMode(NodeLabelMode.HIDDEN);

        assertTrue(map.renderImage().image().getWidth() < named);
    }
}
