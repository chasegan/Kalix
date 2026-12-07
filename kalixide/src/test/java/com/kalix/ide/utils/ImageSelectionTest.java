package com.kalix.ide.utils;

import org.junit.jupiter.api.Test;

import java.awt.datatransfer.DataFlavor;
import java.awt.datatransfer.UnsupportedFlavorException;
import java.awt.image.BufferedImage;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertSame;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

class ImageSelectionTest {

    @Test
    void itOffersItsImageAsAnImageAndNothingElse() throws UnsupportedFlavorException {
        BufferedImage image = new BufferedImage(2, 2, BufferedImage.TYPE_INT_RGB);
        ImageSelection selection = new ImageSelection(image);

        assertArrayEquals(new DataFlavor[]{DataFlavor.imageFlavor}, selection.getTransferDataFlavors());
        assertTrue(selection.isDataFlavorSupported(DataFlavor.imageFlavor));
        assertSame(image, selection.getTransferData(DataFlavor.imageFlavor));
        assertFalse(selection.isDataFlavorSupported(DataFlavor.stringFlavor));
        assertThrows(UnsupportedFlavorException.class, () -> selection.getTransferData(DataFlavor.stringFlavor));
    }
}
