package io.github.midori0.compute.client.editor;

import io.github.midori0.compute.bridge.LangKinds;
import io.github.midori0.compute.client.editor.TextDocument.Pos;
import io.github.midori0.compute.lang.LanguageClient;

import java.util.ArrayList;
import java.util.List;

/**
 * Code-area rendering, editing helpers, and per-version caches for indentation guides and
 * matching brackets.
 */
final class CodeView {
    static final int LINE_H = 11, CELL = Canvas.CELL, SCROLLBAR_W = 7;
    private static final int[] EMPTY_SPANS = new int[0];

    /** Current frame's code-area geometry in editor units. */
    static final class Layout {
        int codeTop, codeBottom, codeX, gutterRight, scrollbarX;

        int codeBottom() {
            return codeBottom;
        }

        int lineY(EditorTab t, int line) {
            return codeTop + 2 + (line - t.scrollLine) * LINE_H;
        }

        int colX(EditorTab t, int col) {
            return codeX + (col - t.scrollCol) * CELL;
        }

        int visibleLines() {
            return Math.max(1, (codeBottom - codeTop - 2) / LINE_H);
        }

        int visibleCols() {
            return Math.max(1, (scrollbarX - codeX - 4) / CELL);
        }
    }

    // Cached indentation table per (tab, docVersion).
    private EditorTab indentTab;
    private int indentVersion = -1;
    private int[] indentCache;

    // Cached bracket match per (tab, docVersion, analysisVersion, caret).
    private EditorTab bracketTab;
    private int bracketDocVersion = -1;
    private int bracketAnalysisVersion = -1;
    private Pos bracketCaret;
    private Pos bracketAt;
    private Pos bracketPartner;

    /** Draws the code view, gutter, highlights, brackets, caret, and scrollbar. */
    void draw(Canvas c, EditorTheme theme, EditorTab tab, Layout layout, int treeW, int width,
              List<Pos> findMatches, int findLen, boolean showCaret, boolean draggingScrollbar,
              OutputPanel.HoverCheck hover, String emptyHint) {
        int ex = treeW + 1;
        c.fill(ex, layout.codeTop, width - ex, layout.codeBottom - layout.codeTop, theme.editor);
        if (tab == null) {
            c.text(ex + 20, layout.codeTop + 20, emptyHint, theme.dim);
            layout.codeX = ex + 36;
            return;
        }
        int digits = Math.max(3, String.valueOf(tab.doc.lineCount()).length());
        layout.gutterRight = ex + 4 + digits * CELL + 4;
        layout.codeX = layout.gutterRight + 8;
        int lines = layout.visibleLines();
        tab.scrollLine = Math.max(0, Math.min(tab.scrollLine, Math.max(0, tab.doc.lineCount() - 1)));
        int first = tab.scrollLine, last = Math.min(tab.doc.lineCount() - 1, first + lines);
        int cols = layout.visibleCols();
        Pos selFrom = tab.selectionStart(), selTo = tab.selectionEnd();

        // Backgrounds: current line, selection, and find matches.
        for (int line = first; line <= last; line++) {
            int y = layout.lineY(tab, line);
            if (line == tab.caret.line() && !tab.hasSelection()) {
                c.fill(ex, y - 1, layout.scrollbarX - ex, LINE_H, theme.line);
            }
            if (tab.hasSelection() && line >= selFrom.line() && line <= selTo.line()) {
                int a = line == selFrom.line() ? selFrom.col() : 0;
                int b = line == selTo.line() ? selTo.col() : tab.doc.line(line).length() + 1;
                drawCells(c, tab, layout, y - 1, a, b, LINE_H, theme.selection, cols);
            }
        }
        if (findLen > 0) {
            for (Pos p : findMatches) {
                if (p.line() >= first && p.line() <= last) {
                    drawCells(c, tab, layout, layout.lineY(tab, p.line()) - 1, p.col(), p.col() + findLen,
                        LINE_H, theme.popupSelected, cols);
                }
            }
        }
        drawIndentGuides(c, theme, tab, layout, first, last);
        // Line numbers, with a dot on lines that have an error.
        for (int line = first; line <= last; line++) {
            int y = layout.lineY(tab, line);
            String num = String.valueOf(line + 1);
            c.mono(layout.gutterRight - num.length() * CELL, y + 1, num,
                line == tab.caret.line() ? theme.text : theme.faint);
            for (LanguageClient.Diagnostic d : tab.diagnostics()) {
                if (d.line() == line) c.icon(ex + 4, y + 2, Icons.DOT, '#', theme.error);
            }
        }
        // The text, coloured by the last analysis using a monotonic span cursor per line.
        boolean colours = EditorLanguage.available();
        c.batch(() -> {
            for (int line = first; line <= last; line++) {
                String text = tab.doc.line(line);
                int[] spans = colours ? tab.spans(line) : EMPTY_SPANS;
                int y = layout.lineY(tab, line) + 1;
                int end = Math.min(text.length(), tab.scrollCol + cols);
                int si = 0;
                for (int col = tab.scrollCol; col < end; col++) {
                    while (si + 2 < spans.length && spans[si] + spans[si + 1] <= col) si += 3;
                    int kind = (si + 2 < spans.length && col >= spans[si]) ? spans[si + 2] : LangKinds.TOKEN_NAME;
                    c.glyph(layout.colX(tab, col), y, text.charAt(col), theme.token(kind));
                }
            }
        });
        // Error underlines: a two-pixel zigzag under the text.
        for (LanguageClient.Diagnostic d : tab.diagnostics()) {
            for (int line = Math.max(first, d.line()); line <= Math.min(last, d.endLine()); line++) {
                int a = line == d.line() ? d.col() : 0;
                int b = line == d.endLine() ? d.endCol() : tab.doc.line(line).length();
                if (b <= a) b = a + 1;
                int x0 = layout.colX(tab, Math.max(a, tab.scrollCol)) - 1;
                int x1 = layout.colX(tab, Math.min(b, tab.scrollCol + cols));
                int y = layout.lineY(tab, line) + 9;
                for (int x = x0; x < x1 + 1; x += 2) c.fill(x, y + ((x - x0) / 2) % 2, 2, 1, theme.error);
            }
        }
        drawBrackets(c, theme, tab, layout, first, last, cols);
        if (showCaret) {
            int col = tab.caret.col();
            if (col >= tab.scrollCol && col <= tab.scrollCol + cols
                && tab.caret.line() >= first && tab.caret.line() <= last) {
                c.fill(layout.colX(tab, col) - 1, layout.lineY(tab, tab.caret.line()) - 1, 1, LINE_H - 1, theme.caret);
            }
        }
        drawScrollbar(c, theme, tab, layout, draggingScrollbar, hover);
    }

