package io.github.midori0.compute.lang;

import java.util.Arrays;

/**
 * Decodes the language service's highlighted spans ({@code compute-protocol}'s
 * {@code msg::lang}): each is a line delta, a column (relative on the same line), a length
 * and a kind. The result is flat: {@code line, column, length, kind} per span, absolute.
 */
public final class Spans {
    public static final int STRIDE = 4;

    private Spans() {
    }

    /** @throws IllegalArgumentException if the bytes aren't a valid encoding */
    public static int[] decode(byte[] data) {
        int[] out = new int[Math.min(data.length, 1 << 20) / 4 * STRIDE + STRIDE];
        int n = 0;
        int[] at = {0};
        long line = 0, col = 0;
        while (at[0] < data.length) {
            long deltaLine = leb128(data, at);
            long column = leb128(data, at);
            long length = leb128(data, at);
            if (at[0] >= data.length) throw new IllegalArgumentException("truncated span");
            int kind = data[at[0]++] & 0xff;
            line += deltaLine;
            col = deltaLine == 0 ? col + column : column;
            if (line > Integer.MAX_VALUE || col > Integer.MAX_VALUE || length > Integer.MAX_VALUE) {
                throw new IllegalArgumentException("span out of range");
            }
            if (n + STRIDE > out.length) out = Arrays.copyOf(out, out.length * 2);
            out[n++] = (int) line;
            out[n++] = (int) col;
            out[n++] = (int) length;
            out[n++] = kind;
        }
        return Arrays.copyOf(out, n);
    }

    private static long leb128(byte[] data, int[] at) {
        long v = 0;
        for (int shift = 0; shift < 35; shift += 7) {
            if (at[0] >= data.length) throw new IllegalArgumentException("truncated span");
            int b = data[at[0]++] & 0xff;
            v |= (long) (b & 0x7f) << shift;
            if ((b & 0x80) == 0) return v;
        }
        throw new IllegalArgumentException("number too long");
    }
}
