package com.kalix.ide.document;

import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

import java.io.File;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import java.util.Optional;

import static org.junit.jupiter.api.Assertions.assertEquals;

/** A run's model "as it is now" is the open document, or its file once that is closed. */
class ModelOriginTest {

    /** An open model whose text can be edited after the origin is taken. */
    private static final class FakeModel implements OpenModel {
        private final File file;
        private String text;

        FakeModel(File file, String text) {
            this.file = file;
            this.text = text;
        }

        @Override
        public String getDisplayName() {
            return file != null ? file.getName() : "Untitled";
        }

        @Override
        public File getFile() {
            return file;
        }

        @Override
        public File getWorkingDirectory() {
            return file != null ? file.getParentFile() : null;
        }

        @Override
        public String getText() {
            return text;
        }
    }

    @Test
    void anOpenModelGivesItsTextAsEditedSinceTheOriginWasTaken(@TempDir Path folder) throws Exception {
        File file = folder.resolve("model.ini").toFile();
        Files.writeString(file.toPath(), "on disk");
        FakeModel model = new FakeModel(file, "at launch");
        ModelOrigin origin = ModelOrigin.of(model);
        model.text = "edited";

        assertEquals(Optional.of(new ModelSnapshot("model.ini", "edited")), origin.now(List.of(model), null));
    }

    @Test
    void aClosedModelGivesItsFile(@TempDir Path folder) throws Exception {
        File file = folder.resolve("model.ini").toFile();
        Files.writeString(file.toPath(), "on disk");
        ModelOrigin origin = ModelOrigin.of(new FakeModel(file, "at launch"));

        assertEquals(Optional.of(new ModelSnapshot("model.ini", "on disk")), origin.now(List.of(), null));
    }

    @Test
    void aClosedModelWithNoFileOrAFileThatHasGoneGivesNothing(@TempDir Path folder) {
        ModelOrigin unsaved = ModelOrigin.of(new FakeModel(null, "at launch"));
        ModelOrigin deleted = ModelOrigin.of(new FakeModel(folder.resolve("gone.ini").toFile(), "at launch"));

        assertEquals(Optional.empty(), unsaved.now(List.of(), null));
        assertEquals(Optional.empty(), deleted.now(List.of(), null));
    }

    @Test
    void anotherOpenModelOfTheSameNameIsNotMistakenForIt(@TempDir Path folder) throws Exception {
        File file = folder.resolve("model.ini").toFile();
        Files.writeString(file.toPath(), "on disk");
        ModelOrigin origin = ModelOrigin.of(new FakeModel(file, "at launch"));
        FakeModel reopened = new FakeModel(file, "a new document on the same file");

        // Identity is the document, so the closed one's file is read.
        assertEquals("on disk", origin.now(List.of(reopened), null).orElseThrow().text());
    }
}