    /** Fills a run of character cells on one line, clipped to what shows. */
    private static void drawCells(Canvas c, EditorTab tab, Layout layout, int y, int from, int to, int h,
                                  int color, int cols) {
        int a = Math.max(from, tab.scrollCol), b = Math.min(to, tab.scrollCol + cols + 1);
        if (b > a) c.fill(layout.colX(tab, a) - 1, y, (b - a) * CELL, h, color);
    }

    private void drawIndentGuides(Canvas c, EditorTheme theme, EditorTab tab, Layout layout, int first, int last) {
        int[] indents = indents(tab);
        int caretLine = Math.min(tab.caret.line(), indents.length - 1);
        int caretIndent = caretLine >= 0 ? indents[caretLine] : 0;
        for (int line = first; line <= last; line++) {
            int levels = indents[line] / 4;
            int y = layout.lineY(tab, line) - 1;
            for (int lvl = 0; lvl < levels; lvl++) {
                int col = lvl * 4;
                if (col < tab.scrollCol) continue;
                boolean activeGuide = lvl == caretIndent / 4 - 1 && Math.abs(line - tab.caret.line()) < 40;
                c.fill(layout.colX(tab, col) + 2, y, 1, LINE_H, activeGuide ? theme.guideActive : theme.guide);
            }
        }
    }

    /**
     * Computes every line's indentation in O(lines) (cached per {@code (tab, version)}):
     * a blank line takes the smaller of its nearest non-blank neighbours'.
     */
    int[] indents(EditorTab tab) {
        int version = tab.doc.version();
        if (tab == indentTab && version == indentVersion && indentCache != null) return indentCache;
        int[] computed = computeIndents(tab.doc);
        indentTab = tab;
        indentVersion = version;
        indentCache = computed;
        return computed;
    }

