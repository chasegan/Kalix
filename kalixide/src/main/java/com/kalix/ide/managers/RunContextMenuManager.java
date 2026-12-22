package com.kalix.ide.managers;

import com.kalix.ide.components.JCheckboxTree;
import com.kalix.ide.components.PopupTriggerListener;
import com.kalix.ide.diff.DiffWindow;
import com.kalix.ide.filedialog.FileDialogFilter;
import com.kalix.ide.filedialog.KalixFileDialog;
import com.kalix.ide.io.CompressedCsvFormat;
import com.kalix.ide.io.pixie.PixieFormat;
import com.kalix.ide.runs.Run;
import com.kalix.ide.runs.RunRegistry;
import com.kalix.ide.runs.RunState;
import com.kalix.ide.utils.DialogUtils;
import com.kalix.ide.utils.StatusReporter;
import com.kalix.ide.utils.TreeRows;
import com.kalix.ide.windows.LastRunAlias;
import com.kalix.ide.windows.MinimalEditorWindow;
import com.kalix.ide.windows.SessionManagerWindow;

import javax.swing.JFrame;
import javax.swing.JMenu;
import javax.swing.JMenuItem;
import javax.swing.JOptionPane;
import javax.swing.JPopupMenu;
import javax.swing.JSeparator;
import javax.swing.JTree;
import javax.swing.SwingUtilities;
import javax.swing.tree.DefaultMutableTreeNode;
import javax.swing.tree.DefaultTreeModel;
import javax.swing.tree.TreePath;
import java.io.File;
import java.util.ArrayList;
import java.util.HashSet;
import java.util.List;
import java.util.Set;
import java.util.concurrent.CompletableFuture;
import java.util.function.BooleanSupplier;
import java.util.function.Consumer;
import java.util.function.Function;
import java.util.function.Supplier;

/**
 * Manages context menus and related actions for RunManager.
 *
 * Responsibilities:
 * - Setting up run tree context menu (rename, remove, save, show model, diff, session manager)
 * - Setting up outputs tree context menu (expand/collapse, show checked/selected)
 * - Handling all context menu actions
 * - Managing tree expansion/collapse operations
 *
 * Usage:
 * 1. Create manager with required dependencies
 * 2. Call setupRunTreeContextMenu() and setupOutputsTreeContextMenu()
 * 3. Manager handles all menu operations
 */
public class RunContextMenuManager {

    // Dependencies
    private final JFrame parentFrame;
    private final JTree runTree;
    private final JCheckboxTree outputsTree;
    private final DefaultTreeModel runTreeModel;
    private final StdioTaskManager stdioTaskManager;
    private final StatusReporter statusUpdater;
    private final Supplier<File> baseDirectorySupplier;
    private final Supplier<String> editorTextSupplier;

    // Owns the runs: rename, stop and remove go through it, and the tree follows its events.
    private final RunRegistry runRegistry;
    // Removes a loaded dataset and cleans up the shared pool, slot assignment, and
    // every plot/stats tab that referenced its series.
    private final Consumer<DatasetLoaderManager.LoadedDatasetInfo> removeDatasetDelegate;

    // Top-level category nodes that support "Remove all" on right-click (e.g. "Current runs",
    // "Run library", "Loaded datasets"). Set by the owner via setRemovableCategories.
    private final Set<DefaultMutableTreeNode> removableCategories = new HashSet<>();

    // Menus for node kinds this manager doesn't know (e.g. derived series): user object -> menu,
    // or null for none. Set by the owner via setNodeMenuProvider.
    private Function<Object, JPopupMenu> nodeMenuProvider = userObject -> null;

