package com.kalix.ide.statusbar;

/** Tooltip text for the status bar: escaped, and wrapped when it is long. */
final class TooltipText {

    /** Text longer than this is wrapped, so a long message is not cut off at the screen's edge. */
    private static final int WRAP_AFTER_CHARACTERS = 80;
    private static final int WRAPPED_WIDTH_PIXELS = 420;

    private TooltipText() {
    }

    /** {@code text} as tooltip HTML, wrapped if it is long, or {@code null} for no text. */
    static String of(String text) {
        if (text == null || text.isBlank()) {
            return null;
        }
        return "<html>" + block(text) + "</html>";
    }

    /** {@code text} escaped for HTML, its line breaks kept, in a fixed-width block if it is long. */
    static String block(String text) {
        String html = escape(text).replace("\n", "<br>");
        boolean isLong = text.length() > WRAP_AFTER_CHARACTERS || text.contains("\n");
        return isLong ? "<div style='width:" + WRAPPED_WIDTH_PIXELS + "px'>" + html + "</div>" : html;
    }

    static String escape(String text) {
        return text.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;");
    }
}
