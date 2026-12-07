package com.kalix.ide.workspace;

import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

import java.io.File;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNull;

/** Verifies {@link NoFolderPanel#folderToOpen}: which drop opens a folder. */
class NoFolderPanelTest {

    @TempDir
    Path temp;

    @Test
    void oneFolderIsOpened() {
        assertEquals(temp.toFile(), NoFolderPanel.folderToOpen(List.of(temp.toFile())));
    }

    @Test
    void aFileOpensTheFolderItIsIn() throws IOException {
        File file = Files.createFile(temp.resolve("model.ini")).toFile();
        assertEquals(temp.toFile(), NoFolderPanel.folderToOpen(List.of(file)));
    }

    @Test
    void severalFilesNameNoSingleFolder() throws IOException {
        File a = Files.createFile(temp.resolve("a.ini")).toFile();
        File b = Files.createFile(temp.resolve("b.ini")).toFile();
        assertNull(NoFolderPanel.folderToOpen(List.of(a, b)));
    }

    @Test
    void severalFoldersNameNoSingleFolder() throws IOException {
        File a = Files.createDirectory(temp.resolve("a")).toFile();
        File b = Files.createDirectory(temp.resolve("b")).toFile();
        assertNull(NoFolderPanel.folderToOpen(List.of(a, b)));
    }

    @Test
    void anEmptyDropOpensNothing() {
        assertNull(NoFolderPanel.folderToOpen(List.of()));
    }

    @Test
    void aFolderThatIsGoneIsNotOpened() {
        assertNull(NoFolderPanel.folderToOpen(List.of(temp.resolve("gone").toFile())));
    }
}