    /**
     * Creates a new RunContextMenuManager.
     *
     * @param parentFrame Parent frame for dialogs
     * @param runTree The run source tree
     * @param outputsTree The outputs tree
     * @param runTreeModel The run tree model
     * @param stdioTaskManager Task manager for session operations
     * @param statusUpdater Status bar updater
     * @param baseDirectorySupplier Supplier for base directory (file save dialogs)
     * @param editorTextSupplier Supplier for editor text (diff operations)
     * @param runRegistry The owner of the runs
     * @param removeDatasetDelegate Delegate that removes a loaded dataset
     */
    public RunContextMenuManager(
            JFrame parentFrame,
            JTree runTree,
            JCheckboxTree outputsTree,
            DefaultTreeModel runTreeModel,
            StdioTaskManager stdioTaskManager,
            StatusReporter statusUpdater,
            Supplier<File> baseDirectorySupplier,
            Supplier<String> editorTextSupplier,
            RunRegistry runRegistry,
            Consumer<DatasetLoaderManager.LoadedDatasetInfo> removeDatasetDelegate) {
        this.parentFrame = parentFrame;
        this.runTree = runTree;
        this.outputsTree = outputsTree;
        this.runTreeModel = runTreeModel;
        this.stdioTaskManager = stdioTaskManager;
        this.statusUpdater = statusUpdater;
        this.baseDirectorySupplier = baseDirectorySupplier;
        this.editorTextSupplier = editorTextSupplier;
        this.runRegistry = runRegistry;
        this.removeDatasetDelegate = removeDatasetDelegate;
    }

    /**
     * Sets up the context menu for the run tree. The menu is built for each click, so it
     * is always in the current theme.
     */
    public void setupRunTreeContextMenu() {
        runTree.addMouseListener(new PopupTriggerListener(e -> {
            // The menu's actions read the single selected run.
            TreePath path = TreeRows.selectOnlyForPopup(runTree, e.getY());
            if (path == null) {
                return;
            }
            JPopupMenu menu = runTreeMenuFor((DefaultMutableTreeNode) path.getLastPathComponent());
            if (menu != null) {
                menu.show(runTree, e.getX(), e.getY());
            }
        }));
    }

    /**
     * A new menu for {@code node}, or null if its kind has none. Runs, loaded datasets and
     * categories share the tree but get different actions.
     */
    JPopupMenu runTreeMenuFor(DefaultMutableTreeNode node) {
        Object userObject = node.getUserObject();
        Run run = LastRunAlias.runBehind(userObject);
        if (run != null) {
            return runMenu(run);
        }
        if (userObject instanceof DatasetLoaderManager.LoadedDatasetInfo) {
            return datasetMenu();
        }
        if (nodeMenuProvider.apply(userObject) instanceof JPopupMenu menu) {
            return menu;
        }
        if (removableCategories.contains(node)) {
            return categoryMenu(node);
        }
        return null;
    }

    /**
     * The menu for a run. Skeleton order (ADR-0002 §1): view actions first, navigation next,
     * modify + the destructive "Remove" last. "Remove" unlists the run (it is not "Delete"),
     * so it takes no trash icon (§2.5).
     */
    private JPopupMenu runMenu(Run run) {
        JPopupMenu menu = new JPopupMenu();

        JMenuItem showModelItem = new JMenuItem("Show model");
        showModelItem.addActionListener(e -> showModel());
        menu.add(showModelItem);

        JMenuItem diffItem = new JMenuItem("Show model changes");
        diffItem.addActionListener(e -> diffModel());
        menu.add(diffItem);

        JMenuItem saveResultsItem = new JMenuItem("Save results");
        saveResultsItem.addActionListener(e -> saveResults());
        menu.add(saveResultsItem);

        menu.addSeparator();

        JMenuItem sessionManagerItem = new JMenuItem("View in KalixCLI Session Manager");
        sessionManagerItem.addActionListener(e -> showInSessionManager());
        menu.add(sessionManagerItem);

        menu.addSeparator();

        JMenuItem renameItem = new JMenuItem("Rename");
        renameItem.addActionListener(e -> renameRun());
        menu.add(renameItem);

        // Cooperative stop: the engine finishes its current timestep and the session stays
        // alive. Greyed for a run that has ended (ADR-0002 §4).
        JMenuItem stopItem = new JMenuItem("Stop");
        stopItem.addActionListener(e -> stopRun());
        stopItem.setEnabled(!run.state().isFinal());
        menu.add(stopItem);

        JMenuItem removeItem = new JMenuItem("Remove");
        removeItem.addActionListener(e -> removeRun());
        menu.add(removeItem);

        return menu;
    }

