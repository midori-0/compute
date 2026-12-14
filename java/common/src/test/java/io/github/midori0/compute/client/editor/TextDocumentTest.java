package io.github.midori0.compute.client.editor;

import io.github.midori0.compute.client.editor.TextDocument.Edit;
import io.github.midori0.compute.client.editor.TextDocument.Pos;
import org.junit.jupiter.api.Test;

import java.util.ArrayList;
import java.util.List;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

class TextDocumentTest {
    private static final Pos START = new Pos(0, 0);

    @Test
    void loadsWithPlainLineEndsAndSpacesForTabs() {
        TextDocument doc = new TextDocument("a\r\n\tb\rc", 1000);
        assertEquals(List.of("a", "    b", "c"), doc.lines());
        assertEquals("a\n    b\nc", doc.text());
        assertEquals(9, doc.bytes());
    }

    @Test
    void replacesAcrossLinesAndReturnsTheEnd() {
        TextDocument doc = new TextDocument("one\ntwo\nthree", 1000);
        Pos end = doc.replace(new Pos(0, 1), new Pos(2, 2), "X\nYZ", false, START);
        assertEquals("oX\nYZree", doc.text());
        assertEquals(new Pos(1, 2), end);
        assertEquals("X\nYZ", doc.get(new Pos(0, 1), new Pos(1, 2)));
    }

    @Test
    void undoAndRedoRestoreTextAndCaret() {
        TextDocument doc = new TextDocument("print(1)", 1000);
        Pos caret = new Pos(0, 8);
        doc.replace(caret, caret, "\nx = 2", false, caret);
        doc.replace(new Pos(0, 0), new Pos(0, 5), "show", false, new Pos(1, 5));
        assertEquals("show(1)\nx = 2", doc.text());

        assertEquals(new Pos(1, 5), doc.undo());
        assertEquals("print(1)\nx = 2", doc.text());
        assertEquals(caret, doc.undo());
        assertEquals("print(1)", doc.text());
        assertNull(doc.undo());

        assertEquals(new Pos(1, 5), doc.redo());
        assertEquals("print(1)\nx = 2", doc.text());
        assertTrue(doc.canRedo());
        doc.replace(START, START, "#", false, START);
        assertFalse(doc.canRedo(), "a new edit drops what could be redone");
    }

    @Test
    void typingInARowUndoesAsOneStepAndANewLineOrSpaceStartsTheNext() {
        TextDocument doc = new TextDocument("", 1000);
        Pos p = START;
        for (char c : "ab cd\nef".toCharArray()) p = doc.replace(p, p, String.valueOf(c), true, p);
        assertEquals("ab cd\nef", doc.text());
        assertEquals(new Pos(0, 5), doc.undo());
        assertEquals("ab cd", doc.text());
        assertEquals(new Pos(0, 2), doc.undo());
        assertEquals("ab", doc.text());
        assertEquals(START, doc.undo());
        assertEquals("", doc.text());
    }

    @Test
    void refusesToGrowPastTheLimitCountingUtf8() {
        TextDocument doc = new TextDocument("ab", 5);
        int version = doc.version();
        // "é" is two bytes: 2 + 2 = 4 fits, 4 + 2 = 6 doesn't.
        assertEquals(new Pos(0, 3), doc.replace(new Pos(0, 2), new Pos(0, 2), "é", false, START));
        assertNull(doc.replace(new Pos(0, 3), new Pos(0, 3), "é", false, START));
        assertEquals("abé", doc.text());
        assertEquals(version + 1, doc.version());
        // Replacing text that is there may still fit.
        doc.replace(START, new Pos(0, 2), "é", false, START);
        assertEquals("éé", doc.text());
        assertArrayEquals("éé".getBytes(java.nio.charset.StandardCharsets.UTF_8), doc.encode());
    }

    @Test
    void clampsPositionsOutsideTheText() {
        TextDocument doc = new TextDocument("ab\ncd", 100);
        assertEquals(new Pos(1, 2), doc.clamp(new Pos(9, 9)));
        assertEquals(START, doc.clamp(new Pos(-3, -1)));
        assertEquals("b\ncd", doc.get(new Pos(0, 1), new Pos(7, 9)));
        assertEquals("b\n", doc.get(new Pos(0, 1), new Pos(7, 0)));
    }

    @Test
    void tellsTheListenerWhatChanged() {
        TextDocument doc = new TextDocument("abc\ndef", 100);
        List<Edit> edits = new ArrayList<>();
        doc.setListener(edits::add);
        doc.replace(new Pos(0, 1), new Pos(0, 2), "XY", false, START);
        doc.replace(new Pos(0, 3), new Pos(1, 1), "", false, START);
        assertEquals(List.of(new Edit(0, 1, 1, 1, 1), new Edit(0, 3, 2, 1, 0)), edits);
        assertEquals("aXYef", doc.text());
    }
}
