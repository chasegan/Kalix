package com.kalix.ide.dialogs;

import com.kalix.ide.runs.RunPrompts;
import com.kalix.ide.utils.DialogUtils;

import javax.swing.SwingUtilities;
import java.awt.Component;
import java.awt.Toolkit;
import java.awt.datatransfer.StringSelection;

/** {@link RunPrompts} with the IDE's dialogs and the system clipboard. */
public final class SwingRunPrompts implements RunPrompts {

    @Override
    public boolean confirm(Component parent, String message, String title) {
        return DialogUtils.showConfirmation(parent, message, title);
    }

    @Override
    public void copyToClipboard(String text) {
        Toolkit.getDefaultToolkit().getSystemClipboard().setContents(new StringSelection(text), null);
    }

    @Override
    public void showError(Component parent, String message, String title) {
        SwingUtilities.invokeLater(() -> DialogUtils.showError(parent, message, title));
    }
}
