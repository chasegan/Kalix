package com.kalix.ide.document;

import java.io.File;
import java.util.ArrayList;
import java.util.List;

/**
 * The open project folder: the one place that holds which folder is open, if any.
 *
 * <p>Everything else follows it. The project tree shows it, the tab strip and the
 * {@link WorkspaceView} label documents against it, and the managers that need a project
 * directory read it when they act. It owns no window and reads no preference, so it exists
 * before any of them is built.</p>
 *
 * <p>Opened, closed and listened to on the event dispatch thread only, like
 * {@link DocumentManager}. Listeners run before {@link #open} or {@link #close} returns.
 * {@link #get} may be called from any thread: the task that locates {@code kalix} for a run
 * reads it from a worker.</p>
 */
public final class ProjectFolder {

    private volatile File folder;
    private final List<Runnable> listeners = new ArrayList<>();

    /** @return the open folder, or {@code null} when none is open */
    public File get() {
        return folder;
    }

    /**
     * Opens {@code candidate} in place of whatever is open. Does nothing when it is not a
     * directory.
     *
     * @return whether {@code candidate} is now the open folder
     */
    public boolean open(File candidate) {
        if (candidate == null || !candidate.isDirectory()) {
            return false;
        }
        set(candidate.getAbsoluteFile());
        return true;
    }

    /** Closes the open folder, if any. */
    public void close() {
        set(null);
    }

    /** Registers a listener run whenever the open folder changes, a close included. */
    public void addChangeListener(Runnable listener) {
        listeners.add(listener);
    }

    private void set(File next) {
        if (next == null ? folder == null : next.equals(folder)) {
            return;
        }
        folder = next;
        for (Runnable listener : List.copyOf(listeners)) {
            listener.run();
        }
    }
}
