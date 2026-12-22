package com.kalix.ide.renderers;

import com.kalix.ide.icons.ThemedIcon;
import com.kalix.ide.managers.DatasetLoaderManager;
import com.kalix.ide.runs.Run;
import com.kalix.ide.runs.RunState;
import com.kalix.ide.themes.StatusColors;
import com.kalix.ide.windows.LastRunAlias;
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

            Run run = LastRunAlias.runBehind(userObject);
            if (run != null) {
                // The alias reads "Last" and takes the state of the run behind it.
                renderRun(run, userObject.toString(), sel);
            } else if (userObject instanceof DatasetLoaderManager.LoadedDatasetInfo) {
                renderDatasetInfo((DatasetLoaderManager.LoadedDatasetInfo) userObject, sel);
            }
        }

        return this;
    }

    /**
     * Renders a run node with the colour and icon of the run's state.
     */
    private void renderRun(Run run, String text, boolean selected) {
        setText(text);

        // Color code by run state (only when not selected)
        if (!selected) {
            setForeground(colorFor(run.state()));
        }

        setIcon(ThemedIcon.forTreeRow(iconFor(run.state()), selected));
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
     * The colour for a run state.
     */
    static Color colorFor(RunState state) {
        return switch (state) {
            case DONE -> StatusColors.green();
            case LAUNCHING, LOADING, RUNNING -> StatusColors.blue();
            case FAILED -> StatusColors.red();
            case STOPPED -> StatusColors.muted();
        };
    }

    /**
     * The icon for a run state.
     */
    private static ThemedIcon iconFor(RunState state) {
        return switch (state) {
            case DONE -> ThemedIcon.of(FontAwesomeSolid.GRIP_HORIZONTAL, TREE_ICON_SIZE);
            case LAUNCHING, LOADING, RUNNING -> ThemedIcon.of(FontAwesomeSolid.ROCKET, TREE_ICON_SIZE);
            case FAILED -> ThemedIcon.of(FontAwesomeSolid.BUG, TREE_ICON_SIZE);
            case STOPPED -> ThemedIcon.of(FontAwesomeSolid.STOP_CIRCLE, TREE_ICON_SIZE);
        };
    }
}
