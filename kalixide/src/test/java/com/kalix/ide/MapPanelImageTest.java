package com.kalix.ide;

import com.kalix.ide.document.ModelDocument;
import com.kalix.ide.model.ModelNode;
import com.kalix.ide.rendering.MapImage;
import com.kalix.ide.rendering.NodeLabelMode;
import org.junit.jupiter.api.Test;

import java.awt.image.BufferedImage;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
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
                new ModelNode("upstream", "inflow", -1500, 0, null),
                new ModelNode("downstream", "storage", 1500, 800, null));

        BufferedImage image = doc.getMapPanel().renderImage();

        assertTrue(image.getWidth() >= 3000 * MapImage.SCALE, "width " + image.getWidth());
        assertTrue(image.getHeight() >= 800 * MapImage.SCALE, "height " + image.getHeight());
    }

    @Test
    void aNodeWithNoPlaceOnTheMapDoesNotStopTheOthersBeingDrawn() throws MapImage.TooLargeException {
        ModelDocument placed = documentWith(new ModelNode("a", "storage", 0, 0, null));
        ModelDocument withOneLost = documentWith(
                new ModelNode("a", "storage", 0, 0, null),
                new ModelNode("lost", "storage", Double.NaN, Double.POSITIVE_INFINITY, null));

        BufferedImage image = withOneLost.getMapPanel().renderImage();

        assertArrayEquals(pixels(placed.getMapPanel().renderImage()), pixels(image));
        assertNull(documentWith(new ModelNode("lost", "storage", Double.NaN, 0, null)).getMapPanel().renderImage());
    }

    @Test
    void theImageIsOnlyTheDiagram() throws MapImage.TooLargeException {
        // The map's zoom and location readout is drawn well away from a lone node, so
        // an image that held it would be far larger than the node and its label.
        ModelDocument doc = documentWith(new ModelNode("a", "storage", 0, 0, null));

        BufferedImage image = doc.getMapPanel().renderImage();

        assertTrue(image.getWidth() < 150 * MapImage.SCALE, "width " + image.getWidth());
        assertTrue(image.getHeight() < 150 * MapImage.SCALE, "height " + image.getHeight());
    }

    @Test
    void selectionIsNotDrawn() throws MapImage.TooLargeException {
        ModelDocument doc = documentWith(
                new ModelNode("a", "storage", 0, 0, null),
                new ModelNode("b", "storage", 200, 100, null));
        MapPanel map = doc.getMapPanel();
        int[] unselected = pixels(map.renderImage());

        doc.getModel().selectNode("a", false);

        assertArrayEquals(unselected, pixels(map.renderImage()));
    }

    @Test
    void labelsFollowTheMapsLabelMode() throws MapImage.TooLargeException {
        ModelDocument doc = documentWith(new ModelNode("a_node_with_a_long_name", "storage", 0, 0, null));
        MapPanel map = doc.getMapPanel();
        map.setLabelMode(NodeLabelMode.NAMES);
        int named = map.renderImage().getWidth();

        map.setLabelMode(NodeLabelMode.HIDDEN);

        assertTrue(map.renderImage().getWidth() < named);
    }
}
