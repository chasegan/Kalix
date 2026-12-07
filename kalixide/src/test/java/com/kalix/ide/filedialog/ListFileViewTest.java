package com.kalix.ide.filedialog;

import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

import javax.swing.SwingUtilities;
import java.awt.Component;
import java.nio.file.Files;
import java.nio.file.Path;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;

/** The list view selects a name asked for before the listing that holds it has arrived. */
class ListFileViewTest {

    private final DirectoryLister lister = new DirectoryLister();
    private volatile FsEntry selected;

    @AfterEach
    void disposeLister() {
        lister.dispose();
    }

    @Test
    void aNameAskedForBeforeItsListingArrivesIsSelectedWhenItDoes(@TempDir Path temp) throws Exception {
        Path a = Files.createDirectory(temp.resolve("a"));
        Files.createDirectory(temp.resolve("b"));
        ListFileView[] view = new ListFileView[1];
        SwingUtilities.invokeAndWait(() -> {
            view[0] = new ListFileView(host());
            view[0].navigateTo(temp);
            view[0].selectName("a"); // no listing can have arrived: they come by the EDT
        });

        long deadline = System.nanoTime() + 10_000_000_000L;
        while (selected == null && System.nanoTime() < deadline) {
            Thread.sleep(20);
        }
        assertNotNull(selected, "the host was never told of the selection");
        assertEquals(a, selected.path());
        SwingUtilities.invokeAndWait(() -> assertEquals(a, view[0].selectedEntry().path()));
    }

    /** A folder-choosing host that records the selection the view last reported. */
    private FileViewHost host() {
        return new FileViewHost() {
            @Override
            public DirectoryLister lister() {
                return lister;
            }

            @Override
            public boolean showHidden() {
                return true;
            }

            @Override
            public boolean passesFilter(FsEntry entry) {
                return true;
            }

            @Override
            public boolean directoriesOnly() {
                return true;
            }

            @Override
            public boolean allowsMultiSelect() {
                return false;
            }

            @Override
            public void directoryShown(Path dir) {
            }

            @Override
            public void selectionChanged(FsEntry entry) {
                selected = entry;
            }

            @Override
            public void entryActivated(FsEntry entry) {
            }

            @Override
            public void listingFailed(String message) {
            }

            @Override
            public void showEntryContextMenu(FsEntry entry, Component invoker, int x, int y) {
            }

            @Override
            public void showContainerContextMenu(Path dir, Component invoker, int x, int y) {
            }
        };
    }
}
