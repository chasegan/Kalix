package com.kalix.ide.document;

import java.io.File;
import java.io.IOException;
import java.io.UncheckedIOException;
import java.nio.file.Files;
import java.util.List;
import java.util.Optional;

/**
 * The model a run was launched from: the open model itself, and the file it had at the
 * time. The reference is the identity (ADR-0003 §1) and stays good while the document is
 * open. The file is what remains once the document is closed.
 *
 * @param model the model, which may since have been closed
 * @param file  the model's backing file when captured, or {@code null} if it was unsaved
 */
public record ModelOrigin(OpenModel model, File file) {

    /** The origin for {@code model} as it is now. */
    public static ModelOrigin of(OpenModel model) {
        return new ModelOrigin(model, model.getFile());
    }

    /**
     * The name to show for this model beside the models in {@code open}: the label the
     * document tabs give it while it is open, and its file name once it is closed. A label
     * is computed when shown and never stored (ADR-0003 §2.3).
     *
     * @param open        the models open now
     * @param projectRoot the open project folder, or {@code null}
     */
    public String label(List<? extends OpenModel> open, File projectRoot) {
        for (OpenModel candidate : open) {
            if (candidate == model) {
                return DocumentLabels.labelFor(model, open, projectRoot);
            }
        }
        return DocumentLabels.labelForClosed(file);
    }

    /**
     * The model as it is now: the open document's text, edits included, or the file's
     * text once the document is closed. Empty for a closed model that was never saved, or
     * whose file cannot be read.
     *
     * @param open        the models open now
     * @param projectRoot the open project folder, or {@code null}
     */
    public Optional<ModelSnapshot> now(List<? extends OpenModel> open, File projectRoot) {
        String label = label(open, projectRoot);
        for (OpenModel candidate : open) {
            if (candidate == model) {
                return Optional.of(new ModelSnapshot(label, model.getText()));
            }
        }
        if (file == null) {
            return Optional.empty();
        }
        try {
            return Optional.of(new ModelSnapshot(label, Files.readString(file.toPath())));
        } catch (IOException | UncheckedIOException e) {
            return Optional.empty();
        }
    }
}
