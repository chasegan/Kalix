package com.kalix.ide.interaction;

import com.kalix.ide.MapPanel;
import com.kalix.ide.filedialog.FileDialogFilter;
import com.kalix.ide.filedialog.KalixFileDialog;
import com.kalix.ide.rendering.MapImage;
import com.kalix.ide.utils.ImageSelection;

import javax.imageio.ImageIO;
import javax.swing.JOptionPane;
import javax.swing.SwingWorker;
import java.awt.Toolkit;
import java.awt.image.BufferedImage;
import java.io.File;
import java.io.IOException;
import java.util.Locale;
import java.util.Optional;
import java.util.concurrent.ExecutionException;

/**
 * The two things a modeller does with an image of the node diagram: copy it, or save it
 * as a PNG (#550). The image is the whole diagram at the map's zoom, see
 * {@link MapPanel#renderImage()}.
 */
public final class MapImageActions {

    private static final String PNG = "png";

    private MapImageActions() {
    }

    /** Puts an image of the map's whole diagram on the clipboard. */
    public static void copy(MapPanel map) {
        BufferedImage image = render(map);
        if (image != null) {
            Toolkit.getDefaultToolkit().getSystemClipboard().setContents(new ImageSelection(image), null);
        }
    }

    /** Saves an image of the map's whole diagram to a PNG file the user names. */
    public static void save(MapPanel map) {
        // Drawn before the dialog opens, so a diagram that cannot be drawn says so before
        // the user has chosen a file for it.
        BufferedImage image = render(map);
        if (image == null) {
            return;
        }
        Optional<File> chosen = KalixFileDialog.saveFile(map)
                .title("Save Image")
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
            report(map, "The image can only be saved as a PNG. Give the file a name ending in .png.");
            return;
        }
        write(map, image, file);
    }

    public static boolean isPng(String fileName) {
        return fileName.toLowerCase(Locale.ROOT).endsWith("." + PNG);
    }

    /** Encodes off the event thread: a large diagram takes seconds to compress. */
    private static void write(MapPanel map, BufferedImage image, File file) {
        new SwingWorker<Void, Void>() {
            @Override
            protected Void doInBackground() throws IOException {
                if (!ImageIO.write(image, PNG, file)) {
                    throw new IOException("No PNG writer is available.");
                }
                return null;
            }

            @Override
            protected void done() {
                try {
                    get();
                } catch (InterruptedException e) {
                    Thread.currentThread().interrupt();
                } catch (ExecutionException e) {
                    report(map, "The image could not be saved to " + file.getName() + ": "
                            + e.getCause().getMessage());
                }
            }
        }.execute();
    }

    /** The image, or null once the user has been told why there is none. */
    private static BufferedImage render(MapPanel map) {
        try {
            BufferedImage image = map.renderImage();
            if (image == null) {
                report(map, "The model has no nodes to draw.");
            }
            return image;
        } catch (MapImage.TooLargeException | OutOfMemoryError e) {
            report(map, "The diagram is too large to draw at this zoom. Zoom out and try again.");
            return null;
        }
    }

    private static void report(MapPanel map, String message) {
        JOptionPane.showMessageDialog(map, message, "Node Diagram Image", JOptionPane.WARNING_MESSAGE);
    }
}