    static int[] computeIndents(TextDocument doc) {
        int n = doc.lineCount();
        int[] raw = new int[n];
        for (int i = 0; i < n; i++) {
            String s = doc.line(i);
            int lead = leadingIndent(s);
            raw[i] = lead == s.length() ? -1 : lead;
        }
        int[] out = new int[n];
        int before = 0;
        for (int i = 0; i < n; i++) {
            if (raw[i] >= 0) before = raw[i];
            out[i] = before;
        }
        int after = 0;
        for (int i = n - 1; i >= 0; i--) {
            if (raw[i] >= 0) after = raw[i];
            else out[i] = Math.min(out[i], after);
        }
        return out;
    }

    private static int leadingIndent(String s) {
        int i = 0, n = s.length();
        while (i < n && Character.isWhitespace(s.charAt(i))) i++;
        return i;
    }

    /** Boxes the bracket beside the caret and its partner (cached per cursor & doc state). */
    private void drawBrackets(Canvas c, EditorTheme theme, EditorTab tab, Layout layout, int first, int last, int cols) {
        updateBracketCache(tab);
        if (bracketAt == null || bracketPartner == null) return;
        drawBracketBox(c, theme, tab, layout, first, last, cols, bracketAt);
        drawBracketBox(c, theme, tab, layout, first, last, cols, bracketPartner);
    }

    private static void drawBracketBox(Canvas c, EditorTheme theme, EditorTab tab, Layout layout,
                                       int first, int last, int cols, Pos p) {
        if (p.line() < first || p.line() > last || p.col() < tab.scrollCol || p.col() > tab.scrollCol + cols) return;
        c.frame(layout.colX(tab, p.col()) - 1, layout.lineY(tab, p.line()) - 1, CELL + 1, LINE_H - 1, theme.dim);
    }

    private void updateBracketCache(EditorTab tab) {
        int docVersion = tab.doc.version();
        int analysisVersion = tab.analysisVersion();
        Pos caret = tab.caret;
        if (tab == bracketTab && docVersion == bracketDocVersion
            && analysisVersion == bracketAnalysisVersion && caret.equals(bracketCaret)) {
            return;
        }
        bracketTab = tab;
        bracketDocVersion = docVersion;
        bracketAnalysisVersion = analysisVersion;
        bracketCaret = caret;
        bracketAt = null;
        bracketPartner = null;

        String line = tab.doc.line(caret.line());
        int col = -1;
        if (caret.col() > 0 && "()[]{}".indexOf(line.charAt(caret.col() - 1)) >= 0) col = caret.col() - 1;
        else if (caret.col() < line.length() && "()[]{}".indexOf(line.charAt(caret.col())) >= 0) col = caret.col();
        if (col < 0 || inStringOrComment(tab, caret.line(), col)) return;
        Pos at = new Pos(caret.line(), col);
        Pos partner = partner(tab, at);
        if (partner != null) {
            bracketAt = at;
            bracketPartner = partner;
        }
    }

    private static int kindAt(int[] spans, int col) {
        for (int i = 0; i + 2 < spans.length; i += 3) {
            if (col >= spans[i] && col < spans[i] + spans[i + 1]) return spans[i + 2];
        }
        return LangKinds.TOKEN_NAME;
    }

    private static boolean inStringOrComment(EditorTab tab, int line, int col) {
        int kind = kindAt(tab.spans(line), col);
        return kind == LangKinds.TOKEN_STRING || kind == LangKinds.TOKEN_COMMENT;
    }

    static Pos partner(EditorTab tab, Pos at) {
        char open = tab.doc.line(at.line()).charAt(at.col());
        String pairs = "()[]{}";
        int idx = pairs.indexOf(open);
        boolean forward = idx % 2 == 0;
        char close = pairs.charAt(forward ? idx + 1 : idx - 1);
        int depth = 0;
        int line = at.line(), col = at.col();
        for (int steps = 0; steps < 200_000; steps++) {
            String s = tab.doc.line(line);
            if (col >= 0 && col < s.length() && !inStringOrComment(tab, line, col)) {
                char ch = s.charAt(col);
                if (ch == open) depth++;
                else if (ch == close && --depth == 0) return new Pos(line, col);
            }
            if (forward) {
                if (++col >= s.length()) {
                    if (++line >= tab.doc.lineCount()) return null;
                    col = -1;
                }
            } else if (--col < 0) {
                if (--line < 0) return null;
                col = tab.doc.line(line).length();
            }
        }
        return null;
    }

