package com.kalix.ide.workspace;

import javax.swing.Box;
import javax.swing.BoxLayout;
import javax.swing.BorderFactory;
import javax.swing.JButton;
import javax.swing.JLabel;
import javax.swing.JPanel;
import javax.swing.SwingUtilities;
import javax.swing.TransferHandler;
import java.awt.BorderLayout;
import java.awt.Component;
import java.awt.datatransfer.DataFlavor;
import java.io.File;
import java.util.List;
import java.util.function.Consumer;

/**
 * What the project region shows while no folder is open: a line saying so, a button that asks
 * for a folder, and a drop target that opens a folder dragged in from the operating system
 * (issue #512). It is what a new user sees on the left of the window, so that the file tree
 * does not have to be discovered.
 */
class NoFolderPanel extends JPanel {

    /**
     * @param chooseFolder asks the user for a folder and opens it
     * @param openFolder   opens the given folder
     */
    NoFolderPanel(Runnable chooseFolder, Consumer<File> openFolder) {
        super(new BorderLayout());

        JLabel message = new JLabel("No folder open");
        JButton open = new JButton("Open Folder…");
        open.addActionListener(e -> chooseFolder.run());
        // The disabled foreground is the theme's muted text colour, and follows a theme change.
        JLabel hint = new JLabel("or drop a folder here");
        hint.setEnabled(false);

        JPanel column = new JPanel();
        column.setLayout(new BoxLayout(column, BoxLayout.Y_AXIS));
        column.setBorder(BorderFactory.createEmptyBorder(24, 10, 10, 10));
        for (JLabel label : List.of(message, hint)) {
            label.setAlignmentX(Component.CENTER_ALIGNMENT);
        }
        open.setAlignmentX(Component.CENTER_ALIGNMENT);
        column.add(message);
        column.add(Box.createVerticalStrut(10));
        column.add(open);
        column.add(Box.createVerticalStrut(8));
        column.add(hint);
        add(column, BorderLayout.NORTH);

        setTransferHandler(new FolderDropHandler(openFolder));
    }

    /**
     * The folder a drop of {@code dropped} opens: the one entry dropped, if it is a folder.
     * Null for anything else; a drop of files, or of several folders, names no single folder.
     */
    static File folderToOpen(List<File> dropped) {
        if (dropped.size() != 1) {
            return null;
        }
        File only = dropped.get(0);
        return only.isDirectory() ? only : null;
    }

    /** Opens a folder dropped from the operating system. Nothing is copied or moved. */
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
            // accepted on its flavour alone and importData decides once the list can be read.
            List<File> dropped = droppedFiles(support);
            return dropped == null || folderToOpen(dropped) != null;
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
