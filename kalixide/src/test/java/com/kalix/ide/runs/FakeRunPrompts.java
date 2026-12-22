package com.kalix.ide.runs;

import java.awt.Component;
import java.util.ArrayList;
import java.util.List;

/** Prompts that answer as a test says, and record what they were asked. */
public final class FakeRunPrompts implements RunPrompts {
    public boolean agree = true;
    public final List<String> asked = new ArrayList<>();
    public final List<String> copied = new ArrayList<>();
    public final List<String> errors = new ArrayList<>();

    @Override
    public boolean confirm(Component parent, String message, String title) {
        asked.add(message);
        return agree;
    }

    @Override
    public void copyToClipboard(String text) {
        copied.add(text);
    }

    @Override
    public void showError(Component parent, String message, String title) {
        errors.add(message);
    }
}
