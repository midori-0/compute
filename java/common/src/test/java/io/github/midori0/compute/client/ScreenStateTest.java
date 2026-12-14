package io.github.midori0.compute.client;

import org.junit.jupiter.api.Test;

import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.util.Random;

import static org.junit.jupiter.api.Assertions.*;

class ScreenStateTest {
    private static byte[] update(int w, int h, int... ops) {
        ByteBuffer out = ByteBuffer.allocate(4 + ops.length).order(ByteOrder.LITTLE_ENDIAN)
            .putShort((short) w).putShort((short) h);
        for (int op : ops) out.put((byte) op);
        return out.array();
    }

    @Test
    void ignoresSizesNoScreenHas() {
        ScreenState s = new ScreenState(4, 2);
        // 65535 x 65535 overflowed an int and threw NegativeArraySizeException.
        s.apply(update(0xFFFF, 0xFFFF));
        assertEquals(4, s.width());
        s.apply(update(0, 2));
        assertEquals(4, s.width());

        // A text piece, then a mask of 65535 x 65535 for it.
        s.apply(update(4, 2, 3, 1, 0, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0, 0, 1, 0, 'a'));
        s.apply(update(4, 2, 5, 1, 0, 0, 0, 0xFF, 0xFF, 0xFF, 0xFF));
        assertEquals(0, s.texts().iterator().next().maskWidth);
    }

    @Test
    void runsFillARectangle() {
        ScreenState s = new ScreenState(4, 2);
        // A 3x2 rectangle at (1, 0): one red pixel, then five blue, the count 5 as LEB128.
        s.apply(update(4, 2, 7, 1, 0, 0, 0, 3, 0, 2, 0, 8, 0, 0, 0,
            1, 0xFF, 0, 0, 5, 0, 0, 0xFF));
        assertEquals(0, s.pixel(0, 0));
        assertEquals(0xFF0000, s.pixel(1, 0));
        assertEquals(0x0000FF, s.pixel(3, 0));
        assertEquals(0x0000FF, s.pixel(3, 1));
        assertEquals(0, s.pixel(0, 1));

        // A count of 200 takes two bytes; more than the rectangle holds is refused.
        s.apply(update(4, 2, 7, 0, 0, 0, 0, 4, 0, 2, 0, 5, 0, 0, 0,
            200 | 0x80, 1, 0x11, 0x22, 0x33));
        assertEquals(0xFF0000, s.pixel(1, 0));
    }

    @Test
    void clearingBlanksPixelsAndText() {
        ScreenState s = new ScreenState(4, 2);
        s.apply(update(4, 2, 7, 1, 0, 0, 0, 3, 0, 2, 0, 8, 0, 0, 0,
            1, 0xFF, 0, 0, 5, 0, 0, 0xFF));
        s.apply(update(4, 2, 3, 1, 0, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0, 0, 1, 0, 'a'));
        assertTrue(s.texts().iterator().hasNext());
        s.clear();
        assertEquals(4, s.width());
        assertEquals(0, s.pixel(1, 0));
        assertEquals(0, s.pixel(3, 1));
        assertFalse(s.texts().iterator().hasNext());
    }

    @Test
    void capsTextCountAndClampsLineHeight() {
        ScreenState s = new ScreenState(16, 16);
        // Line height 65535 is clamped to MAX_LINE_HEIGHT.
        s.apply(update(16, 16, 3, 1, 0, 0, 0, 0, 0, 0, 0, 0xFF, 0xFF, 0, 0, 0, 1, 0, 'a'));
        assertEquals(ScreenState.MAX_LINE_HEIGHT, s.texts().iterator().next().lineHeight);

        // Text entries beyond MAX_TEXTS are ignored.
        ByteBuffer buf = ByteBuffer.allocate(4 + (ScreenState.MAX_TEXTS + 10) * 17).order(ByteOrder.LITTLE_ENDIAN);
        buf.putShort((short) 16).putShort((short) 16);
        for (int i = 0; i < ScreenState.MAX_TEXTS + 10; i++) {
            buf.put((byte) 3).putInt(i).putShort((short) 0).putShort((short) 0).putShort((short) 9)
                .put((byte) 0).put((byte) 0).put((byte) 0).putShort((short) 1).put((byte) 'x');
        }
        s.apply(buf.array());
        int count = 0;
        for (ScreenState.Text ignored : s.texts()) count++;
        assertEquals(ScreenState.MAX_TEXTS, count);
    }

    @Test
    void randomUpdatesNeverThrow() {
        Random random = new Random(7);
        ScreenState s = new ScreenState(16, 8);
        for (int i = 0; i < 20_000; i++) {
            // Mostly operation codes, so that many get past the first byte.
            int[] ops = random.ints(random.nextInt(64), 0, 256).toArray();
            for (int j = 0; j < ops.length; j += 8) ops[j] = random.nextInt(8);
            s.apply(update(1 + random.nextInt(32), 1 + random.nextInt(32), ops));
        }
    }
}
