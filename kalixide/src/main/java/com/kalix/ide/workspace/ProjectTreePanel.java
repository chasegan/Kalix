package com.kalix.ide.workspace;

import com.kalix.ide.components.PopupTriggerListener;
import com.kalix.ide.components.TreeHoverHighlight;
import com.kalix.ide.workspace.tree.ProjectTree;
import com.kalix.ide.workspace.tree.TreeHost;

import javax.swing.BorderFactory;
import javax.swing.JLabel;
import javax.swing.JPanel;
import javax.swing.JScrollPane;
import javax.swing.UIManager;
import java.awt.BorderLayout;
import java.awt.CardLayout;
import java.awt.Color;
import java.awt.Component;
import java.awt.Font;
import java.io.File;

/**
 * The left-hand project region: a small header showing the open folder's name above the live
 * {@link ProjectTree}. Both are inside this panel, so collapsing the region (via
 * {@code WorkspacePanel}) hides the header and tree together.
 *
 * <p>The header uses the default label font in bold on the menu bar's background colour, so it
 * reads as part of the menu's solid style rather than inventing a new visual language.
 *
 * <p>While no folder is open the region shows a {@link NoFolderPanel} in place of the header
 * and tree. No folder is open on a first launch, on a launch whose saved folder is gone, and
 * after File > Close Folder.
 */
public class ProjectTreePanel extends JPanel {

    private static final String NO_FOLDER_CARD = "noFolder";
    private static final String TREE_CARD = "tree";

    private final CardLayout cards = new CardLayout();
    private final ProjectTree tree;
    private final JLabel header = new JLabel();

    public ProjectTreePanel(TreeHost host) {
        setLayout(cards);

        header.setBorder(BorderFactory.createEmptyBorder(6, 10, 6, 10));
        applyHeaderStyle();

        tree = new ProjectTree(host);

        // Right-clicking the header acts on the open folder itself — the same root context menu
        // as right-clicking empty tree space (ADR-0002 §4).
        header.addMouseListener(new PopupTriggerListener(
            e -> tree.showRootContextMenu(header, e.getX(), e.getY())));
        JScrollPane scroll = new JScrollPane(tree);
        scroll.setBorder(null);
        scroll.putClientProperty("JScrollPane.smoothScrolling", Boolean.TRUE);

        JPanel folder = new JPanel(new BorderLayout());
        folder.add(header, BorderLayout.NORTH);
        folder.add(TreeHoverHighlight.layerAround(scroll), BorderLayout.CENTER);

        // The first card added is the one shown, so the region starts with no folder open.
        add(new NoFolderPanel(host::chooseFolder, host::openFolder), NO_FOLDER_CARD);
        add(folder, TREE_CARD);
    }

    /** Opens the given folder: loads the tree and sets the header to the folder name. */
    public void openFolder(String root) {
        openFolder(new File(root));
    }

    /**
     * Opens the given folder: loads the tree, sets the header to the folder name, and shows
     * both in place of the no-folder message.
     */
    public void openFolder(File root) {
        tree.openFolder(root);
        String name = root.getName();
        header.setText(name.isEmpty() ? root.getAbsolutePath() : name);
        header.setToolTipText(root.getAbsolutePath());
        cards.show(this, TREE_CARD);
    }

    /** Closes the open folder and shows the no-folder message in place of the tree. */
    public void closeFolder() {
        tree.closeFolder();
        header.setText(null);
        header.setToolTipText(null);
        cards.show(this, NO_FOLDER_CARD);
    }

    /** @return the currently open root folder, or {@code null} if none */
    public File getRootFile() {
        return tree.getRootFile();
    }

    /** Reveals and selects the given file in the tree, if it lies within the open folder. */
    public void selectFile(File file) {
        tree.selectFile(file);
    }

    /** Shows or hides hidden (dot-prefixed) entries, re-syncing the loaded tree in place. */
    public void setShowHidden(boolean show) {
        tree.setShowHidden(show);
    }

    /** @return whether hidden (dot-prefixed) entries are shown. */
    public boolean isShowHidden() {
        return tree.isShowHidden();
    }

    /** Stops the directory watcher; call when the host window is disposed. */
    public void dispose() {
        tree.dispose();
    }

    @Override
    public void updateUI() {
        super.updateUI();
        // Re-apply the header style after a look-and-feel/theme change (explicitly set colours
        // and fonts do not track the theme on their own).
        if (header != null) {
            applyHeaderStyle();
        }
    }

    /**
     * Styles the header: the menu bar's background with a bold default-label font, so it reads
     * as part of the menu's solid style. Colour and font are copied into plain (non-UIResource)
     * instances so the label UI does not overwrite them with defaults on a theme change.
     */
    private void applyHeaderStyle() {
        Color background = UIManager.getColor("MenuBar.background");
        if (background != null) {
            header.setOpaque(true);
            header.setBackground(new Color(background.getRGB()));
        }
        Font base = UIManager.getFont("Label.font");
        if (base != null) {
            header.setFont(base.deriveFont(Font.BOLD));
        }
    }

    /**
     * Shows the tree's right-click context menu for the given editor tab file,
     * at the given screen location within {@code invoker}.
     */
    public void showTabContextMenu(File file, Component invoker, int x, int y) {
        tree.showTabContextMenu(file, invoker, x, y);
    }
}
