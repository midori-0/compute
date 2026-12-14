package io.github.midori0.compute.disc;

import java.util.Locale;

/** Byte counts as players read them: 1 KB is 1024 bytes, as everywhere in Compute. */
public final class Sizes {
    private Sizes() {
    }

    public static String format(long bytes) {
        if (bytes < 1024) return bytes + (bytes == 1 ? " byte" : " bytes");
        if (bytes < 1024 * 1024) return trim(bytes / 1024.0) + " KB";
        return trim(bytes / (1024.0 * 1024.0)) + " MB";
    }

    /** One decimal, dropped when it is zero: 96 KB, 12.4 KB. */
    private static String trim(double v) {
        String s = String.format(Locale.ROOT, "%.1f", v);
        return s.endsWith(".0") ? s.substring(0, s.length() - 2) : s;
    }
}
