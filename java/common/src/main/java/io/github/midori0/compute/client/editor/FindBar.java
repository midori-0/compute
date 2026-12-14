package io.github.midori0.compute.client.editor;

import io.github.midori0.compute.client.editor.TextDocument.Pos;
import net.minecraft.client.Minecraft;
import org.lwjgl.glfw.GLFW;

import java.util.ArrayList;
import java.util.List;

/**
 * The editor's find and replace bar, with cached case-insensitive match positions per
 * {@code (tab, document version, query)} and UTF-16-safe matching (no {@code toLowerCase}
 * index drift on length-changing characters like {@code 'İ'}).
 */
final class FindBar {
    /** Callbacks back into the editor for applying edits and status messages. */
    interface Host {
        EditorTab activeTab();

        boolean replace(EditorTab tab, Pos from, Pos to, String text, boolean typing);

        void scrollToCaret(EditorTab tab);

        void say(String message, boolean error);
    }

    private static final int MAX_MATCHES = 10_000;

    private boolean open;
    private boolean replaceOpen;
    private boolean focused;
    private boolean replaceFocused;
    private final LineField findField = new LineField(200);
    private final LineField replaceField = new LineField(200);

    // Cached match list for (cacheTab, cacheVersion, cacheQuery).
    private EditorTab cacheTab;
    private int cacheVersion = -1;
    private String cacheQuery;
    private List<Pos> cacheMatches = List.of();

    boolean isOpen() {
        return open;
    }

    boolean isFocused() {
        return open && focused;
    }

    void blur() {
        focused = false;
    }

    void close() {
        open = false;
        focused = false;
    }

    int height() {
        return open ? (replaceOpen ? 28 : 15) : 0;
    }

    String query() {
        return findField.text();
    }

    void openFind(EditorTab tab, boolean showReplace) {
        open = true;
        focused = true;
        replaceFocused = false;
        if (showReplace) replaceOpen = true;
        if (tab != null && tab.hasSelection() && tab.selectionStart().line() == tab.selectionEnd().line()) {
            findField.set(tab.doc.get(tab.selectionStart(), tab.selectionEnd()));
        }
    }

    void setReplaceOpen(boolean show) {
        replaceOpen = show;
    }

    /**
     * Case-insensitive substring search directly in UTF-16 code-unit coordinates, avoiding
     * {@code toLowerCase()} length expansion bugs (e.g. {@code 'İ'} -> {@code "i\u0307"}).
     */
    static int indexOfIgnoreCase(String haystack, String needle, int fromIndex) {
        int nLen = needle.length();
        if (nLen == 0) return fromIndex <= haystack.length() ? Math.max(0, fromIndex) : -1;
        int max = haystack.length() - nLen;
        for (int i = Math.max(0, fromIndex); i <= max; i++) {
            if (haystack.regionMatches(true, i, needle, 0, nLen)) return i;
        }
        return -1;
    }

    /** Matches for {@link #query()} in {@code tab}, cached per {@code (tab, version, query)}. */
    List<Pos> matches(EditorTab tab) {
        String needle = findField.text();
        if (needle.isEmpty() || tab == null) return List.of();
        int version = tab.doc.version();
        if (tab == cacheTab && version == cacheVersion && needle.equals(cacheQuery)) {
            return cacheMatches;
        }
        List<Pos> out = new ArrayList<>();
        int nLen = needle.length();
        for (int i = 0; i < tab.doc.lineCount() && out.size() < MAX_MATCHES; i++) {
            String line = tab.doc.line(i);
            for (int at = indexOfIgnoreCase(line, needle, 0); at >= 0 && out.size() < MAX_MATCHES;
                 at = indexOfIgnoreCase(line, needle, at + nLen)) {
                out.add(new Pos(i, at));
            }
        }
        cacheTab = tab;
        cacheVersion = version;
        cacheQuery = needle;
        cacheMatches = List.copyOf(out);
        return cacheMatches;
    }

    void findNext(Host host, boolean back) {
        EditorTab tab = host.activeTab();
        List<Pos> found = matches(tab);
        if (found.isEmpty()) {
            host.say("No matches for \"" + findField.text() + "\"", true);
            return;
        }
        Pos from = back ? tab.selectionStart() : tab.selectionEnd();
        Pos hit = null;
        if (back) {
            for (Pos p : found) if (p.compareTo(from) < 0) hit = p;
            if (hit == null) hit = found.getLast();
        } else {
            for (Pos p : found) {
                if (p.compareTo(from) >= 0 && !(tab.hasSelection() && p.equals(tab.selectionStart()))) {
                    hit = p;
                    break;
                }
            }
            if (hit == null) hit = found.getFirst();
        }
        tab.anchor = hit;
        tab.caret = new Pos(hit.line(), hit.col() + findField.text().length());
        host.scrollToCaret(tab);
    }

