package io.github.midori0.compute.admin;

import org.junit.jupiter.api.Test;

import static org.junit.jupiter.api.Assertions.assertEquals;

class AdminTextTest {
    private static final long S = 1_000_000_000L;

    @Test
    void durationsKeepTwoUnitsAtMost() {
        assertEquals("0 s", AdminText.duration(0));
        assertEquals("45 s", AdminText.duration(45 * S + 999_999_999L));
        assertEquals("3 min", AdminText.duration(3 * 60 * S + 59 * S));
        assertEquals("2 h 14 min", AdminText.duration((2 * 3600 + 14 * 60) * S));
        assertEquals("2 h", AdminText.duration(2 * 3600 * S));
        assertEquals("3 d 4 h", AdminText.duration((3 * 86400 + 4 * 3600 + 59) * S));
        assertEquals("1 d", AdminText.duration(86400 * S));
    }

    @Test
    void percentagesHaveOneDecimalAtMost() {
        assertEquals("2.4", AdminText.percent(24, 1000));
        assertEquals("0", AdminText.percent(0, 1000));
        assertEquals("100", AdminText.percent(5, 5));
        assertEquals("0", AdminText.percent(5, 0));
    }
}
