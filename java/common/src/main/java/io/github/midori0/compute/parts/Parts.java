package io.github.midori0.compute.parts;

/**
 * A computer's parts: the slots of its parts screen, and what each level of
 * memory and graphics card gives. Every computer is the same block; its parts set its
 * specs, so a new kind of part reaches every computer at once.
 */
public final class Parts {
    /** Slots of the parts screen, and of the computer's part storage. */
    public static final int HARD_DRIVE = 0, MEMORY = 1, GRAPHICS_CARD = 2, SLOTS = 3;

    private static final long MIB = 1024 * 1024;
    /** Memory by level, from level 1. */
    private static final long[] MEMORY_BYTES = {MIB, 2 * MIB, 4 * MIB};
    /**
     * Graphics card resolutions by level, from level 1: all 16:9 with square pixels, and
     * text keeps its size, so a higher level shows more lines.
     */
    private static final int[][] RESOLUTION = {{128, 72}, {192, 108}, {256, 144}, {320, 180}};

    public static final int MEMORY_LEVELS = MEMORY_BYTES.length;
    public static final int GRAPHICS_LEVELS = RESOLUTION.length;
    /** Height of a line of text in screen pixels, the same on every computer. */
    public static final int LINE_HEIGHT = 6;

    private Parts() {
    }

    /** Memory of the given level in bytes; out-of-range levels count as the nearest one. */
    public static long memory(int level) {
        return MEMORY_BYTES[clamp(level, MEMORY_LEVELS)];
    }

    /** Screen width of a graphics card of the given level, in pixels. */
    public static int width(int level) {
        return RESOLUTION[clamp(level, GRAPHICS_LEVELS)][0];
    }

    /** Screen height of a graphics card of the given level, in pixels. */
    public static int height(int level) {
        return RESOLUTION[clamp(level, GRAPHICS_LEVELS)][1];
    }

    private static int clamp(int level, int levels) {
        return Math.max(1, Math.min(levels, level)) - 1;
    }
}
