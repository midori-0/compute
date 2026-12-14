package io.github.midori0.compute.monitor;

import io.github.midori0.compute.monitor.WallTiling.Cell;
import io.github.midori0.compute.monitor.WallTiling.Rect;
import org.junit.jupiter.api.Test;

import java.util.ArrayList;
import java.util.List;

import static org.junit.jupiter.api.Assertions.assertEquals;

class WallTilingTest {
    /** The cells of a picture: each row a string, '#' a monitor. */
    private static List<Cell> cells(String... rows) {
        List<Cell> out = new ArrayList<>();
        for (int r = 0; r < rows.length; r++) {
            for (int c = 0; c < rows[r].length(); c++) {
                if (rows[r].charAt(c) == '#') out.add(new Cell(c, r));
            }
        }
        return out;
    }

    @Test
    void aRectangleIsOneWall() {
        assertEquals(List.of(new Rect(0, 0, 3, 2)), WallTiling.tile(cells("###", "###"), 10, 6));
        assertEquals(List.of(new Rect(0, 0, 1, 1)), WallTiling.tile(cells("#"), 10, 6));
        assertEquals(List.of(), WallTiling.tile(List.of(), 10, 6));
    }

    @Test
    void theLargestRectanglesGoFirst() {
        // An L: the 3 by 2 block, then the column left over.
        assertEquals(List.of(new Rect(0, 0, 3, 2), new Rect(0, 2, 1, 2)),
            WallTiling.tile(cells("###", "###", "#..", "#.."), 10, 6));
        // A block broken out of the middle of a 3 by 3: rows above and below go first, as
        // wide as they are, then the two blocks either side.
        assertEquals(List.of(new Rect(0, 0, 3, 1), new Rect(0, 2, 3, 1), new Rect(0, 1, 1, 1), new Rect(2, 1, 1, 1)),
            WallTiling.tile(cells("###", "#.#", "###"), 10, 6));
    }

    @Test
    void wallsStayWithinTheLargestSize() {
        assertEquals(List.of(new Rect(0, 0, 2, 2), new Rect(2, 0, 1, 2)), WallTiling.tile(cells("###", "###"), 2, 2));
        assertEquals(List.of(new Rect(0, 0, 4, 1), new Rect(4, 0, 4, 1), new Rect(8, 0, 1, 1)),
            WallTiling.tile(cells("#########"), 4, 4));
    }

    @Test
    void positionsNeedNotStartAtZero() {
        List<Cell> cells = List.of(new Cell(-5, 7), new Cell(-4, 7), new Cell(-5, 8), new Cell(-4, 8));
        assertEquals(List.of(new Rect(-5, 7, 2, 2)), WallTiling.tile(cells, 10, 6));
        assertEquals(List.of(new Rect(-5, 7, 2, 2)), WallTiling.tile(List.of(cells.get(3), cells.get(0), cells.get(2),
            cells.get(1), cells.get(0)), 10, 6));
    }
}
