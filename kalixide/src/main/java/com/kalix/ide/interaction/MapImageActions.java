package com.kalix.ide.interaction;

import com.kalix.ide.MapPanel;
import com.kalix.ide.filedialog.FileDialogFilter;
import com.kalix.ide.filedialog.KalixFileDialog;
import com.kalix.ide.rendering.MapImage;
import com.kalix.ide.utils.DialogUtils;
import com.kalix.ide.utils.ImageSelection;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import javax.imageio.IIOImage;
import javax.imageio.ImageIO;
import javax.imageio.ImageTypeSpecifier;
import javax.imageio.ImageWriter;
import javax.imageio.metadata.IIOMetadata;
import javax.imageio.metadata.IIOMetadataNode;
import javax.imageio.stream.ImageOutputStream;
import javax.swing.SwingWorker;
import java.awt.Toolkit;
import java.awt.image.BufferedImage;
import java.io.File;
import java.io.IOException;
import java.io.OutputStream;
import java.nio.file.AccessDeniedException;
import java.nio.file.Files;
import java.nio.file.NoSuchFileException;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import java.util.Iterator;
import java.util.Locale;
import java.util.Optional;
import java.util.concurrent.ExecutionException;

/**
 * The two things a modeller does with an image of the node diagram: copy it, or save it
 * as a PNG (#550). The image is the whole diagram at the map's zoom, see
 * {@link MapPanel#renderImage()}.
 */
public final class MapImageActions {

    private static final Logger logger = LoggerFactory.getLogger(MapImageActions.class);

    private static final String PNG = "png";
    private static final String PNG_METADATA = "javax_imageio_png_1.0";
    private static final double METRES_PER_INCH = 0.0254;
    private static final String COPY_TITLE = "Copy Image";
    private static final String SAVE_TITLE = "Save Image";
    private static final String TOO_LARGE = "The diagram is too large to draw at this zoom. Zoom out and try again.";

    private MapImageActions() {
    }

    /** Puts an image of the map's whole diagram on the clipboard. */
    public static void copy(MapPanel map) {
        MapImage.Drawn drawn = render(map, COPY_TITLE);
        if (drawn == null) {
            return;
        }
        try {
            // The clipboard takes pixels alone, so a pasted image has no size on the page.
            Toolkit.getDefaultToolkit().getSystemClipboard().setContents(new ImageSelection(drawn.image()), null);
        } catch (IllegalStateException e) {
            // Another program holds the clipboard.
            DialogUtils.showWarning(map, "The clipboard is not available right now.", COPY_TITLE);
        } catch (OutOfMemoryError e) {
            // Some platforms convert the image as it is handed over, at several times its size.
            DialogUtils.showWarning(map, TOO_LARGE, COPY_TITLE);
        }
    }

    /** Saves an image of the map's whole diagram to a PNG file the user names. */
    public static void save(MapPanel map) {
        // Drawn before the dialog opens, so a diagram that cannot be drawn says so before
        // the user has chosen a file for it.
        MapImage.Drawn drawn = render(map, SAVE_TITLE);
        if (drawn == null) {
            return;
        }
        Optional<File> chosen = KalixFileDialog.saveFile(map)
                .title(SAVE_TITLE)
                .suggestedName("node_diagram." + PNG)
                .filters(FileDialogFilter.of("PNG images (*.png)", PNG))
                .show();
        if (chosen.isEmpty()) {
            return;
        }
        File file = chosen.get();
        // The extension is the format, and a typed one is kept (see KalixFileDialog), so a
        // name with another extension is refused and not written as a PNG in disguise.
        if (!isPng(file.getName())) {
            DialogUtils.showWarning(map,
                    "The image can only be saved as a PNG. Give the file a name ending in .png.", SAVE_TITLE);
            return;
        }
        // Encoded off the event thread: a large diagram can take a second to compress.
        new SwingWorker<Void, Void>() {
            @Override
            protected Void doInBackground() throws IOException {
                writePng(drawn.image(), drawn.pixelsPerInch(), file.toPath());
                return null;
            }

            @Override
            protected void done() {
                try {
                    get();
                } catch (InterruptedException e) {
                    Thread.currentThread().interrupt();
                } catch (ExecutionException e) {
                    logger.error("Could not save the diagram image to {}", file, e.getCause());
                    DialogUtils.showError(map, "The image could not be saved to " + file + ". "
                            + reason(e.getCause()), SAVE_TITLE);
                }
            }
        }.execute();
    }