    /** The smaller menu for a loaded dataset. */
    private JPopupMenu datasetMenu() {
        JPopupMenu menu = new JPopupMenu();
        JMenuItem removeDatasetItem = new JMenuItem("Remove");
        removeDatasetItem.addActionListener(e -> removeDataset());
        menu.add(removeDatasetItem);
        return menu;
    }

    /**
     * The menu for a top-level category (e.g. "Current runs"), for removing every child in
     * one action. The item is disabled when the category is empty.
     */
    private JPopupMenu categoryMenu(DefaultMutableTreeNode category) {
        JPopupMenu menu = new JPopupMenu();
        JMenuItem removeAllItem = new JMenuItem("Remove all");
        removeAllItem.addActionListener(e -> removeAllInSelectedCategory());
        removeAllItem.setEnabled(countRemovableChildren(category) > 0);
        menu.add(removeAllItem);
        return menu;
    }

    /** A menu item enabled only while {@code enabledWhen} holds; it stays visible, greyed, so the user learns it exists (ADR-0002 §4). */
    public record ConditionalItem(String label, Runnable action, BooleanSupplier enabledWhen) {
    }

    /** Adds {@code items}, each enabled if it applies now, and a separator after them. */
    private static void addConditionalBlock(JPopupMenu menu, List<ConditionalItem> items) {
        for (ConditionalItem item : items) {
            JMenuItem menuItem = new JMenuItem(item.label());
            menuItem.addActionListener(e -> item.action().run());
            menuItem.setEnabled(item.enabledWhen().getAsBoolean());
            menu.add(menuItem);
        }
        menu.add(new JSeparator());
    }

    public void setNodeMenuProvider(Function<Object, JPopupMenu> provider) {
        this.nodeMenuProvider = provider;
    }

    /**
     * Registers the top-level category nodes whose right-click menu offers "Remove all"
     * (e.g. "Current runs", "Run library", "Loaded datasets", "Last run"). For "Last run" the
     * single child is an alias to the most-recent run's session, so "Remove all" removes that
     * one run — identical to its existing single "Remove".
     */
    public void setRemovableCategories(DefaultMutableTreeNode... categories) {
        removableCategories.clear();
        for (DefaultMutableTreeNode category : categories) {
            if (category != null) {
                removableCategories.add(category);
            }
        }
    }

    /** Counts a category's children that this manager knows how to remove. */
    private int countRemovableChildren(DefaultMutableTreeNode category) {
        int count = 0;
        for (int i = 0; i < category.getChildCount(); i++) {
            Object child = ((DefaultMutableTreeNode) category.getChildAt(i)).getUserObject();
            if (LastRunAlias.runBehind(child) != null || child instanceof DatasetLoaderManager.LoadedDatasetInfo) {
                count++;
            }
        }
        return count;
    }

