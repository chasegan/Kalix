package com.kalix.ide.document;

import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

import java.io.File;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** Verifies {@link ProjectFolder}: what it holds, and when it tells its listeners. */
class ProjectFolderTest {

    @TempDir
    Path temp;

    /** A folder with a list of what it held each time it told its listener. */
    private final ProjectFolder folder = new ProjectFolder();
    private final List<File> seen = new ArrayList<>();

    ProjectFolderTest() {
        folder.addChangeListener(() -> seen.add(folder.get()));
    }

    @Test
    void startsWithNoFolder() {
        assertNull(folder.get());
    }

    @Test
    void openHoldsTheFolderAndTellsListeners() {
        assertTrue(folder.open(temp.toFile()));
        assertEquals(temp.toFile(), folder.get());
        assertEquals(List.of(temp.toFile()), seen);
    }

    @Test
    void openingTheOpenFolderAgainTellsNobody() {
        folder.open(temp.toFile());
        assertTrue(folder.open(temp.toFile()));
        assertEquals(1, seen.size());
    }

    @Test
    void aMissingFolderIsRefusedAndTheOpenOneStays() {
        folder.open(temp.toFile());
        assertFalse(folder.open(temp.resolve("gone").toFile()));
        assertEquals(temp.toFile(), folder.get());
        assertEquals(1, seen.size());
    }

    @Test
    void aFileIsRefused() throws IOException {
        File file = Files.createFile(temp.resolve("model.ini")).toFile();
        assertFalse(folder.open(file));
        assertNull(folder.get());
        assertTrue(seen.isEmpty());
    }

    @Test
    void closeHoldsNothingAndTellsListeners() {
        folder.open(temp.toFile());
        folder.close();
        assertNull(folder.get());
        assertEquals(2, seen.size());
        assertNull(seen.get(1));
    }

    @Test
    void closingWithNoFolderTellsNobody() {
        folder.close();
        assertTrue(seen.isEmpty());
    }

    @Test
    void listenersSeeTheNewFolderWhenSwitching() throws IOException {
        File other = Files.createDirectory(temp.resolve("other")).toFile();
        folder.open(temp.toFile());
        folder.open(other);
        assertEquals(List.of(temp.toFile(), other), seen);
    }
}
