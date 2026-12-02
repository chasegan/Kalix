package com.kalix.ide.managers.optimisation;

import com.kalix.ide.components.KalixIniTextArea;
import com.kalix.ide.windows.MinimalEditorWindow;
import com.kalix.ide.diff.DiffWindow;
import com.kalix.ide.filedialog.FileDialogFilter;
import com.kalix.ide.filedialog.KalixFileDialog;
import com.kalix.ide.utils.DialogUtils;
import com.kalix.ide.utils.StatusReporter;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import javax.swing.JFrame;
import javax.swing.JOptionPane;
import java.io.File;
import java.io.IOException;
import java.nio.file.Files;
import java.time.LocalDateTime;
import java.time.format.DateTimeFormatter;
import java.util.function.Consumer;
import java.util.function.Supplier;

/**
 * Manages the display and export of optimisation results.
 * Handles optimised model viewing, comparison, and saving.
 */
public class OptimisationResultsManager {

    private static final Logger logger = LoggerFactory.getLogger(OptimisationResultsManager.class);

    // Text area configuration
    private static final int TEXT_AREA_ROWS = 30;
    private static final int TEXT_AREA_COLUMNS = 80;

    // Default messages
    private static final String MSG_READY = "# Optimisation ready to start...";
    private static final String MSG_PLACEHOLDER = "# Happiness is when what you think, what you say, and what you do\n# are in harmony. - Mahatma Gandhi";

    private final KalixIniTextArea optimisedModelEditor;

    private Supplier<File> workingDirectorySupplier;
    private StatusReporter statusUpdater;

    /**
     * Creates a new OptimisationResultsManager.
     */
    public OptimisationResultsManager() {
        // Create read-only text editor for results
        this.optimisedModelEditor = new KalixIniTextArea(TEXT_AREA_ROWS, TEXT_AREA_COLUMNS);
        this.optimisedModelEditor.setEditable(false);
        // Shown in a plain scroll pane with no gutter, so there is nothing to fold with.
        this.optimisedModelEditor.setCodeFoldingEnabled(false);
        this.optimisedModelEditor.setText(MSG_READY);
    }

    /**
     * Gets the optimised model editor component.
     *
     * @return The text editor
     */
    public KalixIniTextArea getOptimisedModelEditor() {
        return optimisedModelEditor;
    }

    /**
     * Shows the optimised model in a new window.
     *
     * @param info The optimisation info
     * @param parentFrame The parent frame
     */
    public void showOptimisedModel(OptimisationInfo info, JFrame parentFrame) {
        if (info == null || info.getResult() == null) {
            JOptionPane.showMessageDialog(parentFrame,
                "No optimised model available.",
                "No Results",
                JOptionPane.INFORMATION_MESSAGE);
            return;
        }

        String modelText = info.getResult().getOptimisedModelIni();
        if (modelText == null || modelText.isEmpty()) {
            JOptionPane.showMessageDialog(parentFrame,
                "Optimised model text is empty.",
                "Empty Model",
                JOptionPane.WARNING_MESSAGE);
            return;
        }

        // Create window with optimised model
        MinimalEditorWindow editorWindow = new MinimalEditorWindow(modelText, true);
        editorWindow.setTitle("Optimised Model - " + info.getName());
        editorWindow.setSize(800, 600);
        editorWindow.setLocationRelativeTo(parentFrame);
        editorWindow.setVisible(true);
    }

    /**
     * Compares original and optimised models.
     * Shows the difference between the model used to start the optimisation
     * and the resulting optimised model.
     *
     * @param info The optimisation info
     * @param parentFrame The parent frame
     */
    public void compareModels(OptimisationInfo info, JFrame parentFrame) {
        if (info == null || info.getResult() == null) {
            JOptionPane.showMessageDialog(parentFrame,
                "No optimised model available for comparison.",
                "No Results",
                JOptionPane.INFORMATION_MESSAGE);
            return;
        }

        String optimisedModel = info.getResult().getOptimisedModelIni();
        if (optimisedModel == null || optimisedModel.isEmpty()) {
            JOptionPane.showMessageDialog(parentFrame,
                "Optimised model is empty.",
                "Empty Model",
                JOptionPane.WARNING_MESSAGE);
            return;
        }

        // Get the original model from the OptimisationProgram
        String originalModel = null;
        if (info.getSession() != null &&
                info.getSession().getActiveProgram() instanceof com.kalix.ide.cli.OptimisationProgram program) {
            originalModel = program.getModelText();
        }

        if (originalModel == null || originalModel.isEmpty()) {
            JOptionPane.showMessageDialog(parentFrame,
                "Original model not available from optimisation session.",
                "No Original Model",
                JOptionPane.WARNING_MESSAGE);
            return;
        }

        // Create diff window
        // DiffWindow constructor takes: (thisModel, referenceModel, title, leftHeader, rightHeader)
        // It displays referenceModel on the left and thisModel on the right
        DiffWindow diffWindow = new DiffWindow(
            optimisedModel,  // thisModel - displayed on right
            originalModel,   // referenceModel - displayed on left
            "Compare Models - " + info.getName(),
            "Original Model (Before Optimisation)",  // left header
            "Optimised Model (After Optimisation)"   // right header
        );
        diffWindow.setLocationRelativeTo(parentFrame);
        diffWindow.setVisible(true);
    }

