package io.github.midori0.compute.client.editor;

import io.github.midori0.compute.bridge.LangKinds;
import io.github.midori0.compute.client.editor.TextDocument.Pos;
import io.github.midori0.compute.lang.LanguageClient;
import org.lwjgl.glfw.GLFW;

import java.util.List;
import java.util.function.Supplier;

/**
 * The editor's code-completion popup and documentation card.
 */
final class CompletionPopup {
    interface Accepter {
        boolean replace(EditorTab tab, Pos from, Pos to, String text, boolean typing);
    }

    private static final int MAX_ROWS = 8, POPUP_W = 150, DOC_W = 178, CELL = Canvas.CELL;

    private List<LanguageClient.Item> items = List.of();
    private int selected;
    private int scroll;
    private int start;
    private int requestId;

    boolean isOpen() {
        return !items.isEmpty();
    }

    void close() {
        items = List.of();
        requestId++;
    }

    void request(EditorTab tab, Supplier<EditorTab> activeTab, List<String> modules) {
        if (tab == null || !EditorLanguage.available()) return;
        int request = ++requestId;
        Pos at = tab.caret;
        EditorLanguage.complete(tab.languageDoc, tab.doc.text(), at.line(), at.col(), modules)
            .thenAccept(c -> {
                // An answer for where the caret no longer is would be wrong.
                if (request != requestId || tab != activeTab.get() || !tab.caret.equals(at)) return;
                items = c.items();
                selected = 0;
                scroll = 0;
                start = Math.max(0, c.start());
            });
    }

    private String typedWord(EditorTab tab) {
        if (tab == null) return "";
        String line = tab.doc.line(tab.caret.line());
        int col = Math.min(tab.caret.col(), line.length());
        return line.substring(Math.min(start, col), col);
    }

    void accept(EditorTab tab, Accepter accepter) {
        if (tab == null || items.isEmpty()) return;
        String label = items.get(selected).label();
        Pos from = new Pos(tab.caret.line(), Math.min(start, tab.caret.col()));
        accepter.replace(tab, from, tab.caret, label, false);
        close();
    }

    /** Where the popup goes: below the caret's line, or above it if there is no room. */
    private int[] popupBox(EditorTab tab, CodeView.Layout layout, int treeW, int width) {
        int rows = Math.min(MAX_ROWS, items.size());
        int h = rows * 11 + 4;
        int x = layout.colX(tab, start) - 13;
        int y = layout.lineY(tab, tab.caret.line()) + CodeView.LINE_H - 1;
        if (y + h > layout.codeBottom()) y = layout.lineY(tab, tab.caret.line()) - h - 1;
        x = Math.max(treeW + 2, Math.min(x, width - POPUP_W - 2));
        return new int[]{x, y, POPUP_W, h, rows};
    }

