package io.github.midori0.compute.client.editor;

import io.github.midori0.compute.client.editor.TextDocument.Pos;
import io.github.midori0.compute.lang.Debouncer;
import io.github.midori0.compute.lang.LanguageClient;
import io.github.midori0.compute.lang.Spans;

import java.util.ArrayList;
import java.util.List;

/**
 * One open file: its text, caret and selection, scroll position, and the highlighting and
 * errors of its last analysis. Plain Java apart from the drawing, so its rules are tested
 * on their own.
 *
 * <p>Between an edit and the next analysis, the old highlighting and errors move with the
 * text (a span after the edit point shifts with it), so typing never makes colours jump
 * about while the language service catches up.
 */
public final class EditorTab {
    /** How long typing must pause before the text is analysed. */
    static final long ANALYSIS_DELAY_NANOS = 120_000_000L;

    final String path;
    final TextDocument doc;
    final int languageDoc;
    final Debouncer debouncer = new Debouncer(ANALYSIS_DELAY_NANOS);
    Pos caret = new Pos(0, 0);
    /** The other end of the selection, or null for none. */
    Pos anchor;
    /** The column the caret keeps to while moving up and down. */
    int wantCol;
    int scrollLine;
    int scrollCol;
    int savedVersion;
    /** Whether a save is on its way. */
    boolean saving;
    /** Per line: (column, length, kind) triples. */
    private final List<int[]> spans = new ArrayList<>();
    private final List<LanguageClient.Diagnostic> diagnostics = new ArrayList<>();
    /** Incremented whenever highlighting spans change, so cached views can invalidate. */
    private int analysisVersion;

    public EditorTab(String path, String text, int maxBytes, int languageDoc) {
        this.path = path;
        this.doc = new TextDocument(text, maxBytes);
        this.languageDoc = languageDoc;
        this.savedVersion = doc.version();
        for (int i = 0; i < doc.lineCount(); i++) spans.add(new int[0]);
        doc.setListener(this::edited);
        debouncer.edited(doc.version(), Long.MIN_VALUE / 2);
    }

    public String name() {
        int slash = path.lastIndexOf('/');
        return slash < 0 ? path : path.substring(slash + 1);
    }

    public boolean modified() {
        return doc.version() != savedVersion;
    }

    public boolean hasSelection() {
        return anchor != null && !anchor.equals(caret);
    }

    public Pos selectionStart() {
        return hasSelection() ? Pos.min(anchor, caret) : caret;
    }

    public Pos selectionEnd() {
        return hasSelection() ? Pos.max(anchor, caret) : caret;
    }

    public int analysisVersion() {
        return analysisVersion;
    }

    /** The highlighted spans of a line: (column, length, kind) triples. */
    public int[] spans(int line) {
        return line < spans.size() ? spans.get(line) : new int[0];
    }

    public List<LanguageClient.Diagnostic> diagnostics() {
        return diagnostics;
    }

    /**
     * The text position at a point of the code area, or null where there is no text.
     *
     * @param dx      units right of the first visible column's slot
     * @param dy      units below the first visible line's top; the gap just above it
     *                (negative) belongs to it
     * @param nearest round to the nearest gap between characters and clamp into the text,
     *                as a click does, rather than only answer on a character
     */
    public Pos posAt(int dx, int dy, int lineHeight, int cell, boolean nearest) {
        int line = Math.max(0, scrollLine + Math.floorDiv(Math.max(0, dy), lineHeight));
        if (line >= doc.lineCount()) return nearest ? doc.end() : null;
        int col = scrollCol + (nearest ? Math.floorDiv(dx + cell / 2, cell) : Math.floorDiv(dx, cell));
        if (!nearest && (col < 0 || col >= doc.line(line).length())) return null;
        return doc.clamp(new Pos(line, Math.max(0, col)));
    }

    /** Takes an analysis, if it is for the text as it is now. */
    public boolean apply(LanguageClient.Analysis a) {
        if (a.version() != doc.version()) return false;
        List<List<Integer>> perLine = new ArrayList<>();
        for (int i = 0; i < doc.lineCount(); i++) perLine.add(new ArrayList<>());
        int[] s = a.spans();
        for (int i = 0; i + Spans.STRIDE <= s.length; i += Spans.STRIDE) {
            if (s[i] >= doc.lineCount()) continue;
            List<Integer> line = perLine.get(s[i]);
            line.add(s[i + 1]);
            line.add(s[i + 2]);
            line.add(s[i + 3]);
        }
        spans.clear();
        for (List<Integer> line : perLine) spans.add(line.stream().mapToInt(Integer::intValue).toArray());
        diagnostics.clear();
        diagnostics.addAll(a.diagnostics());
        analysisVersion++;
        return true;
    }

    /** Forgets highlighting and errors, as when the language service is down. */
    public void clearAnalysis() {
        spans.replaceAll(x -> new int[0]);
        diagnostics.clear();
        analysisVersion++;
    }

    /** Keeps highlighting and errors in place across an edit, until the next analysis. */
    private void edited(TextDocument.Edit e) {
        debouncer.edited(doc.version(), System.nanoTime());
        if (e.removedLines() == 1 && e.addedLines() == 1) {
            spans.set(e.line(), shift(spans.get(e.line()), e.col(), e.colDelta()));
        } else {
            int[] first = spans.get(e.line());
            List<Integer> kept = new ArrayList<>();
            for (int i = 0; i + 2 < first.length; i += 3) {
                if (first[i] + first[i + 1] <= e.col()) {
                    kept.add(first[i]);
                    kept.add(first[i + 1]);
                    kept.add(first[i + 2]);
                }
            }
            for (int i = 0; i < e.removedLines(); i++) spans.remove(e.line());
            spans.add(e.line(), kept.stream().mapToInt(Integer::intValue).toArray());
            for (int i = 1; i < e.addedLines(); i++) spans.add(e.line() + i, new int[0]);
        }
        int lineDelta = e.addedLines() - e.removedLines();
        int lastEdited = e.line() + e.removedLines() - 1;
        diagnostics.replaceAll(d -> {
            if (d.endLine() < e.line()) return d;
            if (d.line() > lastEdited) {
                return new LanguageClient.Diagnostic(d.line() + lineDelta, d.col(), d.endLine() + lineDelta, d.endCol(), d.message());
            }
            if (lineDelta == 0 && d.line() == e.line() && d.endLine() == e.line()) {
                int col = d.col() >= e.col() ? Math.max(e.col(), d.col() + e.colDelta()) : d.col();
                int end = d.endCol() > e.col() ? Math.max(col, d.endCol() + e.colDelta()) : d.endCol();
                return new LanguageClient.Diagnostic(d.line(), col, d.endLine(), end, d.message());
            }
            return null;
        });
        diagnostics.removeIf(java.util.Objects::isNull);
    }

    /** A line's spans after {@code delta} chars were inserted (or removed, if negative) at {@code col}. */
    static int[] shift(int[] line, int col, int delta) {
        List<Integer> out = new ArrayList<>();
        for (int i = 0; i + 2 < line.length; i += 3) {
            int start = line[i], len = line[i + 1], kind = line[i + 2];
            int end = start + len;
            if (end <= col) {
                // Before the edit: unchanged.
            } else if (start >= col) {
                start = Math.max(col, start + delta);
                end = Math.max(col, end + delta);
            } else {
                end = Math.max(col, end + delta);
            }
            if (end > start) {
                out.add(start);
                out.add(end - start);
                out.add(kind);
            }
        }
        return out.stream().mapToInt(Integer::intValue).toArray();
    }
}
