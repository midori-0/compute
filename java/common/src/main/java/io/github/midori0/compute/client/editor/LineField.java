package io.github.midori0.compute.client.editor;

/**
 * A one-line text field for the editor's own prompts (find, replace, file names), drawn
 * in the editor's style rather than with Minecraft's widgets.
 */
final class LineField {
    private final int maxLength;
    private StringBuilder text = new StringBuilder();
    private int caret;

    LineField(int maxLength) {
        this.maxLength = maxLength;
    }

    String text() {
        return text.toString();
    }

    int caret() {
        return caret;
    }

    void set(String s) {
        text = new StringBuilder(s.length() > maxLength ? s.substring(0, maxLength) : s);
        caret = text.length();
    }

    void type(char c) {
        if (c < ' ' || text.length() >= maxLength) return;
        text.insert(caret++, c);
    }

    void paste(String s) {
        for (char c : s.toCharArray()) {
            if (c == '\n' || c == '\r') break;
            type(c);
        }
    }

    void backspace() {
        if (caret > 0) text.deleteCharAt(--caret);
    }

    void delete() {
        if (caret < text.length()) text.deleteCharAt(caret);
    }

    void left() {
        caret = Math.max(0, caret - 1);
    }

    void right() {
        caret = Math.min(text.length(), caret + 1);
    }

    void home() {
        caret = 0;
    }

    void end() {
        caret = text.length();
    }

    /** Draws the field's box, text and (if focused) caret. */
    void draw(Canvas c, EditorTheme t, int x, int y, int w, boolean focused, boolean blinkOn) {
        c.fill(x, y, w, 11, t.editor);
        c.frame(x, y, w, 11, focused ? t.accent : t.border);
        String shown = text.toString();
        int start = 0;
        // Keep the caret in view in a long text.
        while (c.width(shown.substring(start, caret)) > w - 8 && start < caret) start++;
        String visible = c.fit(shown.substring(start), w - 6);
        c.text(x + 3, y + 2, visible, t.text);
        if (focused && blinkOn) {
            int cx = x + 3 + c.width(shown.substring(start, caret));
            c.fill(cx, y + 2, 1, 8, t.caret);
        }
    }
}
