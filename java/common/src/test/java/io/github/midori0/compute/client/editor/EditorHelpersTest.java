package io.github.midori0.compute.client.editor;

import io.github.midori0.compute.client.editor.TextDocument.Pos;
import org.junit.jupiter.api.Test;

import java.util.List;

import static org.junit.jupiter.api.Assertions.*;

class EditorHelpersTest {
    @Test
    void findAndReplaceAllHandlesUtf16CaseExpansionWithoutThrowing() {
        // U+0130 ('İ') expands to 2 UTF-16 chars under String.toLowerCase(Locale.ROOT).
        TextDocument doc = new TextDocument("\u0130foo\u0130 BAR bar", 10_000);
        String replaced = FindBar.replaceAllInDocument(doc, "bar", "baz");
        assertEquals("\u0130foo\u0130 baz baz", replaced);

        assertEquals(6, FindBar.indexOfIgnoreCase("\u0130foo\u0130 BAR", "bar", 0));
        assertEquals(1, FindBar.indexOfIgnoreCase("\u0130foo", "FOO", 0));
    }

    @Test
    void findBarCachesMatchesPerTabVersionAndQuery() {
        FindBar bar = new FindBar();
        EditorTab tab = new EditorTab("/a.py", "alpha beta alpha\nALPHA", 10_000, 1);
        tab.anchor = new Pos(0, 0);
        tab.caret = new Pos(0, 5);
        bar.openFind(tab, false);
        List<Pos> first = bar.matches(tab);
        List<Pos> second = bar.matches(tab);
        assertSame(first, second, "unchanged doc/query returns cached match list");
        assertEquals(List.of(new Pos(0, 0), new Pos(0, 11), new Pos(1, 0)), first);

        tab.doc.replace(new Pos(1, 0), new Pos(1, 5), "gamma", false, tab.caret);
        List<Pos> afterEdit = bar.matches(tab);
        assertNotSame(first, afterEdit);
        assertEquals(List.of(new Pos(0, 0), new Pos(0, 11)), afterEdit);
    }

    @Test
    void computeIndentsMatchesNeighbourMinimumForBlankLines() {
        TextDocument doc = new TextDocument("\n    a\n\n        b\n\n    c\n\n", 10_000);
        assertArrayEquals(new int[]{0, 4, 4, 8, 4, 4, 0, 0}, CodeView.computeIndents(doc));
    }
}