    static int[] thumb(EditorTab tab, Layout layout) {
        int trackTop = layout.codeTop + 1, trackH = layout.codeBottom - layout.codeTop - 2;
        int visible = layout.visibleLines();
        int total = Math.max(tab.doc.lineCount(), visible);
        int h = Math.max(10, trackH * visible / total);
        int y = trackTop + (trackH - h) * tab.scrollLine / Math.max(1, total - visible);
        return new int[]{trackTop, trackH, y, h, total};
    }

    private static void drawScrollbar(Canvas c, EditorTheme theme, EditorTab tab, Layout layout,
                                      boolean draggingScrollbar, OutputPanel.HoverCheck hover) {
        c.fill(layout.scrollbarX, layout.codeTop, 1, layout.codeBottom - layout.codeTop, theme.divider);
        int[] t = thumb(tab, layout);
        boolean over = draggingScrollbar || hover.test(layout.scrollbarX, layout.codeTop, SCROLLBAR_W, layout.codeBottom - layout.codeTop);
        c.fill(layout.scrollbarX + 2, Math.min(t[2], t[0] + t[1] - t[3]), 4, t[3], over ? theme.dim : theme.border);
        int total = Math.max(1, tab.doc.lineCount());
        for (LanguageClient.Diagnostic d : tab.diagnostics()) {
            c.fill(layout.scrollbarX + 1, t[0] + d.line() * t[1] / total, 6, 2, theme.error);
        }
        c.fill(layout.scrollbarX + 2, t[0] + tab.caret.line() * t[1] / total, 4, 1, theme.dim);
    }

    /** The error under the mouse, shown in a tooltip. */
    static void drawErrorTooltip(Canvas c, EditorTheme theme, EditorTab tab, Layout layout, Pos at, int width) {
        if (tab == null || at == null) return;
        for (LanguageClient.Diagnostic d : tab.diagnostics()) {
            Pos from = new Pos(d.line(), d.col()), to = new Pos(d.endLine(), Math.max(d.endCol(), d.col() + 1));
            if (at.compareTo(from) < 0 || at.compareTo(to) >= 0) continue;
            List<String> lines = wrap(c, d.message(), 220);
            int w = 12 + Math.max(c.width("SyntaxError"), lines.stream().mapToInt(c::width).max().orElse(0)) + 8;
            int h = 15 + lines.size() * 10 + 2;
            int x = Math.min(layout.colX(tab, d.col()) - CELL, width - w - 2);
            int y = layout.lineY(tab, d.line()) + LINE_H + 1;
            if (y + h > layout.codeBottom) y = layout.lineY(tab, d.line()) - h - 2;
            c.fill(x + 1, y + 1, w, h, 0xFF000000);
            c.fill(x, y, w, h, theme.popup);
            c.frame(x, y, w, h, theme.border);
            c.fill(x, y, 1, h, theme.error);
            c.icon(x + 5, y + 4, Icons.ERROR, '#', theme.error, 'w', theme.popup);
            c.text(x + 15, y + 4, "SyntaxError", theme.error);
            for (int i = 0; i < lines.size(); i++) c.text(x + 5, y + 15 + i * 10, lines.get(i), theme.text);
            return;
        }
    }

    /** Text broken into lines of at most {@code max} units. */
    static List<String> wrap(Canvas c, String text, int max) {
        List<String> out = new ArrayList<>();
        StringBuilder line = new StringBuilder();
        for (String word : text.split(" ")) {
            if (word.isEmpty()) continue;
            String next = line.isEmpty() ? word : line + " " + word;
            if (c.width(next) > max && !line.isEmpty()) {
                out.add(line.toString());
                line = new StringBuilder(word);
            } else {
                line = new StringBuilder(next);
            }
            if (out.size() >= 8) break;
        }
        if (!line.isEmpty() && out.size() < 8) out.add(line.toString());
        return out;
    }

    // ---- word & editing helpers ----

    static boolean isWord(char c) {
        return c == '_' || Character.isLetterOrDigit(c);
    }

    static int wordStart(String line, int col) {
        int i = col;
        while (i > 0 && line.charAt(i - 1) == ' ') i--;
        while (i > 0 && isWord(line.charAt(i - 1))) i--;
        return i == col ? col - 1 : i;
    }

    static int wordEnd(String line, int col) {
        int i = col;
        while (i < line.length() && line.charAt(i) == ' ') i++;
        while (i < line.length() && isWord(line.charAt(i))) i++;
        return i == col ? col + 1 : i;
    }