    /**
     * Sets up the context menu for the outputs tree: the {@code createItems} block, then
     * the view/state block (ADR-0002 §1). Create items stay visible and are greyed when
     * they don't apply, so the user learns they exist (§4). All items delegate to their
     * callbacks. The menu is built for each click, so it is always in the current theme.
     */
    public void setupOutputsTreeContextMenu(List<ConditionalItem> createItems,
                                            Runnable expandAllCallback,
                                            Runnable collapseAllCallback,
                                            Runnable showCheckedCallback,
                                            Runnable showSelectedCallback) {
        outputsTree.addMouseListener(new PopupTriggerListener(e -> {
            // Empty space below the last row clears the selection: the menu acts on the root.
            boolean onRow = TreeRows.selectForPopup(outputsTree, e.getY()) != null;

            JPopupMenu menu = new JPopupMenu();
            addConditionalBlock(menu, createItems);

            JMenuItem expandAllItem = new JMenuItem("Expand all");
            expandAllItem.addActionListener(ae -> expandAllCallback.run());
            menu.add(expandAllItem);

            JMenuItem collapseAllItem = new JMenuItem("Collapse all");
            collapseAllItem.addActionListener(ae -> collapseAllCallback.run());
            menu.add(collapseAllItem);

            // "Show checked" stays visible but greyed, so the user learns it exists (§4).
            JMenuItem showCheckedItem = new JMenuItem("Show checked");
            showCheckedItem.addActionListener(ae -> showCheckedCallback.run());
            showCheckedItem.setEnabled(outputsTree.getCheckedPaths().length > 0);
            menu.add(showCheckedItem);

            // "Show selected" cannot apply to an empty-space click, which just cleared the
            // selection, so it is left out (§4).
            if (onRow) {
                JMenuItem showSelectedItem = new JMenuItem("Show selected");
                showSelectedItem.addActionListener(ae -> showSelectedCallback.run());
                menu.add(showSelectedItem);
            }

            menu.show(outputsTree, e.getX(), e.getY());
        }));
    }

    // ========== Context Menu Actions ==========

    /** The run on the selected row of the source tree, or {@code null} if the row is not a run. */
    private Run selectedRun() {
        TreePath selectedPath = runTree.getSelectionPath();
        if (selectedPath == null) {
            return null;
        }
        return LastRunAlias.runBehind(
            ((DefaultMutableTreeNode) selectedPath.getLastPathComponent()).getUserObject());
    }

    /**
     * Shows a dialog to rename the selected run. Validation and propagation are owned by
     * the rename delegate (RunManager); this method handles only the input dialog and
     * displays any rejection message back to the user.
     */
    public void renameRun() {
        Run run = selectedRun();
        if (run == null) return;

        String currentName = run.name();

        String newName = (String) JOptionPane.showInputDialog(
            parentFrame,
            "Enter new name for the run:",
            "Rename Run",
            JOptionPane.PLAIN_MESSAGE,
            null,
            null,
            currentName
        );

        if (newName == null) return; // cancelled
        newName = newName.trim();

        java.util.Optional<String> refusal = runRegistry.rename(run, newName);
        if (refusal.isPresent()) {
            JOptionPane.showMessageDialog(parentFrame, refusal.get(), "Invalid Name",
                JOptionPane.WARNING_MESSAGE);
            return;
        }

        if (statusUpdater != null && !newName.equals(currentName)) {
            statusUpdater.accept("Renamed run '" + currentName + "' to '" + newName + "'");
        }
    }

    /**
     * Opens the KalixCLI Session Manager window with the selected run's session.
     */
    public void showInSessionManager() {
        Run run = selectedRun();
        if (run == null) return;

        String sessionKey = run.id().uid();
        SessionManagerWindow.showSessionManagerWindow(parentFrame, stdioTaskManager, statusUpdater, sessionKey);
    }

    /**
     * Shows the model INI string for the selected run in a MinimalEditorWindow.
     */
    public void showModel() {
        Run run = selectedRun();
        if (run == null) return;

        // Create and show MinimalEditorWindow with the model text in INI mode
        MinimalEditorWindow editorWindow = new MinimalEditorWindow(run.modelText(), true);
        editorWindow.setTitle(run.name());
        editorWindow.setVisible(true);
    }

    /**
     * Opens a diff window comparing the run's model with the main editor's model.
     */
    public void diffModel() {
        Run run = selectedRun();
        if (run == null) return;

        String runModelText = run.modelText();

        // Get the reference model text from the main editor
        if (editorTextSupplier == null) {
            DialogUtils.showError(
                parentFrame,
                "Cannot access main editor text.",
                "Editor Not Available");
            return;
        }

        String referenceModelText = editorTextSupplier.get();
        if (referenceModelText == null || referenceModelText.isEmpty()) {
            JOptionPane.showMessageDialog(
                parentFrame,
                "No model is loaded in the main editor.",
                "No Reference Model",
                JOptionPane.INFORMATION_MESSAGE
            );
            return;
        }

        // Open diff window (run model vs reference model)
        String title = "Changes: " + run.name() + " vs Reference Model";
        new DiffWindow(runModelText, referenceModelText, title, "Reference Model", run.name());
    }

