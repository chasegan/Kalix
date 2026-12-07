package com.kalix.ide.filedialog;

import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

import javax.swing.JList;
import javax.swing.SwingUtilities;
import java.awt.Component;
import java.awt.Container;
import java.awt.Rectangle;
import java.awt.event.InputEvent;
import java.awt.event.KeyEvent;
import java.awt.event.KeyListener;
import java.awt.event.MouseEvent;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * The columns view ends its trail at the folder the user last went to, including a folder
 * further back along the trail that was selected all along.
 */
class ColumnsFileViewTest {

    private final DirectoryLister lister = new DirectoryLister();
    private final RecordingHost host = new RecordingHost();

    @AfterEach
    void disposeLister() {
        lister.dispose();
    }

    @Test
    void clickingAFolderBackAlongTheTrailEndsTheTrailThere(@TempDir Path temp) throws Exception {
        Path a = Files.createDirectory(temp.resolve("a"));
        Path b = Files.createDirectory(a.resolve("b"));
        Files.createDirectory(b.resolve("c"));
        ColumnsFileView view = showing(b.resolve("c"), temp);

        onEdt(() -> click(listShowing(view, temp, "a")));

        onEdt(() -> {
            assertEquals(a, view.deepestDirectory());
            assertEquals(a, host.shown);
            assertEquals(a, host.selected.path());
            assertNull(listShowing(view, a, "b").getSelectedValue(), "b is listed, not selected");
        });
    }

    @Test
    void clickingTheFolderTheTrailEndsAtChangesNothing(@TempDir Path temp) throws Exception {
        Path a = Files.createDirectory(temp.resolve("a"));
        Files.createDirectory(a.resolve("b"));
        ColumnsFileView view = showing(a, temp);

        onEdt(() -> click(listShowing(view, temp, "a")));

        onEdt(() -> {
            assertEquals(a, view.deepestDirectory());
            assertNull(host.shown, "the host is told nothing");
        });
    }

    @Test
    void steppingLeftEndsTheTrailAtThatColumnsFolder(@TempDir Path temp) throws Exception {
        Path a = Files.createDirectory(temp.resolve("a"));
        Path b = Files.createDirectory(a.resolve("b"));
        Files.createDirectory(b.resolve("c"));
        ColumnsFileView view = showing(b.resolve("c"), temp);

        // Left from the column listing b's contents steps to the column listing a's.
        onEdt(() -> {
            JList<FsEntry> inB = listShowing(view, b, "c");
            // Handed to the list's listeners: a dispatched key event goes to the focus owner,
            // and with no display there is none.
            KeyEvent left = new KeyEvent(inB, KeyEvent.KEY_PRESSED, 0, 0,
                KeyEvent.VK_LEFT, KeyEvent.CHAR_UNDEFINED);
            for (KeyListener listener : inB.getKeyListeners()) {
                listener.keyPressed(left);
            }
        });

        onEdt(() -> {
            assertEquals(b, view.deepestDirectory());
            assertEquals(b, host.selected.path());
        });
    }

    @Test
    void aNameAskedForBeforeItsListingArrivesIsSelectedWhenItDoes(@TempDir Path temp) throws Exception {
        Path a = Files.createDirectory(temp.resolve("a"));
        ColumnsFileView[] view = new ColumnsFileView[1];
        onEdt(() -> {
            view[0] = new ColumnsFileView(host);
            view[0].navigateTo(temp);
            view[0].selectName("a"); // no listing can have arrived: they come by the EDT
        });

        awaitSelection();
        assertEquals(a, host.selected.path());
    }

    @Test
    void inAFileDialogGoingBackToAFolderLeavesNothingSelected(@TempDir Path temp) throws Exception {
        host.directoriesOnly = false;
        Path a = Files.createDirectory(temp.resolve("a"));
        Path file = Files.createFile(a.resolve("model.ini"));
        ColumnsFileView view = showing(file, temp, a);
        onEdt(() -> view.selectName("model.ini"));
        awaitSelection();
        assertEquals(file, host.selected.path());

        onEdt(() -> click(listShowing(view, temp, "a")));

        onEdt(() -> {
            assertEquals(a, view.deepestDirectory());
            assertEquals(a, host.shown);
            assertNull(host.selected, "a folder gone into is not a file dialog's selection");
            assertNull(listShowing(view, a, "model.ini").getSelectedValue());
        });
    }

    @Test
    void navigatingBackUpTheTrailLeavesTheEndFolderWithNothingSelected(@TempDir Path temp)
            throws Exception {
        Path a = Files.createDirectory(temp.resolve("a"));
        Path b = Files.createDirectory(a.resolve("b"));
        Files.createDirectory(b.resolve("c"));
        ColumnsFileView view = showing(b.resolve("c"), temp);

        onEdt(() -> view.navigateTo(a));

        onEdt(() -> {
            assertEquals(a, view.deepestDirectory());
            assertNull(listShowing(view, a, "b").getSelectedValue(), "the trail ends at a");
            assertEquals("a", listShowing(view, temp, "a").getSelectedValue().name());
        });
    }

    @Test
    void aNameStillWaitedForIsDroppedWhenTheViewNavigatesOn(@TempDir Path temp) throws Exception {
        Path sub = Files.createDirectory(temp.resolve("sub"));
        Files.createFile(temp.resolve("model.ini"));
        ColumnsFileView[] view = new ColumnsFileView[1];
        onEdt(() -> {
            view[0] = new ColumnsFileView(host);
            view[0].navigateTo(temp);
            view[0].selectName("model.ini");
            view[0].navigateTo(sub); // before any listing: the column for temp is kept
        });
        awaitListed(view[0], List.of(sub, temp.resolve("model.ini")));

        onEdt(() -> {
            assertNull(host.selected, "the file was never the selection of a view that moved on");
            assertEquals("sub", listShowing(view[0], temp, "sub").getSelectedValue().name());
        });
    }

