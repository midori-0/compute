package io.github.midori0.compute.client;

import io.github.midori0.compute.bridge.ScreenOps;

import java.nio.BufferUnderflowException;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.StandardCharsets;
import java.util.Iterator;
import java.util.LinkedHashMap;
import java.util.Map;

/**
 * The client's copy of a computer's screen, kept up to date from the VM's screen updates
 * (see {@code compute-protocol}'s {@code msg::screen} for the format and the draw-order
 * rules). Rendering lives in {@link ComputerScreen}; this class has no Minecraft
 * dependencies.
 */
public final class ScreenState {
    /** Maximum number of text pieces kept on one screen (matches the VM's cap). */
    public static final int MAX_TEXTS = 4096;
    /** Maximum text or cursor line height in screen pixels. */
    public static final int MAX_LINE_HEIGHT = ScreenOps.MAX_SIZE;

    /** A piece of text, drawn with Minecraft's font. */
    public static final class Text {
        public final int x, y, lineHeight, color;
        public final String text;
        /**
         * Pixels drawn after this text, one bit per pixel of its bounds' columns inside the
         * screen (from column {@code max(x, 0)}), row by row.
         */
        public int maskWidth, maskHeight;
        public byte[] mask = new byte[0];

        Text(int x, int y, int lineHeight, int color, String text) {
            this.x = x;
            this.y = y;
            this.lineHeight = lineHeight;
            this.color = color;
            this.text = text;
        }

        /** This text moved up by {@code dy}, with an empty mask: it now lies on top of the pixels. */
        Text moved(int dy) {
            return new Text(x, y - dy, lineHeight, color, text);
        }

        public boolean hasMask() {
            return maskWidth > 0 && maskHeight > 0 && mask.length > 0;
        }

        public boolean masked(int bx, int by) {
            int i = by * maskWidth + bx;
            return i >= 0 && i / 8 < mask.length && (mask[i / 8] >> (i % 8) & 1) != 0;
        }
    }

    private int width;
    private int height;
    private int[] pixels = new int[0];
    /** Oldest first: the order they are drawn in. */
    private final Map<Integer, Text> texts = new LinkedHashMap<>();
    private int cursorX, cursorY, cursorLineHeight, cursorColor = 0xFFFFFF;
    private boolean cursorVisible;
    private boolean pixelsChanged = true;
    /** Counts the updates applied, so a renderer that draws only on change can tell. */
    private int version;

    public ScreenState(int width, int height) {
        resize(width, height);
    }

    private void resize(int width, int height) {
        this.width = width;
        this.height = height;
        this.pixels = new int[width * height];
        this.texts.clear();
        this.pixelsChanged = true;
    }

    /** Blanks the screen: black, with no text and no cursor, as a computer that is off shows. */
    public void clear() {
        resize(width, height);
        cursorVisible = false;
    }

    public int width() {
        return width;
    }

    public int height() {
        return height;
    }

    /** The pixel at (x, y) as 0xRRGGBB. */
    public int pixel(int x, int y) {
        return pixels[y * width + x];
    }

    public Iterable<Text> texts() {
        return texts.values();
    }

    public int cursorX() {
        return cursorX;
    }

    public int cursorY() {
        return cursorY;
    }

    public int cursorLineHeight() {
        return cursorLineHeight;
    }

    public int cursorColor() {
        return cursorColor;
    }

    public boolean cursorVisible() {
        return cursorVisible;
    }

    /** How many updates have been applied: it changes whenever the screen may have. */
    public int version() {
        return version;
    }

    /** Whether pixels changed since the last call; the renderer re-uploads its texture then. */
    public boolean takePixelsChanged() {
        boolean changed = pixelsChanged;
        pixelsChanged = false;
        return changed;
    }

