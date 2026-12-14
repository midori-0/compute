package io.github.midori0.compute.config;

import io.github.midori0.compute.bridge.ScreenOps;

/**
 * The server config's {@code [monitor]} values.
 *
 * @param pixelsPerBlock pixels along each side of one monitor block
 * @param maxWidth       the widest a monitor wall may be, in blocks
 * @param maxHeight      the tallest a monitor wall may be, in blocks
 * @param viewDistance   how far away, in blocks, players are sent monitors' pictures
 */
public record MonitorSettings(int pixelsPerBlock, int maxWidth, int maxHeight, int viewDistance) {
    public static final MonitorSettings DEFAULTS = new MonitorSettings(64, 10, 6, 64);

    public static final int MIN_PIXELS_PER_BLOCK = 16;
    public static final int MAX_PIXELS_PER_BLOCK = 128;
    /** The most pixels a wall may have along either side: the most a screen can have. */
    public static final int MAX_PIXELS = ScreenOps.MAX_SIZE;
    public static final int MAX_BLOCKS = MAX_PIXELS / MIN_PIXELS_PER_BLOCK;
    public static final int MIN_VIEW_DISTANCE = 8;
    public static final int MAX_VIEW_DISTANCE = 256;
    /** Text's height in pixels until a program sets it: one font pixel per screen pixel. */
    public static final int LINE_HEIGHT = 9;

    /** The most blocks of a wall's side that fit in {@link #MAX_PIXELS} at {@code pixelsPerBlock}. */
    public static int blocksThatFit(int pixelsPerBlock) {
        return MAX_PIXELS / pixelsPerBlock;
    }
}
