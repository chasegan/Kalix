package com.kalix.ide.runs;

import java.awt.Component;

/**
 * What {@link RunActions} asks of the modeller and of the desktop: a yes or no, the
 * clipboard, and an error to show. {@code dialogs.SwingRunPrompts} is the real one; a test
 * supplies its own, so the actions are tested without a display.
 */
public interface RunPrompts {

    /** Asks {@code message} under {@code title}, and gives whether the modeller agreed. */
    boolean confirm(Component parent, String message, String title);

    /** Puts {@code text} on the clipboard. */
    void copyToClipboard(String text);

    /** Shows {@code message} as an error under {@code title}. Safe from any thread. */
    void showError(Component parent, String message, String title);
}
