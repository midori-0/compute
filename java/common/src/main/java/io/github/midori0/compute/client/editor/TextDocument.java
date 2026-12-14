package io.github.midori0.compute.client.editor;

import java.nio.charset.StandardCharsets;
import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.Deque;
import java.util.List;

/**
 * The text of one open file, as lines, with undo and redo. Plain Java, so its rules are
 * tested on their own.
 *
 * <p>Positions are a line and a column, both from 0, the column counting Java chars (UTF-16
 * units), as the language service's positions do. Typing in a row (letters at one spot)
 * undoes as one step, as editors usually do.
 */
public final class TextDocument {
    /** A position in the text. */
    public record Pos(int line, int col) implements Comparable<Pos> {
        @Override
        public int compareTo(Pos o) {
            return line != o.line ? Integer.compare(line, o.line) : Integer.compare(col, o.col);
        }

        public static Pos min(Pos a, Pos b) {
            return a.compareTo(b) <= 0 ? a : b;
        }

        public static Pos max(Pos a, Pos b) {
            return a.compareTo(b) >= 0 ? a : b;
        }
    }

    /**
     * What an edit did: {@code removedLines} lines from {@code line} became {@code addedLines}
     * lines. When one line stayed one line, text after {@code col} moved by {@code colDelta}.
     */
    public record Edit(int line, int col, int removedLines, int addedLines, int colDelta) {
    }

    /** Hears about every change, to keep highlighting and errors in place until the next analysis. */
    public interface Listener {
        void edited(Edit edit);
    }

    /** One undoable step: text {@code removed} at {@code from} replaced by {@code inserted}. */
    private record Change(Pos from, String removed, String inserted, Pos caretBefore, Pos caretAfter) {
    }

    private record Step(List<Change> changes, long time, boolean typing) {
    }

    /** Typing within this long of the last key joins the same undo step. */
    private static final long MERGE_NANOS = 1_000_000_000L;
    private static final int MAX_UNDO = 500;

    private final List<String> lines = new ArrayList<>();
    private final Deque<Step> undo = new ArrayDeque<>();
    private final Deque<Step> redo = new ArrayDeque<>();
    private final int maxBytes;
    private int bytes;
    private int version;
    private Listener listener = e -> {
    };

    /**
     * @param text     the file's text; line endings become {@code \n} and tabs four spaces
     * @param maxBytes the largest the text may grow, in UTF-8 bytes
     */
    public TextDocument(String text, int maxBytes) {
        this.maxBytes = maxBytes;
        String normal = text.replace("\r\n", "\n").replace('\r', '\n').replace("\t", "    ");
        lines.addAll(List.of(normal.split("\n", -1)));
        bytes = utf8(normal);
    }

    public void setListener(Listener listener) {
        this.listener = listener;
    }

    /** Changes with every edit. */
    public int version() {
        return version;
    }

    public int lineCount() {
        return lines.size();
    }

    public String line(int i) {
        return lines.get(i);
    }

    public List<String> lines() {
        return List.copyOf(lines);
    }

    public String text() {
        return String.join("\n", lines);
    }

    /** The text's size in UTF-8 bytes, as it is saved. */
    public int bytes() {
        return bytes;
    }

    public Pos end() {
        return new Pos(lines.size() - 1, lines.getLast().length());
    }

    /** A position moved inside the text. */
    public Pos clamp(Pos p) {
        int line = Math.max(0, Math.min(lines.size() - 1, p.line()));
        return new Pos(line, Math.max(0, Math.min(lines.get(line).length(), p.col())));
    }

    /** The text between two positions. */
    public String get(Pos a, Pos b) {
        Pos from = clamp(Pos.min(a, b)), to = clamp(Pos.max(a, b));
        if (from.line() == to.line()) return lines.get(from.line()).substring(from.col(), to.col());
        StringBuilder out = new StringBuilder(lines.get(from.line()).substring(from.col()));
        for (int i = from.line() + 1; i < to.line(); i++) out.append('\n').append(lines.get(i));
        return out.append('\n').append(lines.get(to.line()), 0, to.col()).toString();
    }

