package com.kalix.ide.renderers;

import com.kalix.ide.icons.ThemedIcon;
import com.kalix.ide.managers.optimisation.OptimisationInfo;
import com.kalix.ide.managers.optimisation.OptimisationStatus;
import com.kalix.ide.managers.optimisation.OptimisationResult;
import com.kalix.ide.themes.StatusColors;
import org.kordamp.ikonli.Ikon;
import org.kordamp.ikonli.fontawesome6.FontAwesomeSolid;
import org.kordamp.ikonli.swing.FontIcon;

import javax.swing.Icon;
import javax.swing.JTree;
import javax.swing.tree.DefaultMutableTreeNode;
import javax.swing.tree.DefaultTreeCellRenderer;
import java.awt.Color;
import java.awt.Component;

/**
 * Custom tree cell renderer for optimisation tree nodes.
 * Provides status-based colors and icons for better visualization.
 */
public class OptimisationTreeCellRenderer extends DefaultTreeCellRenderer {

    private static final int ICON_SIZE = 16;

    @Override
    public Component getTreeCellRendererComponent(JTree tree, Object value,
            boolean selected, boolean expanded, boolean leaf, int row, boolean hasFocus) {
        super.getTreeCellRendererComponent(tree, value, selected, expanded, leaf, row, hasFocus);

        if (value instanceof DefaultMutableTreeNode node) {
            Object userObject = node.getUserObject();

            if (userObject instanceof OptimisationInfo) {
                renderOptimisationInfo((OptimisationInfo) userObject, selected);
            }
        }

        return this;
    }

    /**
     * Renders an optimisation info node with appropriate color and icon.
     */
    private void renderOptimisationInfo(OptimisationInfo info, boolean selected) {
        OptimisationStatus status = info.getStatus();

        // Build display text
        String displayText = info.getName();
        if (info.getResult() != null) {
            OptimisationResult result = info.getResult();

            // Add objective value if available
            if (result.getBestObjective() != null) {
                displayText = String.format("%s (%.6f)", info.getName(), result.getBestObjective());
            }

            // Or show progress if still running
            else if (result.getCurrentProgress() != null) {
                displayText = String.format("%s (%d%%)", info.getName(), result.getCurrentProgress());
            }
        } else if (status == OptimisationStatus.RUNNING) {
            // Show running indicator if no progress available
            displayText = info.getName() + " (running...)";
        }

        setText(displayText);

        // Apply color and icon based on status (when not selected)
        if (!selected) {
            setForeground(status.getStatusColor());
        }

        setIcon(getIconForStatus(status, selected));
    }

    /**
     * Gets the appropriate icon for an optimisation status. Unlike the run tree's, these
     * icons carry the status colour, in the current theme's shade of it ({@link StatusColors}).
     * They are built on each call, so they follow a theme switch. On a selected row the icon
     * gives up its colour for the selection's text colour, as the row's text does.
     *
     * @param status The optimisation status
     * @param selected Whether the row is selected
     * @return The icon to display
     */
    private Icon getIconForStatus(OptimisationStatus status, boolean selected) {
        switch (status) {
            case DONE:
                return icon(FontAwesomeSolid.CHECK_CIRCLE, StatusColors.green(), selected);
            case RUNNING:
                return icon(FontAwesomeSolid.COG, StatusColors.blue(), selected);
            case ERROR:
                return icon(FontAwesomeSolid.EXCLAMATION_TRIANGLE, StatusColors.red(), selected);
            case STARTING:
            case LOADING:
                return icon(FontAwesomeSolid.HOURGLASS_HALF, StatusColors.yellow(), selected);
            case STOPPED:
                return icon(FontAwesomeSolid.STOP_CIRCLE, StatusColors.muted(), selected);
            case CONFIGURING:
                // Not a status colour: an optimisation still being set up has the plain icon grey.
                return ThemedIcon.forTreeRow(ThemedIcon.of(FontAwesomeSolid.EDIT, ICON_SIZE), selected);
            default:
                return null;
        }
    }

    private static Icon icon(Ikon glyph, Color statusColour, boolean selected) {
        return selected
                ? ThemedIcon.of(glyph, ICON_SIZE).onTreeSelection()
                : FontIcon.of(glyph, ICON_SIZE, statusColour);
    }
}