    /** Whether a file of this name is a PNG, going by its extension. */
    static boolean isPng(String fileName) {
        return fileName.toLowerCase(Locale.ROOT).endsWith("." + PNG);
    }

    /**
     * Writes the image as a PNG that records its pixels to the inch, so a document it is
     * placed in gives it the size the map draws the diagram and not one that grows with the
     * image's scale. It is written beside the file and moved over it once whole, so a write
     * that fails leaves a file already there as it was.
     */
    static void writePng(BufferedImage image, int pixelsPerInch, Path file) throws IOException {
        Path folder = file.toAbsolutePath().getParent();
        Path part = Files.createTempFile(folder, file.getFileName().toString(), ".part");
        try {
            try (OutputStream out = Files.newOutputStream(part)) {
                encodePng(image, pixelsPerInch, out);
            }
            Files.move(part, file, StandardCopyOption.REPLACE_EXISTING);
        } finally {
            Files.deleteIfExists(part);
        }
    }

    private static void encodePng(BufferedImage image, int pixelsPerInch, OutputStream out) throws IOException {
        Iterator<ImageWriter> writers = ImageIO.getImageWritersByFormatName(PNG);
        if (!writers.hasNext()) {
            throw new IOException("No PNG writer is available.");
        }
        ImageWriter writer = writers.next();
        try (ImageOutputStream stream = ImageIO.createImageOutputStream(out)) {
            // PNG's own metadata, which counts pixels to the metre. The metadata every
            // format shares is not used: the JDK's PNG writer misreads its pixel size.
            IIOMetadata metadata = writer.getDefaultImageMetadata(
                    ImageTypeSpecifier.createFromRenderedImage(image), null);
            String pixelsPerMetre = Long.toString(Math.round(pixelsPerInch / METRES_PER_INCH));
            IIOMetadataNode density = new IIOMetadataNode("pHYs");
            density.setAttribute("pixelsPerUnitXAxis", pixelsPerMetre);
            density.setAttribute("pixelsPerUnitYAxis", pixelsPerMetre);
            density.setAttribute("unitSpecifier", "meter");
            IIOMetadataNode root = new IIOMetadataNode(PNG_METADATA);
            root.appendChild(density);
            metadata.mergeTree(PNG_METADATA, root);

            writer.setOutput(stream);
            writer.write(null, new IIOImage(image, null, metadata), null);
        } finally {
            writer.dispose();
        }
    }

    /** Why a save failed, as a sentence. The file-system exceptions carry only the path. */
    static String reason(Throwable cause) {
        if (cause instanceof AccessDeniedException) {
            return "Permission was denied.";
        }
        if (cause instanceof NoSuchFileException) {
            return "The folder does not exist.";
        }
        if (cause instanceof OutOfMemoryError) {
            return "There was not enough memory.";
        }
        return cause.getMessage() != null ? cause.getMessage() : cause.getClass().getSimpleName();
    }

    /** The diagram as drawn, or null once the user has been told why it was not. */
    private static MapImage.Drawn render(MapPanel map, String title) {
        try {
            MapImage.Drawn drawn = map.renderImage();
            if (drawn == null) {
                DialogUtils.showWarning(map, "The model has no nodes to draw.", title);
            }
            return drawn;
        } catch (MapImage.TooLargeException | OutOfMemoryError e) {
            DialogUtils.showWarning(map, TOO_LARGE, title);
            return null;
        }
    }
}