    void draw(Canvas c, EditorTheme theme, EditorTab tab, CodeView.Layout layout, int treeW, int width) {
        if (items.isEmpty() || tab == null) return;
        int[] box = popupBox(tab, layout, treeW, width);
        int x = box[0], y = box[1], w = box[2], h = box[3], rows = box[4];
        c.fill(x + 1, y + 1, w, h, 0xFF000000);
        c.fill(x, y, w, h, theme.popup);
        c.frame(x, y, w, h, theme.border);
        String line = tab.doc.line(tab.caret.line());
        int col = Math.min(tab.caret.col(), line.length());
        String prefix = line.substring(Math.min(start, col), col);
        for (int i = 0; i < rows; i++) {
            int index = scroll + i;
            if (index >= items.size()) break;
            LanguageClient.Item item = items.get(index);
            int ry = y + 2 + i * 11;
            if (index == selected) c.fill(x + 1, ry, w - 2, 11, theme.popupSelected);
            c.icon(x + 4, ry + 3, Icons.ITEM, '#', itemColor(theme, item.kind()));
            int nx = x + 13;
            String label = item.label();
            int maxChars = (w - 16) / CELL;
            String shown = label.length() > maxChars ? label.substring(0, maxChars) : label;
            c.mono(nx, ry + 2, shown, theme.text);
            // The letters typed so far, in the accent colour where they match.
            int at = FindBar.indexOfIgnoreCase(shown, prefix, 0);
            if (!prefix.isEmpty() && at >= 0 && at + prefix.length() <= shown.length()) {
                c.mono(nx + at * CELL, ry + 2, shown.substring(at, at + prefix.length()), theme.accent);
            }
            int room = maxChars - shown.length();
            if (room > 1 && !item.detail().isEmpty()) {
                String d = item.detail().length() > room ? item.detail().substring(0, room - 1) + "…" : item.detail();
                c.mono(nx + shown.length() * CELL, ry + 2, d, theme.dim);
            }
        }
        LanguageClient.Item sel = items.get(selected);
        if (!sel.doc().isEmpty() || !sel.detail().isEmpty()) {
            int dx = x + w + 3;
            if (dx + DOC_W > width) dx = x - DOC_W - 3;
            List<String> lines = CodeView.wrap(c, sel.doc(), DOC_W - 10);
            String head = sel.label() + (sel.kind() == LangKinds.ITEM_FUNCTION || sel.kind() == LangKinds.ITEM_METHOD
                ? sel.detail() : "");
            int dh = 14 + (lines.isEmpty() ? 0 : 6 + lines.size() * 10);
            c.fill(dx + 1, y + 1, DOC_W, dh, 0xFF000000);
            c.fill(dx, y, DOC_W, dh, theme.popup);
            c.frame(dx, y, DOC_W, dh, theme.border);
            c.mono(dx + 5, y + 4, head.length() > (DOC_W - 10) / CELL ? head.substring(0, (DOC_W - 10) / CELL) : head,
                theme.token(LangKinds.TOKEN_FUNCTION));
            for (int i = 0; i < lines.size(); i++) c.text(dx + 5, y + 20 + i * 10, lines.get(i), theme.text);
        }
    }

    boolean click(int x, int y, EditorTab tab, CodeView.Layout layout, int treeW, int width, Accepter accepter) {
        if (items.isEmpty() || tab == null) return false;
        int[] box = popupBox(tab, layout, treeW, width);
        if (x >= box[0] && x < box[0] + box[2] && y >= box[1] && y < box[1] + box[3]) {
            int index = scroll + (y - box[1] - 2) / 11;
            if (index >= 0 && index < items.size()) {
                selected = index;
                accept(tab, accepter);
            }
            return true;
        }
        close();
        return false;
    }

    boolean scroll(double sy) {
        if (items.isEmpty()) return false;
        scroll = Math.max(0, Math.min(items.size() - MAX_ROWS, scroll + (int) Math.signum(-sy)));
        return true;
    }

    boolean keyPressed(int key, EditorTab tab, Accepter accepter) {
        if (items.isEmpty()) return false;
        switch (key) {
            case GLFW.GLFW_KEY_DOWN -> selected = Math.min(items.size() - 1, selected + 1);
            case GLFW.GLFW_KEY_UP -> selected = Math.max(0, selected - 1);
            case GLFW.GLFW_KEY_ENTER, GLFW.GLFW_KEY_KP_ENTER -> {
                // With the word already typed in full, there is nothing to take: Enter is a new line.
                if (items.get(selected).label().equals(typedWord(tab))) {
                    close();
                    return false;
                }
                accept(tab, accepter);
            }
            case GLFW.GLFW_KEY_TAB -> accept(tab, accepter);
            default -> {
                return false;
            }
        }
        if (selected < scroll) scroll = selected;
        if (selected >= scroll + MAX_ROWS) scroll = selected - MAX_ROWS + 1;
        return true;
    }

    private static int itemColor(EditorTheme theme, int kind) {
        return switch (kind) {
            case LangKinds.ITEM_KEYWORD -> theme.token(LangKinds.TOKEN_KEYWORD);
            case LangKinds.ITEM_CLASS -> theme.token(LangKinds.TOKEN_CLASS);
            case LangKinds.ITEM_MODULE -> theme.token(LangKinds.TOKEN_MODULE);
            case LangKinds.ITEM_CONSTANT -> theme.token(LangKinds.TOKEN_CONSTANT);
            case LangKinds.ITEM_VARIABLE, LangKinds.ITEM_ATTRIBUTE -> theme.token(LangKinds.TOKEN_SELF);
            default -> theme.token(LangKinds.TOKEN_BUILTIN);
        };
    }
}