    /**
     * Replaces the text between two positions.
     *
     * @param typing whether this is plain typing, which may join the previous undo step
     * @param caret  where the caret was before, restored by undo
     * @return the end of the inserted text, or null if the result would be too large
     */
    public Pos replace(Pos a, Pos b, String text, boolean typing, Pos caret) {
        Pos from = clamp(Pos.min(a, b)), to = clamp(Pos.max(a, b));
        String inserted = text.replace("\r\n", "\n").replace('\r', '\n').replace("\t", "    ");
        String removed = get(from, to);
        if (bytes - utf8(removed) + utf8(inserted) > maxBytes) return null;
        if (removed.isEmpty() && inserted.isEmpty()) return from;
        Pos end = apply(from, to, inserted);
        Change change = new Change(from, removed, inserted, caret, end);
        long now = System.nanoTime();
        Step last = undo.peek();
        boolean merge = typing && last != null && last.typing() && now - last.time() < MERGE_NANOS
            && last.changes().getLast().caretAfter().equals(from) && !inserted.contains("\n") && !inserted.equals(" ");
        if (merge) {
            List<Change> changes = new ArrayList<>(undo.pop().changes());
            changes.add(change);
            undo.push(new Step(changes, now, true));
        } else {
            undo.push(new Step(List.of(change), now, typing));
            while (undo.size() > MAX_UNDO) undo.removeLast();
        }
        redo.clear();
        return end;
    }

    /** Undoes the last step; returns where the caret goes, or null if there is nothing to undo. */
    public Pos undo() {
        Step step = undo.poll();
        if (step == null) return null;
        for (Change c : step.changes().reversed()) apply(c.from(), endOf(c.from(), c.inserted()), c.removed());
        redo.push(step);
        return step.changes().getFirst().caretBefore();
    }

    /** Redoes the last undone step; returns where the caret goes, or null. */
    public Pos redo() {
        Step step = redo.poll();
        if (step == null) return null;
        for (Change c : step.changes()) apply(c.from(), endOf(c.from(), c.removed()), c.inserted());
        undo.push(new Step(step.changes(), 0, false));
        return step.changes().getLast().caretAfter();
    }

    public boolean canUndo() {
        return !undo.isEmpty();
    }

    public boolean canRedo() {
        return !redo.isEmpty();
    }

    private static Pos endOf(Pos from, String text) {
        int nl = text.lastIndexOf('\n');
        if (nl < 0) return new Pos(from.line(), from.col() + text.length());
        return new Pos(from.line() + (int) text.chars().filter(ch -> ch == '\n').count(), text.length() - nl - 1);
    }

    private Pos apply(Pos from, Pos to, String text) {
        String head = lines.get(from.line()).substring(0, from.col());
        String tail = lines.get(to.line()).substring(to.col());
        String[] parts = (head + text + tail).split("\n", -1);
        bytes += utf8(text) - utf8(get(from, to));
        int removedLines = to.line() - from.line() + 1;
        for (int i = 0; i < removedLines; i++) lines.remove(from.line());
        lines.addAll(from.line(), List.of(parts));
        version++;
        Pos end = endOf(from, text);
        // A column shift only means something when one line stays one line.
        int colDelta = removedLines == 1 && parts.length == 1 ? text.length() - (to.col() - from.col()) : 0;
        listener.edited(new Edit(from.line(), from.col(), removedLines, parts.length, colDelta));
        return end;
    }

    private static int utf8(String s) {
        return s.getBytes(StandardCharsets.UTF_8).length;
    }

    /** The UTF-8 bytes to save. */
    public byte[] encode() {
        return text().getBytes(StandardCharsets.UTF_8);
    }
}