    /**
     * Saves optimisation results to a file.
     *
     * @param info The optimisation info
     * @param parentFrame The parent frame
     */
    public void saveResults(OptimisationInfo info, JFrame parentFrame) {
        if (info == null || info.getResult() == null) {
            JOptionPane.showMessageDialog(parentFrame,
                "No results to save.",
                "No Results",
                JOptionPane.INFORMATION_MESSAGE);
            return;
        }

        // Suggest filename
        String timestamp = LocalDateTime.now()
            .format(DateTimeFormatter.ofPattern("yyyyMMdd_HHmmss"));
        String suggestedName = String.format("optimised_%s_%s.ini",
            info.getName().replaceAll("\\s+", "_"), timestamp);

        // What gets written still follows the extension the user settles on (.ini = the
        // optimised model, anything else = the summary), exactly as before.
        java.util.Optional<File> chosen = KalixFileDialog.saveFile(parentFrame)
            .title("Save Optimisation Results")
            .startIn(workingDirectorySupplier != null ? workingDirectorySupplier.get() : null)
            .suggestedName(suggestedName)
            .filters(
                FileDialogFilter.of("INI Files (*.ini)", "ini"),
                FileDialogFilter.of("Text Files (*.txt)", "txt"))
            .show();
        if (chosen.isPresent()) {
            File selectedFile = chosen.get();

            // Determine what to save
            String contentToSave;
            if (selectedFile.getName().regionMatches(true, selectedFile.getName().length() - 4, ".ini", 0, 4) &&
                info.getResult().getOptimisedModelIni() != null) {
                contentToSave = info.getResult().getOptimisedModelIni();
            } else {
                // Save summary for non-INI files or if no model available
                contentToSave = formatFullResults(info);
            }

            try {
                Files.writeString(selectedFile.toPath(), contentToSave);
                if (statusUpdater != null) {
                    statusUpdater.accept("Results saved to " + selectedFile.getName());
                }
                logger.info("Saved results to {}", selectedFile.getAbsolutePath());
            } catch (IOException ex) {
                DialogUtils.showError(parentFrame,
                    "Failed to save results: " + ex.getMessage(),
                    "Save Error");
                logger.error("Failed to save results", ex);
            }
        }
    }

    /**
     * Formats complete results for saving.
     */
    private String formatFullResults(OptimisationInfo info) {
        StringBuilder sb = new StringBuilder();
        OptimisationResult result = info.getResult();

        // Header
        sb.append("# OPTIMISATION RESULTS\n");
        sb.append("# ").append("=".repeat(70)).append("\n");
        sb.append("# Generated: ").append(LocalDateTime.now()
            .format(DateTimeFormatter.ISO_LOCAL_DATE_TIME)).append("\n");
        sb.append("# Name: ").append(info.getName()).append("\n");
        sb.append("# Session: ").append(info.getSessionKey()).append("\n");
        sb.append("# ").append("=".repeat(70)).append("\n\n");

        // Results summary
        sb.append(result.formatSummary()).append("\n");

        // Configuration used
        if (info.getConfigSnapshot() != null) {
            sb.append("\n# CONFIGURATION USED:\n");
            sb.append("# ").append("-".repeat(70)).append("\n");
            sb.append(info.getConfigSnapshot()).append("\n");
        }

        // Optimised model if available
        if (result.getOptimisedModelIni() != null) {
            sb.append("\n# OPTIMISED MODEL:\n");
            sb.append("# ").append("-".repeat(70)).append("\n");
            sb.append(result.getOptimisedModelIni()).append("\n");
        }

        return sb.toString();
    }

    // Setters for dependencies
    public void setWorkingDirectorySupplier(Supplier<File> supplier) {
        this.workingDirectorySupplier = supplier;
    }

    public void setStatusUpdater(StatusReporter updater) {
        this.statusUpdater = updater;
    }

    /**
     * Updates the optimised model display based on the optimisation status and result.
     *
     * @param optInfo The optimisation info
     */
    public void updateOptimisedModelDisplay(OptimisationInfo optInfo) {
        if (optInfo == null) {
            optimisedModelEditor.setText("");
            return;
        }

        OptimisationStatus status = optInfo.getStatus();
        OptimisationResult result = optInfo.getResult();

        if (result != null && status == OptimisationStatus.DONE) {
            // Show optimised model if available
            if (result.getOptimisedModelIni() != null && !result.getOptimisedModelIni().isEmpty()) {
                optimisedModelEditor.setText(result.getOptimisedModelIni());
                optimisedModelEditor.setCaretPosition(0); // Scroll to top
            } else {
                // Fallback: show summary if no model available
                optimisedModelEditor.setText(result.formatSummary());
            }
        } else if (status == OptimisationStatus.ERROR) {
            // Show error
            StringBuilder errorText = new StringBuilder();
            errorText.append("# OPTIMISATION FAILED\n\n");
            if (result != null && result.getMessage() != null) {
                errorText.append("# Error: ").append(result.getMessage()).append("\n");
            } else {
                errorText.append("# Optimisation failed with unknown error\n");
            }
            optimisedModelEditor.setText(errorText.toString());
        } else {
            // Everything else: show Gandhi quote from start until completion
            optimisedModelEditor.setText(MSG_PLACEHOLDER);
        }
    }
}