package com.kalix.ide.windows;

import com.kalix.ide.document.ModelSnapshot;
import com.kalix.ide.managers.StdioTaskManager;
import com.kalix.ide.runs.Run;
import com.kalix.ide.runs.RunActions;
import com.kalix.ide.runs.RunAttention;
import com.kalix.ide.runs.RunRegistry;
import com.kalix.ide.utils.StatusReporter;

import javax.swing.JFrame;
import java.awt.Frame;
import java.io.File;
import java.util.Optional;
import java.util.function.Function;
import java.util.function.Supplier;

/**
 * The main window's handle on the Run Manager window. It builds the window the first time
 * it is asked for and keeps it, since the window is hidden and not destroyed when closed.
 * Everything the window needs is given here, once, so nothing reaches it through statics.
 */
public final class RunManagerPresenter {

    private final JFrame parent;
    private final StdioTaskManager stdioTaskManager;
    private final RunRegistry runRegistry;
    private final RunActions runActions;
    private final RunAttention runAttention;
    private final StatusReporter status;
    private final Supplier<File> baseDirectory;
    private final Function<Run, Optional<ModelSnapshot>> modelNow;
    private RunManager window;

    /**
     * @param parent        the main window
     * @param baseDirectory where the window's save dialogs start, or {@code null}
     * @param modelNow      the model a run came from as it is now, for showing what has
     *                      changed since the run; empty if it can no longer be read
     */
    public RunManagerPresenter(JFrame parent, StdioTaskManager stdioTaskManager, RunRegistry runRegistry,
                               RunActions runActions, RunAttention runAttention, StatusReporter status,
                               Supplier<File> baseDirectory,
                               Function<Run, Optional<ModelSnapshot>> modelNow) {
        this.parent = parent;
        this.stdioTaskManager = stdioTaskManager;
        this.runRegistry = runRegistry;
        this.runActions = runActions;
        this.runAttention = runAttention;
        this.status = status;
        this.baseDirectory = baseDirectory;
        this.modelNow = modelNow;
    }

    /** Shows the Run Manager and brings it forward, restoring it if it is minimised. */
    public void show() {
        if (window == null) {
            window = new RunManager(parent, stdioTaskManager, runRegistry, runActions, runAttention,
                status, baseDirectory, modelNow);
        }
        window.setVisible(true);
        // A minimised window is visible but not on screen: toFront alone leaves it there.
        window.setExtendedState(window.getExtendedState() & ~Frame.ICONIFIED);
        window.toFront();
        window.requestFocus();
    }

    /** Shows the Run Manager with {@code run} selected and its outputs listed. */
    public void reveal(Run run) {
        show();
        window.selectRun(run);
        // The modeller asked to look. The window becoming active says the same, but a
        // window manager may decline to activate a window that asks for the front.
        runAttention.markAllSeen();
    }

    /** Whether the Run Manager is the window the modeller is working in. */
    public boolean isActive() {
        return window != null && window.isActive();
    }
}
