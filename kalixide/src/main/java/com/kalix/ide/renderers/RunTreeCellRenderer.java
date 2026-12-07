package com.kalix.ide.renderers;

import com.kalix.ide.icons.ThemedIcon;
import com.kalix.ide.managers.DatasetLoaderManager;
import com.kalix.ide.managers.RunContextMenuManager;
import com.kalix.ide.themes.StatusColors;
import org.kordamp.ikonli.fontawesome6.FontAwesomeSolid;

import javax.swing.JTree;
import javax.swing.tree.DefaultMutableTreeNode;
import javax.swing.tree.DefaultTreeCellRenderer;
import java.awt.Color;
import java.awt.Component;

/**
 * Custom tree cell renderer for the run tree.
 * Provides colored text and icons based on run status and node type.
 */
public class RunTreeCellRenderer extends CheckboxTreeCellRenderer {

    private static final int TREE_ICON_SIZE = 12; // 75% of standard toolbar icon size

    @Override
    public Component getTreeCellRendererComponent(JTree tree, Object value, boolean sel,
            boolean expanded, boolean leaf, int row, boolean hasFocus) {
        super.getTreeCellRendererComponent(tree, value, sel, expanded, leaf, row, hasFocus);

        if (value instanceof DefaultMutableTreeNode node) {
            Object userObject = node.getUserObject();

            if (userObject instanceof RunContextMenuManager.RunInfo) {
                renderRunInfo((RunContextMenuManager.RunInfo) userObject, sel);
            } else if (userObject instanceof DatasetLoaderManager.LoadedDatasetInfo) {
                renderDatasetInfo((DatasetLoaderManager.LoadedDatasetInfo) userObject, sel);
            }
        }

        return this;
    }

    /**
     * Renders a run info node with appropriate color and icon.
     */
    private void renderRunInfo(RunContextMenuManager.RunInfo runInfo, boolean selected) {
        setText(runInfo.getRunName());

        RunContextMenuManager.RunStatus runStatus = runInfo.getRunStatus();

        // Color code by run status (only when not selected)
        if (!selected) {
            setForeground(getColorForStatus(runStatus));
        }

        // Set appropriate FontAwesome icon based on run status
        setIcon(ThemedIcon.forTreeRow(getIconForStatus(runStatus), selected));
    }

    /**
     * Renders a dataset info node with blue color and layer icon.
     */
    private void renderDatasetInfo(DatasetLoaderManager.LoadedDatasetInfo datasetInfo, boolean selected) {
        setText(datasetInfo.fileName);

        // Datasets take the running colour (when not selected)
        if (!selected) {
            setForeground(StatusColors.blue());
        }

        // Set layer-group icon for loaded datasets
        setIcon(ThemedIcon.forTreeRow(
                ThemedIcon.of(FontAwesomeSolid.LAYER_GROUP, TREE_ICON_SIZE), selected));
    }

    /**
     * Gets the color for a run status.
     */
    private Color getColorForStatus(RunContextMenuManager.RunStatus status) {
        switch (status) {
            case DONE:
                return StatusColors.green();
            case RUNNING:
                return StatusColors.blue();
            case ERROR:
                return StatusColors.red();
            case STOPPED:
                return StatusColors.muted();
            default:
                return StatusColors.yellow();
        }
    }

    /**
     * Gets the icon for a run status.
     */
    private ThemedIcon getIconForStatus(RunContextMenuManager.RunStatus status) {
        switch (status) {
            case DONE:
                return ThemedIcon.of(FontAwesomeSolid.GRIP_HORIZONTAL, TREE_ICON_SIZE);
            case RUNNING:
                return ThemedIcon.of(FontAwesomeSolid.ROCKET, TREE_ICON_SIZE);
            case ERROR:
                return ThemedIcon.of(FontAwesomeSolid.BUG, TREE_ICON_SIZE);
            case STOPPED:
                return ThemedIcon.of(FontAwesomeSolid.STOP_CIRCLE, TREE_ICON_SIZE);
            default: // a status added later, until it is given its own icon
                return ThemedIcon.of(FontAwesomeSolid.SUN, TREE_ICON_SIZE);
        }
    }
}