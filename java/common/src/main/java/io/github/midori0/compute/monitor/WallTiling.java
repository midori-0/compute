package io.github.midori0.compute.monitor;

import java.util.ArrayList;
import java.util.Collection;
import java.util.List;

/**
 * Splits monitors that face the same way in one plane into walls: rectangles no
 * larger than the server allows, the largest first. Positions are columns from the left and
 * rows from the top, as a player facing the monitors sees them.
 *
 * <p>Nothing here touches the world, so it can be tested on its own.
 */
public final class WallTiling {
    /** A wall: its top left block's column and row, and its size in blocks. */
    public record Rect(int col, int row, int width, int height) {
        public boolean contains(int c, int r) {
            return c >= col && c < col + width && r >= row && r < row + height;
        }
    }

    /** A block's column and row. */
    public record Cell(int col, int row) {
    }

    private WallTiling() {
    }

    /**
     * Covers {@code cells} with walls of at most {@code maxWidth} by {@code maxHeight}: the
     * largest that fits goes first, then the largest in what is left, and so on. Of walls as
     * large, the one whose top left is highest goes first, then leftmost, then the widest.
     * The same cells always give the same walls.
     */
    public static List<Rect> tile(Collection<Cell> cells, int maxWidth, int maxHeight) {
        if (cells.isEmpty()) return List.of();
        int minCol = Integer.MAX_VALUE, minRow = Integer.MAX_VALUE, maxCol = Integer.MIN_VALUE, maxRow = Integer.MIN_VALUE;
        for (Cell c : cells) {
            minCol = Math.min(minCol, c.col());
            minRow = Math.min(minRow, c.row());
            maxCol = Math.max(maxCol, c.col());
            maxRow = Math.max(maxRow, c.row());
        }
        int w = maxCol - minCol + 1, h = maxRow - minRow + 1;
        boolean[][] left = new boolean[h][w];
        int count = 0;
        for (Cell c : cells) {
            if (!left[c.row() - minRow][c.col() - minCol]) count++;
            left[c.row() - minRow][c.col() - minCol] = true;
        }
        List<Rect> walls = new ArrayList<>();
        // runs[r][c]: how many cells from (c, r) rightward are left, up to maxWidth.
        int[][] runs = new int[h][w];
        while (count > 0) {
            for (int r = 0; r < h; r++) {
                int run = 0;
                for (int c = w - 1; c >= 0; c--) {
                    run = left[r][c] ? Math.min(run + 1, maxWidth) : 0;
                    runs[r][c] = run;
                }
            }
            Rect best = null;
            int bestArea = 0;
            for (int r = 0; r < h; r++) {
                for (int c = 0; c < w; c++) {
                    int width = Integer.MAX_VALUE;
                    for (int dy = 0; dy < maxHeight && r + dy < h && runs[r + dy][c] > 0; dy++) {
                        width = Math.min(width, runs[r + dy][c]);
                        int area = width * (dy + 1);
                        if (area > bestArea) {
                            bestArea = area;
                            best = new Rect(c, r, width, dy + 1);
                        }
                    }
                }
            }
            for (int r = best.row(); r < best.row() + best.height(); r++) {
                for (int c = best.col(); c < best.col() + best.width(); c++) left[r][c] = false;
            }
            count -= bestArea;
            walls.add(new Rect(best.col() + minCol, best.row() + minRow, best.width(), best.height()));
        }
        return walls;
    }
}