    /**
     * Asks the selected run to stop. The run becomes stopped when the engine acknowledges
     * at its next timestep; the session itself stays alive.
     */
    private void stopRun() {
        Run run = selectedRun();
        if (run == null) return;

        runRegistry.stop(run);
    }

    /** Removes the selected run, after confirmation: its engine is ended if it is still up. */
    public void removeRun() {
        Run run = selectedRun();
        if (run == null) return;

        boolean running = !run.state().isFinal();
        String message = running
            ? "Are you sure you want to stop and remove " + run.name() + "?\n\nThis will end the run and remove it from the list."
            : "Are you sure you want to remove " + run.name() + " from the list?";

        if (DialogUtils.showConfirmation(parentFrame, message, "Remove Run")) {
            reportRemoval(runRegistry.remove(run),
                (running ? "Stopped and removed run: " : "Removed run: ") + run.name());
        }
    }

    /** Reports {@code done} in the status bar once {@code removal} completes, or its failure. */
    private void reportRemoval(CompletableFuture<Void> removal, String done) {
        removal.whenComplete((ignored, throwable) -> SwingUtilities.invokeLater(() -> {
            if (throwable == null) {
                if (statusUpdater != null) {
                    statusUpdater.accept(done);
                }
            } else {
                DialogUtils.showError(parentFrame,
                    "Failed to remove run: " + throwable.getMessage(), "Remove Run Error");
            }
        }));
    }

    /**
     * Removes every removable child of the right-clicked top-level category, after a single
     * confirmation. Runs and loaded datasets are handled by their respective paths; the tree
     * follows the registry's events.
     */
    public void removeAllInSelectedCategory() {
        TreePath selectedPath = runTree.getSelectionPath();
        if (selectedPath == null) return;

        DefaultMutableTreeNode category = (DefaultMutableTreeNode) selectedPath.getLastPathComponent();
        if (!removableCategories.contains(category)) return;

        List<Run> runs = new ArrayList<>();
        List<DatasetLoaderManager.LoadedDatasetInfo> datasets = new ArrayList<>();
        for (int i = 0; i < category.getChildCount(); i++) {
            Object child = ((DefaultMutableTreeNode) category.getChildAt(i)).getUserObject();
            Run childRun = LastRunAlias.runBehind(child);
            if (childRun != null) {
                runs.add(childRun);
            } else if (child instanceof DatasetLoaderManager.LoadedDatasetInfo datasetInfo) {
                datasets.add(datasetInfo);
            }
        }

        int total = runs.size() + datasets.size();
        if (total == 0) return;

        String label = String.valueOf(category.getUserObject());
        String message = "Remove all " + total + (total == 1 ? " item" : " items")
            + " under \"" + label + "\"?";
        if (!DialogUtils.showConfirmation(parentFrame, message, "Remove All")) return;

        // Datasets remove synchronously (delegate handles pool/cache/tab + tree cleanup).
        for (DatasetLoaderManager.LoadedDatasetInfo datasetInfo : datasets) {
            if (removeDatasetDelegate != null) {
                removeDatasetDelegate.accept(datasetInfo);
            }
        }

        if (!runs.isEmpty()) {
            reportRemoval(runRegistry.removeAll(runs),
                "Removed " + runs.size() + (runs.size() == 1 ? " run" : " runs"));
        }
    }

