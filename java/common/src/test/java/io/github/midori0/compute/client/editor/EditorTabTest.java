package io.github.midori0.compute.client.editor;

import io.github.midori0.compute.client.editor.TextDocument.Pos;
import io.github.midori0.compute.lang.LanguageClient.Analysis;
import io.github.midori0.compute.lang.LanguageClient.Diagnostic;
import org.junit.jupiter.api.Test;

import java.util.List;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

class EditorTabTest {
    private static final Pos START = new Pos(0, 0);

    @Test
    void shiftsSpansAfterAnInsertAndShrinksThemOnDelete() {
        int[] line = {0, 3, 1, 4, 2, 2, 8, 3, 3};
        // Two chars typed at column 4: the first span stays, the others move.
        assertArrayEquals(new int[] {0, 3, 1, 6, 2, 2, 10, 3, 3}, EditorTab.shift(line, 4, 2));
        // Typing inside a span grows it.
        assertArrayEquals(new int[] {0, 5, 1, 6, 2, 2, 10, 3, 3}, EditorTab.shift(line, 1, 2));
        // Deleting columns 3..9 removes the middle span and clips the last.
        assertArrayEquals(new int[] {0, 3, 1, 3, 2, 3}, EditorTab.shift(line, 3, -6));
    }

    @Test
    void takesOnlyAnAnalysisOfTheCurrentText() {
        EditorTab tab = new EditorTab("/a.py", "x = 1\ny", 1000, 1);
        int version = tab.doc.version();
        Analysis stale = new Analysis(1, version - 1, new int[] {0, 0, 1, 5}, List.of());
        assertFalse(tab.apply(stale));
        assertArrayEquals(new int[0], tab.spans(0));

        // (line, col, length, kind); a span past the last line is ignored.
        Analysis fresh = new Analysis(1, version, new int[] {0, 0, 1, 5, 1, 0, 1, 5, 9, 0, 1, 1},
            List.of(new Diagnostic(1, 0, 1, 1, "name 'y' is not defined")));
        assertTrue(tab.apply(fresh));
        assertArrayEquals(new int[] {0, 1, 5}, tab.spans(0));
        assertArrayEquals(new int[] {0, 1, 5}, tab.spans(1));
        assertEquals(1, tab.diagnostics().size());
    }

    @Test
    void highlightingAndErrorsFollowEditsUntilTheNextAnalysis() {
        EditorTab tab = new EditorTab("/a.py", "a\nb = c\nd", 1000, 1);
        tab.apply(new Analysis(1, tab.doc.version(), new int[] {1, 4, 1, 5, 2, 0, 1, 5},
            List.of(new Diagnostic(1, 4, 1, 5, "c?"), new Diagnostic(2, 0, 2, 1, "d?"))));

        // Typing on line 1 before the error moves it along.
        tab.doc.replace(new Pos(1, 0), new Pos(1, 0), "bb", true, START);
        assertArrayEquals(new int[] {6, 1, 5}, tab.spans(1));
        assertEquals(new Diagnostic(1, 6, 1, 7, "c?"), tab.diagnostics().get(0));

        // A new line above moves everything below down a line.
        tab.doc.replace(new Pos(0, 1), new Pos(0, 1), "\n", true, START);
        assertEquals(new Diagnostic(2, 6, 2, 7, "c?"), tab.diagnostics().get(0));
        assertEquals(new Diagnostic(3, 0, 3, 1, "d?"), tab.diagnostics().get(1));
        assertArrayEquals(new int[] {6, 1, 5}, tab.spans(2));
        assertArrayEquals(new int[] {0, 1, 5}, tab.spans(3));

        // Joining the error's line to the one above drops it until the text is analysed.
        tab.doc.replace(new Pos(1, 0), new Pos(2, 0), "", false, START);
        assertEquals(List.of(new Diagnostic(2, 0, 2, 1, "d?")), tab.diagnostics());
    }

    @Test
    void findsTheTextUnderThePointerAtEveryEdge() {
        EditorTab tab = new EditorTab("/a.py", "ab\ncd\n", 1000, 1);
        int lh = 11, cell = 6;
        // The gap just above the first line belongs to it (this once read line -1 and crashed).
        assertEquals(new Pos(0, 0), tab.posAt(0, -1, lh, cell, false));
        assertEquals(new Pos(0, 0), tab.posAt(0, -1, lh, cell, true));
        assertEquals(new Pos(1, 1), tab.posAt(6, 11, lh, cell, false));
        // Past a line's end, or below the text: no character; a click goes to the nearest place.
        assertEquals(null, tab.posAt(12, 0, lh, cell, false));
        assertEquals(new Pos(0, 2), tab.posAt(40, 0, lh, cell, true));
        assertEquals(null, tab.posAt(0, 100, lh, cell, false));
        assertEquals(tab.doc.end(), tab.posAt(0, 100, lh, cell, true));
        // Left of the first column (the gutter side).
        assertEquals(null, tab.posAt(-3, 0, lh, cell, false));
        assertEquals(new Pos(0, 0), tab.posAt(-30, 0, lh, cell, true));
        // Scrolled: the first visible line and column are where the code area starts.
        tab.scrollLine = 1;
        tab.scrollCol = 1;
        assertEquals(new Pos(1, 1), tab.posAt(0, -1, lh, cell, false));
        assertEquals(new Pos(1, 1), tab.posAt(0, 5, lh, cell, false));
    }

    @Test
    void knowsWhenItHasUnsavedChanges() {
        EditorTab tab = new EditorTab("/dir/main.py", "", 1000, 1);
        assertEquals("main.py", tab.name());
        assertFalse(tab.modified());
        tab.doc.replace(START, START, "x", true, START);
        assertTrue(tab.modified());
        tab.savedVersion = tab.doc.version();
        assertFalse(tab.modified());
        tab.doc.undo();
        assertTrue(tab.modified(), "undoing past a save is a change too");
    }
}