    /**
     * Applies one screen update. The server only forwards what the VM sent, but nothing from
     * the network is trusted: a malformed update is ignored from the bad operation on.
     */
    public void apply(byte[] update) {
        version++;
        ByteBuffer in = ByteBuffer.wrap(update).order(ByteOrder.LITTLE_ENDIAN);
        try {
            int w = Short.toUnsignedInt(in.getShort());
            int h = Short.toUnsignedInt(in.getShort());
            if (w == 0 || h == 0 || w > ScreenOps.MAX_SIZE || h > ScreenOps.MAX_SIZE) return;
            if (w != width || h != height) resize(w, h);
            while (in.hasRemaining()) {
                int op = in.get();
                switch (op) {
                    case ScreenOps.RESET -> {
                        java.util.Arrays.fill(pixels, 0);
                        texts.clear();
                        pixelsChanged = true;
                    }
                    case ScreenOps.SCROLL -> scroll(in.getShort());
                    case ScreenOps.PIXELS -> {
                        int x = Short.toUnsignedInt(in.getShort()), y = Short.toUnsignedInt(in.getShort());
                        int rw = Short.toUnsignedInt(in.getShort()), rh = Short.toUnsignedInt(in.getShort());
                        if (x + rw > width || y + rh > height) return;
                        for (int row = y; row < y + rh; row++) {
                            for (int col = x; col < x + rw; col++) {
                                pixels[row * width + col] = rgb(in);
                            }
                        }
                        pixelsChanged = true;
                    }
                    case ScreenOps.RUNS -> {
                        int x = Short.toUnsignedInt(in.getShort()), y = Short.toUnsignedInt(in.getShort());
                        int rw = Short.toUnsignedInt(in.getShort()), rh = Short.toUnsignedInt(in.getShort());
                        int n = in.getInt();
                        if (x + rw > width || y + rh > height || n < 0 || n > in.remaining()) return;
                        if (!runs(in, in.position() + n, x, y, rw, rh)) return;
                    }
                    case ScreenOps.TEXT -> {
                        int id = in.getInt();
                        int x = in.getShort(), y = in.getShort();
                        int lh = Math.max(1, Math.min(MAX_LINE_HEIGHT, Short.toUnsignedInt(in.getShort())));
                        int color = rgb(in);
                        byte[] bytes = new byte[Short.toUnsignedInt(in.getShort())];
                        in.get(bytes);
                        if (texts.size() < MAX_TEXTS || texts.containsKey(id)) {
                            texts.put(id, new Text(x, y, lh, color, new String(bytes, StandardCharsets.UTF_8)));
                        }
                    }
                    case ScreenOps.REMOVE -> texts.remove(in.getInt());
                    case ScreenOps.MASK -> {
                        int id = in.getInt();
                        int mw = Short.toUnsignedInt(in.getShort()), mh = Short.toUnsignedInt(in.getShort());
                        // A mask covers at most the screen.
                        if (mw > width || mh > height) return;
                        byte[] bits = new byte[(mw * mh + 7) / 8];
                        in.get(bits);
                        Text t = texts.get(id);
                        if (t != null) {
                            t.maskWidth = mw;
                            t.maskHeight = mh;
                            t.mask = bits;
                        }
                    }
                    case ScreenOps.CURSOR -> {
                        cursorX = in.getShort();
                        cursorY = in.getShort();
                        cursorLineHeight = Math.max(1, Math.min(MAX_LINE_HEIGHT, Short.toUnsignedInt(in.getShort())));
                        cursorColor = rgb(in);
                        cursorVisible = in.get() != 0;
                    }
                    default -> {
                        return;
                    }
                }
            }
        } catch (BufferUnderflowException | IndexOutOfBoundsException e) {
            // Truncated or inconsistent update: keep what was applied.
        }
    }

    /**
     * Fills a rectangle from runs of one colour, which must end at {@code end} and cover it
     * exactly. Returns false for runs that don't.
     */
    private boolean runs(ByteBuffer in, int end, int x, int y, int rw, int rh) {
        if (rw == 0 || rh == 0) return in.position() == end;
        int total = rw * rh;
        int done = 0;
        int row = y;
        int col = 0;
        pixelsChanged = true;
        while (in.position() < end) {
            int count = count(in);
            if (count < 1 || count > total - done) return false;
            int color = rgb(in);
            if (in.position() > end) return false;
            done += count;
            int left = count;
            while (left > 0) {
                int take = Math.min(left, rw - col);
                int base = row * width + x + col;
                java.util.Arrays.fill(pixels, base, base + take, color);
                col += take;
                if (col == rw) {
                    col = 0;
                    row++;
                }
                left -= take;
            }
        }
        return done == total;
    }

    /** A LEB128 count, or -1 if it is longer than any count can be. */
    private static int count(ByteBuffer in) {
        int value = 0;
        for (int shift = 0; shift < 28; shift += 7) {
            int b = in.get();
            value |= (b & 0x7F) << shift;
            if ((b & 0x80) == 0) return value;
        }
        return -1;
    }

    private static int rgb(ByteBuffer in) {
        return (in.get() & 0xFF) << 16 | (in.get() & 0xFF) << 8 | (in.get() & 0xFF);
    }

    /** Moves the text (not the pixels) and clears every mask, as the VM does. */
    private void scroll(int dy) {
        if (dy == 0) return;
        Iterator<Map.Entry<Integer, Text>> it = texts.entrySet().iterator();
        while (it.hasNext()) {
            Map.Entry<Integer, Text> e = it.next();
            Text moved = e.getValue().moved(dy);
            // Text that leaves the screen entirely is dropped, as the VM does.
            if (moved.y + moved.lineHeight <= 0 || moved.y >= height) it.remove();
            else e.setValue(moved);
        }
    }
}
