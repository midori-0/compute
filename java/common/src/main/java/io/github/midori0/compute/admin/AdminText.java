package io.github.midori0.compute.admin;

import java.util.Locale;

/** How the admin commands write lengths of time and shares of a core. */
final class AdminText {
    private AdminText() {
    }

    /**
     * A length of time as players read it, rounded down to the unit below the largest:
     * 45 s, 3 min, 2 h 14 min, 3 d 4 h.
     */
    static String duration(long nanos) {
        long s = Math.max(0, nanos / 1_000_000_000L);
        if (s < 60) return s + " s";
        long min = s / 60;
        if (min < 60) return min + " min";
        long h = min / 60;
        if (h < 24) return min % 60 == 0 ? h + " h" : h + " h " + min % 60 + " min";
        long d = h / 24;
        return h % 24 == 0 ? d + " d" : d + " d " + h % 24 + " h";
    }

    /** {@code part} as a percentage of {@code whole}, to one decimal dropped when zero: 2.4, 0, 100. */
    static String percent(long part, long whole) {
        if (whole <= 0) return "0";
        String s = String.format(Locale.ROOT, "%.1f", 100.0 * part / whole);
        return s.endsWith(".0") ? s.substring(0, s.length() - 2) : s;
    }
}