    @Test
    void columnsKeptByANavigationStillDrawTheTrail(@TempDir Path temp) throws Exception {
        Path a = Files.createDirectory(temp.resolve("a"));
        Path b = Files.createDirectory(a.resolve("b"));
        Path c = Files.createDirectory(b.resolve("c"));
        ColumnsFileView[] view = new ColumnsFileView[1];
        onEdt(() -> {
            view[0] = new ColumnsFileView(host);
            view[0].navigateTo(c);
            view[0].navigateTo(b); // before any listing: every column down to b is kept
        });
        awaitListed(view[0], List.of(a, b, c));

        onEdt(() -> {
            assertEquals("a", listShowing(view[0], temp, "a").getSelectedValue().name());
            assertEquals("b", listShowing(view[0], a, "b").getSelectedValue().name());
            assertNull(listShowing(view[0], b, "c").getSelectedValue(), "the trail ends at b");
        });
    }

    /** Waits for the view to report a selection to the host. */
    private void awaitSelection() throws Exception {
        long deadline = System.nanoTime() + 10_000_000_000L;
        while (host.selected == null && System.nanoTime() < deadline) {
            Thread.sleep(20);
        }
        assertNotNull(host.selected, "the host was never told of a selection");
    }

    /**
     * A view navigated to {@code dir}, once every folder from {@code temp} down to it has been
     * listed by its parent's column. Listings arrive on the EDT from the lister's thread.
     */
    private ColumnsFileView showing(Path dir, Path temp) throws Exception {
        return showing(dir, temp, dir);
    }

    /**
     * A view navigated to {@code navigated}, once every entry from {@code temp} down to
     * {@code deepest} has been listed by its parent's column.
     */
    private ColumnsFileView showing(Path deepest, Path temp, Path navigated) throws Exception {
        ColumnsFileView[] view = new ColumnsFileView[1];
        onEdt(() -> {
            view[0] = new ColumnsFileView(host);
            view[0].navigateTo(navigated);
        });
        List<Path> awaited = new ArrayList<>();
        for (Path p = deepest; !p.equals(temp); p = p.getParent()) {
            awaited.add(p);
        }
        awaitListed(view[0], awaited);
        return view[0];
    }

    /** Waits until each of {@code awaited} is listed by its parent's column. */
    private static void awaitListed(ColumnsFileView view, List<Path> awaited) throws Exception {
        long deadline = System.nanoTime() + 10_000_000_000L;
        boolean[] listed = new boolean[1];
        while (!listed[0] && System.nanoTime() < deadline) {
            Thread.sleep(20);
            onEdt(() -> listed[0] = awaited.stream().allMatch(p -> isListed(view, p)));
        }
        assertTrue(listed[0], "listings did not arrive");
    }

    private static boolean isListed(ColumnsFileView view, Path path) {
        for (JList<FsEntry> list : lists(view.component())) {
            for (int i = 0; i < list.getModel().getSize(); i++) {
                if (list.getModel().getElementAt(i).path().equals(path)) {
                    return true;
                }
            }
        }
        return false;
    }

    /** The list of the column for {@code dir}, which holds an entry named {@code name}. */
    private static JList<FsEntry> listShowing(ColumnsFileView view, Path dir, String name) {
        for (JList<FsEntry> list : lists(view.component())) {
            for (int i = 0; i < list.getModel().getSize(); i++) {
                FsEntry entry = list.getModel().getElementAt(i);
                if (entry.name().equals(name) && entry.path().equals(dir.resolve(name))) {
                    return list;
                }
            }
        }
        throw new AssertionError("no column lists " + dir.resolve(name));
    }

    /**
     * Releases the left button on the list's selected row. The press is left out: on a row
     * that is already selected it changes nothing, and the list's own press handler asks the
     * toolkit for the menu shortcut key, which throws with no display.
     */
    private static void click(JList<FsEntry> list) {
        list.setSize(220, 2000);
        Rectangle row = list.getCellBounds(list.getSelectedIndex(), list.getSelectedIndex());
        int x = row.x + 5;
        int y = row.y + row.height / 2;
        list.dispatchEvent(new MouseEvent(list, MouseEvent.MOUSE_RELEASED, 0,
            InputEvent.BUTTON1_DOWN_MASK, x, y, 1, false, MouseEvent.BUTTON1));
    }

    @SuppressWarnings("unchecked")
    private static List<JList<FsEntry>> lists(Component component) {
        List<JList<FsEntry>> found = new ArrayList<>();
        if (component instanceof JList<?> list) {
            found.add((JList<FsEntry>) list);
        } else if (component instanceof Container container) {
            for (Component child : container.getComponents()) {
                found.addAll(lists(child));
            }
        }
        return found;
    }

    private static void onEdt(Runnable action) throws Exception {
        SwingUtilities.invokeAndWait(action);
    }

    /** A folder-choosing host that records what the view last told it. */
    private final class RecordingHost implements FileViewHost {
        // Written on the EDT and read by the waiting test thread.
        volatile Path shown;
        volatile FsEntry selected;
        volatile boolean directoriesOnly = true;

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
            return directoriesOnly;
        }

        @Override
        public boolean allowsMultiSelect() {
            return false;
        }

        @Override
        public void directoryShown(Path dir) {
            shown = dir;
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
    }
}