    void replaceOne(Host host) {
        EditorTab tab = host.activeTab();
        if (tab == null) return;
        if (tab.hasSelection() && tab.doc.get(tab.selectionStart(), tab.selectionEnd()).equalsIgnoreCase(findField.text())) {
            host.replace(tab, tab.selectionStart(), tab.selectionEnd(), replaceField.text(), false);
        }
        findNext(host, false);
    }

    void replaceAll(Host host) {
        EditorTab tab = host.activeTab();
        List<Pos> found = matches(tab);
        if (found.isEmpty()) return;
        String needle = findField.text();
        String replacement = replaceField.text();
        String replaced = replaceAllInDocument(tab.doc, needle, replacement);
        // One step to undo, however many were replaced.
        if (host.replace(tab, new Pos(0, 0), tab.doc.end(), replaced, false)) {
            host.say("Replaced " + found.size() + (found.size() == 1 ? " match" : " matches"), false);
        }
    }

    static String replaceAllInDocument(TextDocument doc, String needle, String replacement) {
        StringBuilder out = new StringBuilder();
        int nLen = needle.length();
        for (int i = 0; i < doc.lineCount(); i++) {
            String line = doc.line(i);
            int last = 0;
            for (int at = indexOfIgnoreCase(line, needle, 0); at >= 0; at = indexOfIgnoreCase(line, needle, at + nLen)) {
                out.append(line, last, at).append(replacement);
                last = at + nLen;
            }
            out.append(line, last, line.length());
            if (i + 1 < doc.lineCount()) out.append('\n');
        }
        return out.toString();
    }

    void draw(Canvas c, EditorTheme theme, EditorTab tab, int ex, int top, int width, boolean blinkOn) {
        int h = replaceOpen ? 28 : 15;
        c.fill(ex, top, width - ex, h, theme.panel);
        c.fill(ex, top + h - 1, width - ex, 1, theme.divider);
        c.text(ex + 8, top + 4, "Find", theme.dim);
        int fx = ex + 46, fw = Math.min(200, width - fx - 160);
        findField.draw(c, theme, fx, top + 2, fw, focused && !replaceFocused, blinkOn);
        int count = matches(tab).size();
        c.text(fx + fw + 8, top + 4, count == 0 ? "No matches" : count + (count == 1 ? " match" : " matches"),
            count == 0 && !findField.text().isEmpty() ? theme.error : theme.dim);
        if (replaceOpen) {
            c.text(ex + 8, top + 17, "Replace", theme.dim);
            replaceField.draw(c, theme, fx, top + 15, fw, focused && replaceFocused, blinkOn);
            c.text(fx + fw + 8, top + 17, "Enter replaces, Ctrl+Enter replaces all", theme.faint);
        }
    }

    boolean click(int y, int barTop, int codeTop) {
        if (!open || y >= codeTop) return false;
        replaceFocused = replaceOpen && y >= barTop + 14;
        focused = true;
        return true;
    }

    boolean charTyped(char ch) {
        if (!open || !focused) return false;
        (replaceFocused ? replaceField : findField).type(ch);
        return true;
    }

    boolean keyPressed(Host host, int key, boolean ctrl, boolean shift) {
        if (!open || !focused) return false;
        LineField f = replaceFocused ? replaceField : findField;
        switch (key) {
            case GLFW.GLFW_KEY_ESCAPE -> close();
            case GLFW.GLFW_KEY_ENTER, GLFW.GLFW_KEY_KP_ENTER -> {
                if (replaceFocused && ctrl) replaceAll(host);
                else if (replaceFocused) replaceOne(host);
                else findNext(host, shift);
            }
            case GLFW.GLFW_KEY_TAB -> replaceFocused = replaceOpen && !replaceFocused;
            case GLFW.GLFW_KEY_BACKSPACE -> f.backspace();
            case GLFW.GLFW_KEY_DELETE -> f.delete();
            case GLFW.GLFW_KEY_LEFT -> f.left();
            case GLFW.GLFW_KEY_RIGHT -> f.right();
            case GLFW.GLFW_KEY_HOME -> f.home();
            case GLFW.GLFW_KEY_END -> f.end();
            case GLFW.GLFW_KEY_V -> {
                if (!ctrl) return false;
                f.paste(Minecraft.getInstance().keyboardHandler.getClipboard());
            }
            default -> {
                return false;
            }
        }
        return true;
    }
}