    static void newline(EditorTab tab, CompletionPopup.Accepter replace) {
        String line = tab.doc.line(tab.caret.line());
        int indent = 0;
        while (indent < line.length() && line.charAt(indent) == ' ') indent++;
        indent = Math.min(indent, tab.caret.col());
        String before = line.substring(0, tab.caret.col()).strip();
        // A line ending in ':' opens a block: one level deeper.
        if (before.endsWith(":")) indent += 4;
        replace.replace(tab, tab.selectionStart(), tab.selectionEnd(), "\n" + " ".repeat(indent), false);
    }

    static void backspace(EditorTab tab, boolean word, CompletionPopup.Accepter replace) {
        if (tab.hasSelection()) {
            replace.replace(tab, tab.selectionStart(), tab.selectionEnd(), "", false);
            return;
        }
        Pos c = tab.caret;
        if (c.col() == 0) {
            if (c.line() > 0) replace.replace(tab, new Pos(c.line() - 1, tab.doc.line(c.line() - 1).length()), c, "", false);
            return;
        }
        String line = tab.doc.line(c.line());
        int from = c.col() - 1;
        if (word) {
            from = wordStart(line, c.col());
        } else if (line.substring(0, c.col()).isBlank()) {
            // In the indentation, Backspace goes back one level.
            from = Math.max(0, (c.col() - 1) / 4 * 4);
        }
        replace.replace(tab, new Pos(c.line(), from), c, "", !word);
    }

    static void delete(EditorTab tab, boolean word, CompletionPopup.Accepter replace) {
        if (tab.hasSelection()) {
            replace.replace(tab, tab.selectionStart(), tab.selectionEnd(), "", false);
            return;
        }
        Pos c = tab.caret;
        String line = tab.doc.line(c.line());
        if (c.col() >= line.length()) {
            if (c.line() + 1 < tab.doc.lineCount()) replace.replace(tab, c, new Pos(c.line() + 1, 0), "", false);
            return;
        }
        int to = word ? wordEnd(line, c.col()) : c.col() + 1;
        replace.replace(tab, c, new Pos(c.line(), to), "", false);
    }

    static void indentLines(EditorTab tab, boolean back, CompletionPopup.Accepter replace) {
        int first = tab.selectionStart().line(), last = tab.selectionEnd().line();
        if (tab.hasSelection() && tab.selectionEnd().col() == 0 && last > first) last--;
        StringBuilder out = new StringBuilder();
        for (int i = first; i <= last; i++) {
            String line = tab.doc.line(i);
            if (back) {
                int n = 0;
                while (n < 4 && n < line.length() && line.charAt(n) == ' ') n++;
                line = line.substring(n);
            } else if (!line.isEmpty()) {
                line = "    " + line;
            }
            out.append(line);
            if (i < last) out.append('\n');
        }
        Pos anchor = new Pos(first, 0), end = new Pos(last, tab.doc.line(last).length());
        if (replace.replace(tab, anchor, end, out.toString(), false)) {
            tab.anchor = anchor;
            tab.caret = new Pos(last, tab.doc.line(last).length());
        }
    }

    static void toggleComment(EditorTab tab, CompletionPopup.Accepter replace) {
        int first = tab.selectionStart().line(), last = tab.selectionEnd().line();
        boolean allComments = true;
        int indent = Integer.MAX_VALUE;
        for (int i = first; i <= last; i++) {
            String line = tab.doc.line(i);
            if (line.isBlank()) continue;
            allComments &= line.stripLeading().startsWith("#");
            indent = Math.min(indent, line.length() - line.stripLeading().length());
        }
        if (indent == Integer.MAX_VALUE) return;
        StringBuilder out = new StringBuilder();
        for (int i = first; i <= last; i++) {
            String line = tab.doc.line(i);
            if (!line.isBlank()) {
                if (allComments) {
                    int at = line.indexOf('#');
                    line = line.substring(0, at) + line.substring(at + (line.startsWith("# ", at) ? 2 : 1));
                } else {
                    line = line.substring(0, indent) + "# " + line.substring(indent);
                }
            }
            out.append(line);
            if (i < last) out.append('\n');
        }
        replace.replace(tab, new Pos(first, 0), new Pos(last, tab.doc.line(last).length()), out.toString(), false);
    }
}
