package com.kalix.ide.interaction;

import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

import javax.imageio.ImageIO;
import java.awt.image.BufferedImage;
import java.io.IOException;
import java.nio.file.AccessDeniedException;
import java.nio.file.Files;
import java.nio.file.NoSuchFileException;
import java.nio.file.Path;
import java.util.List;
import java.util.stream.Stream;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

class MapImageActionsTest {

    private static BufferedImage image(int width, int height) {
        BufferedImage image = new BufferedImage(width, height, BufferedImage.TYPE_INT_RGB);
        image.setRGB(1, 1, 0xFF8040);
        return image;
    }

    private static List<String> names(Path folder) throws IOException {
        try (Stream<Path> files = Files.list(folder)) {
            return files.map(file -> file.getFileName().toString()).sorted().toList();
        }
    }

    @Test
    void onlyAPngNameIsSavedAsAPng() {
        assertTrue(MapImageActions.isPng("diagram.png"));
        assertTrue(MapImageActions.isPng("Diagram.PNG"));
        assertFalse(MapImageActions.isPng("diagram.jpg"));
        assertFalse(MapImageActions.isPng("diagram"));
    }

    @Test
    void theImageIsWrittenAsAPngAndNothingElseIsLeft(@TempDir Path folder) throws IOException {
        Path file = folder.resolve("diagram.png");

        MapImageActions.writePng(image(4, 3), file);

        BufferedImage read = ImageIO.read(file.toFile());
        assertEquals(4, read.getWidth());
        assertEquals(3, read.getHeight());
        assertEquals(0xFF8040, read.getRGB(1, 1) & 0xFFFFFF);
        assertEquals(List.of("diagram.png"), names(folder));
    }

    @Test
    void aFileAlreadyThereIsReplaced(@TempDir Path folder) throws IOException {
        Path file = folder.resolve("diagram.png");
        MapImageActions.writePng(image(4, 3), file);

        MapImageActions.writePng(image(8, 6), file);

        assertEquals(8, ImageIO.read(file.toFile()).getWidth());
        assertEquals(List.of("diagram.png"), names(folder));
    }

    @Test
    void aFolderThatIsNotThereIsAnErrorThatNamesIt(@TempDir Path folder) {
        Path file = folder.resolve("missing").resolve("diagram.png");

        IOException thrown = assertThrows(IOException.class, () -> MapImageActions.writePng(image(4, 3), file));

        assertEquals("The folder does not exist.", MapImageActions.reason(thrown));
    }

    @Test
    void theReasonIsAlwaysASentenceOrAName() {
        assertEquals("Permission was denied.", MapImageActions.reason(new AccessDeniedException("x.png")));
        assertEquals("The folder does not exist.", MapImageActions.reason(new NoSuchFileException("x.png")));
        assertEquals("Disk full", MapImageActions.reason(new IOException("Disk full")));
        assertEquals("IOException", MapImageActions.reason(new IOException()));
    }
}