    /**
     * Removes a loaded dataset from the source tree after confirmation, delegating
     * pool/cache/tab cleanup to the owner ({@link #removeDatasetDelegate}).
     */
    public void removeDataset() {
        TreePath selectedPath = runTree.getSelectionPath();
        if (selectedPath == null) return;

        DefaultMutableTreeNode selectedNode = (DefaultMutableTreeNode) selectedPath.getLastPathComponent();
        if (!(selectedNode.getUserObject() instanceof DatasetLoaderManager.LoadedDatasetInfo info)) return;

        String message = "Remove the dataset \"" + info.fileName + "\"?\n\n"
            + "Any plots currently showing its series will lose them.";

        if (DialogUtils.showConfirmation(parentFrame, message, "Remove Dataset")
                && removeDatasetDelegate != null) {
            removeDatasetDelegate.accept(info);
        }
    }

    /**
     * Handles save results action from context menu.
     */
    public void saveResults() {
        Run run = selectedRun();
        if (run == null) return;

        String sessionKey = run.id().uid();

        // Only a done run has results to save
        if (run.state() != RunState.DONE) {
            if (statusUpdater != null) {
                statusUpdater.error("Cannot save results: " + run.name() + " is "
                    + run.state().displayName().toLowerCase());
            }
            return;
        }

        // Generate default filename: {run_name}_{uid}.csv (CSV is the default format)
        String safeRunName = run.name().replaceAll("[^a-zA-Z0-9_-]", "_");
        String baseFilename = safeRunName + "_" + sessionKey;

        // Show save dialog with all engine-supported formats. Matches the plot tab's
        // "Save Data" dialog: CSV (the suggested default) and Pixie (.pxy).
        java.util.Optional<File> chosen = KalixFileDialog.saveFile(parentFrame)
            .title("Save Results")
            .startIn(baseDirectorySupplier != null ? baseDirectorySupplier.get() : null)
            .suggestedName(baseFilename + ".csv")
            .filters(FileDialogFilter.csvThen(
                FileDialogFilter.of("Pixie Files (*.pxy)", "pxy")))
            .show();
        if (chosen.isPresent()) {
            File selectedFile = chosen.get();
            String lowerName = selectedFile.getName().toLowerCase();
            if (CompressedCsvFormat.isCompressedSourceResult(lowerName)) {
                DialogUtils.showError(parentFrame,
                    CompressedCsvFormat.COMPRESSED_SOURCE_RESULT_NOT_SUPPORTED, "Save Results");
                return;
            }
            if (PixieFormat.isOldPixieName(lowerName)) {
                DialogUtils.showError(parentFrame, PixieFormat.OLD_PIXIE_NOT_WRITTEN, "Save Results");
                return;
            }

            // The format IS the extension the user settled on. The type combo only ever
            // sets that extension, so there is no second opinion to reconcile against.
            boolean pixie = PixieFormat.isPixieName(lowerName);
            CompressedCsvFormat.Compression csv = CompressedCsvFormat.compressionOf(lowerName);
            String ext = pixie ? PixieFormat.EXTENSION : csv.saveExtension();
            String format = pixie ? "pixie" : csv.engineFormat();

            // Append the format's extension unless the user already typed it.
            if (!lowerName.endsWith(ext)) {
                selectedFile = new File(selectedFile.getParent(), selectedFile.getName() + ext);
            }

            // Send save_results command to kalixcli with the chosen format.
            String command = String.format(
                "{\"m\":\"cmd\",\"c\":\"save_results\",\"p\":{\"path\":\"%s\",\"format\":\"%s\"}}",
                selectedFile.getAbsolutePath().replace("\\", "\\\\").replace("\"", "\\\""),
                format
            );

            try {
                stdioTaskManager.sendCommand(sessionKey, command);
                if (statusUpdater != null) {
                    statusUpdater.accept("Saving results to: " + selectedFile.getName());
                }
            } catch (Exception e) {
                if (statusUpdater != null) {
                    statusUpdater.accept("Failed to send save command: " + e.getMessage());
                }
                DialogUtils.showError(parentFrame,
                    "Failed to save results: " + e.getMessage(),
                    "Save Results Error");
            }
        }
    }
}
