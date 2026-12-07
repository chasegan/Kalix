package com.kalix.ide.workspace;

import javax.swing.Box;
import javax.swing.BoxLayout;
import javax.swing.BorderFactory;
import javax.swing.JButton;
import javax.swing.JLabel;
import javax.swing.JPanel;
import javax.swing.SwingUtilities;
import javax.swing.TransferHandler;
import javax.swing.UIManager;
import java.awt.Color;
import java.awt.Component;
import java.awt.GridBagLayout;
import java.awt.datatransfer.DataFlavor;
import java.io.File;
import java.util.List;
import java.util.function.Consumer;

/**
 * What the project region shows while no folder is open: a line saying so and a button that
 * asks for a folder, centred in the region. A folder dragged in from the operating system is
 * opened too, and a file dragged in opens the folder it is in (issue #512). It is what a new
 * user sees on the left of the window, so that the file tree does not have to be discovered.
 *
 * <p>The panel is painted in the tree's background colour, so the region is the same surface
 * with a folder open and without.
 */
class NoFolderPanel extends JPanel {

    /**
     * @param chooseFolder asks the user for a folder and opens it
     * @param openFolder   opens the given folder
     */
    NoFolderPanel(Runnable chooseFolder, Consumer<File> openFolder) {
        // A grid bag centres its one component in both directions.
        super(new GridBagLayout());
        applyBackground();

        JLabel message = new JLabel("No folder open");
        JButton open = new JButton("Open Folder...");
        open.addActionListener(e -> chooseFolder.run());
        JPanel column = new JPanel();
        column.setLayout(new BoxLayout(column, BoxLayout.Y_AXIS));
        column.setOpaque(false);
        column.setBorder(BorderFactory.createEmptyBorder(10, 10, 10, 10));
        message.setAlignmentX(Component.CENTER_ALIGNMENT);
        open.setAlignmentX(Component.CENTER_ALIGNMENT);
        column.add(message);
        column.add(Box.createVerticalStrut(10));
        column.add(open);
        add(column);

        setTransferHandler(new FolderDropHandler(openFolder));
    }

    @Override
    public void updateUI() {
        super.updateUI();
        applyBackground(); // an explicitly set colour does not follow a theme change by itself
    }

    /**
     * Paints the panel in the tree's background. The colour is copied into a plain (non-
     * UIResource) instance so the panel UI does not replace it with its own default.
     */
    private void applyBackground() {
        Color background = UIManager.getColor("Tree.background");
        if (background != null) {
            setBackground(new Color(background.getRGB()));
        }
    }

    /**
     * The folder a drop of {@code dropped} opens: the one entry dropped if it is a folder, and
     * the folder it is in if it is a file. Null for a drop of several entries, which names no
     * single folder, and for an entry that is gone.
     */
    static File folderToOpen(List<File> dropped) {
        if (dropped.size() != 1) {
            return null;
        }
        File only = dropped.get(0);
        if (only.isDirectory()) {
            return only;
        }
        return only.isFile() ? only.getAbsoluteFile().getParentFile() : null;
    }

    /** Opens the folder a drop from the operating system names. Nothing is copied or moved. */
    private static final class FolderDropHandler extends TransferHandler {

        private final Consumer<File> openFolder;

        FolderDropHandler(Consumer<File> openFolder) {
            this.openFolder = openFolder;
        }

        @Override
        public boolean canImport(TransferSupport support) {
            if (!support.isDrop() || !support.isDataFlavorSupported(DataFlavor.javaFileListFlavor)) {
                return false;
            }
            // The folder is only read, so take the drop as a copy and never as a move, which
            // would entitle the source application to delete the original afterwards.
            if ((support.getSourceDropActions() & COPY) == 0) {
                return false;
            }
            support.setDropAction(COPY);
            // An OS file list is not readable before the drop is accepted, so a drag is
            // accepted on its flavour alone, or on being one entry where the list can be read.
            // The file system is asked nothing during the drag: this runs on every move of the
            // pointer, and the entry may be on a network drive. importData decides.
            List<File> dropped = droppedFiles(support);
            return dropped == null || dropped.size() == 1;
        }

        @Override
        public boolean importData(TransferSupport support) {
            if (!canImport(support)) {
                return false;
            }
            List<File> dropped = droppedFiles(support);
            File folder = dropped == null ? null : folderToOpen(dropped);
            if (folder == null) {
                return false;
            }
            // Open after the drop has completed, so the source application is not held while
            // the folder is listed.
            SwingUtilities.invokeLater(() -> openFolder.accept(folder));
            return true;
        }

        /** The dropped files, or null when the transferable cannot supply them yet. */
        @SuppressWarnings("unchecked")
        private static List<File> droppedFiles(TransferSupport support) {
            try {
                return (List<File>) support.getTransferable()
                    .getTransferData(DataFlavor.javaFileListFlavor);
            } catch (Exception ex) {
                return null;
            }
        }
    }
}
