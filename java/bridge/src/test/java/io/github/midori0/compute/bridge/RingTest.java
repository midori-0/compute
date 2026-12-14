package io.github.midori0.compute.bridge;

import org.junit.jupiter.api.Test;

import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.concurrent.Semaphore;

import static io.github.midori0.compute.bridge.BridgeLayout.*;
import static org.junit.jupiter.api.Assertions.*;

class RingTest {
    private record Record(int kind, int computer, int call, byte[] payload) {
    }

    private static Ring ring(int capacity) {
        return new Ring(ByteBuffer.allocateDirect(RING_CONTROL_SIZE + capacity), capacity);
    }

    /** The next record, or null. */
    private static Record pop(Ring r) {
        List<Record> out = new ArrayList<>(1);
        r.pop((kind, computer, call, payload) -> out.add(new Record(kind, computer, call, payload)));
        return out.isEmpty() ? null : out.getFirst();
    }

    @Test
    void roundTripAndWrap() {
        Ring r = ring(MIN_RING_CAPACITY);
        assertNull(pop(r));
        // Odd sizes walk the head around the area many times, exercising both kinds of
        // padding.
        for (int i = 0; i < 5000; i++) {
            byte[] payload = new byte[(i * 7) % 300];
            Arrays.fill(payload, (byte) i);
            assertEquals(Ring.PushResult.OK, r.tryPush(1 + i % 5, i, i * 2, payload));
            Record m = pop(r);
            assertEquals(1 + i % 5, m.kind());
            assertEquals(i, m.computer());
            assertEquals(i * 2, m.call());
            assertArrayEquals(payload, m.payload());
        }
        assertTrue(r.isEmpty());
    }

    @Test
    void fullAndTooLarge() {
        Ring r = ring(MIN_RING_CAPACITY);
        assertEquals(Ring.PushResult.TOO_LARGE, r.tryPush(1, 0, 0, new byte[r.maxPayload() + 1]));
        int n = 0;
        while (r.tryPush(1, n, 0, new byte[100]) != Ring.PushResult.FULL) n++;
        assertEquals(MIN_RING_CAPACITY / Ring.recordSize(100), n);
        assertNotNull(pop(r));
        assertEquals(Ring.PushResult.OK, r.tryPush(1, n, 0, new byte[100]));
    }

    @Test
    void ringsOncePerSleep() {
        Ring r = ring(MIN_RING_CAPACITY);
        assertEquals(Ring.PushResult.OK, r.tryPush(1, 0, 0, new byte[1]));
        r.willSleep();
        // However many records arrive before the consumer runs, one ring wakes it.
        assertEquals(Ring.PushResult.OK_WAKE, r.tryPush(1, 0, 0, new byte[1]));
        assertEquals(Ring.PushResult.OK, r.tryPush(1, 0, 0, new byte[1]));
        assertFalse(r.wakeDue());
        r.awake();
        assertEquals(Ring.PushResult.OK, r.tryPush(1, 0, 0, new byte[1]));
        // A new sleep needs a new ring.
        r.willSleep();
        assertTrue(r.wakeDue());
        assertFalse(r.wakeDue());
    }

    @Test
    void twoThreads() throws Exception {
        Ring r = ring(1 << 14);
        int count = 200_000;
        Thread producer = new Thread(() -> {
            for (int i = 0; i < count; i++) {
                byte[] payload = new byte[i % 13];
                Arrays.fill(payload, (byte) i);
                while (r.tryPush(1, i, 0, payload) == Ring.PushResult.FULL) Thread.onSpinWait();
            }
        });
        producer.start();
        int next = 0;
        while (next < count) {
            Record m = pop(r);
            if (m == null) continue;
            assertEquals(next, m.computer());
            assertEquals(next % 13, m.payload().length);
            next++;
        }
        producer.join();
    }

    @Test
    void twoThreadsSleepingAndWaking() throws Exception {
        // A consumer that sleeps whenever the ring is empty, with a semaphore for a doorbell:
        // every record must arrive, so no wake-up is ever lost.
        // Each end has its own view, as each process does.
        ByteBuffer region = ByteBuffer.allocateDirect(RING_CONTROL_SIZE + (1 << 12));
        Ring producerEnd = new Ring(region, 1 << 12);
        Ring consumerEnd = new Ring(region, 1 << 12);
        int count = 100_000;
        Semaphore bell = new Semaphore(0);
        Thread producer = new Thread(() -> {
            for (int i = 0; i < count; i++) {
                Ring.PushResult result;
                while ((result = producerEnd.tryPush(1, i, 0, new byte[24])) == Ring.PushResult.FULL) Thread.yield();
                if (result == Ring.PushResult.OK_WAKE) bell.release();
            }
        });
        producer.start();
        int[] next = {0};
        while (next[0] < count) {
            while (consumerEnd.pop((kind, computer, call, payload) -> {
                assertEquals(next[0], computer);
                next[0]++;
            })) {
                // Drain.
            }
            consumerEnd.willSleep();
            if (consumerEnd.isEmpty() && next[0] < count) bell.acquire();
            consumerEnd.awake();
        }
        producer.join();
    }

    @Test
    void survivesWhateverTheOtherProcessWrites() {
        // The other process owns `head` (for a consumer) or `tail` (for a producer) and the
        // records. Whatever it writes, every call must return without throwing.
        int cap = MIN_RING_CAPACITY;
        java.util.Random random = new java.util.Random(42);
        for (int i = 0; i < 2000; i++) {
            ByteBuffer region = ByteBuffer.allocateDirect(RING_CONTROL_SIZE + cap).order(ByteOrder.LITTLE_ENDIAN);
            for (int at = RING_CONTROL_SIZE; at < RING_CONTROL_SIZE + cap; at += 8) {
                // Mostly zeros, which read as empty padding records, or noise.
                region.putLong(at, random.nextInt(4) == 0 ? random.nextLong() : 0);
            }
            long tail = random.nextLong(1L << 40);
            long head = random.nextBoolean() ? tail + random.nextLong(2L * cap) : random.nextLong();
            region.putLong(RING_OFFSET_HEAD, head);
            region.putLong(RING_OFFSET_TAIL, tail);
            region.putLong(RING_OFFSET_WAITING, random.nextLong());
            Ring r = new Ring(region, cap);
            for (int j = 0; j < 4; j++) {
                Record m = pop(r);
                assertTrue(m == null || m.payload().length <= cap);
                r.tryPush(1, 0, 0, new byte[100]);
            }
        }
    }

    @Test
    void aTailAheadOfHeadMeansNoSpace() {
        // Write the control block as the other process would.
        ByteBuffer region = ByteBuffer.allocateDirect(RING_CONTROL_SIZE + MIN_RING_CAPACITY).order(ByteOrder.LITTLE_ENDIAN);
        region.putLong(RING_OFFSET_HEAD, 100);
        region.putLong(RING_OFFSET_TAIL, 200);
        Ring r = new Ring(region, MIN_RING_CAPACITY);
        assertEquals(Ring.PushResult.FULL, r.tryPush(1, 0, 0, new byte[1]));
        // The consumer drops the corrupt state and starts again from `head`.
        assertNull(pop(r));
        assertEquals(Ring.PushResult.OK, r.tryPush(1, 0, 0, new byte[1]));
        assertNotNull(pop(r));
    }

    @Test
    void corruptLengthNearIntMaxDoesNotOverflowOrLoop() {
        for (int badLen : new int[]{Integer.MAX_VALUE, Integer.MAX_VALUE - 7, Integer.MAX_VALUE - 22}) {
            for (int kind : new int[]{KIND_PAD, 1}) {
                ByteBuffer region = ByteBuffer.allocateDirect(RING_CONTROL_SIZE + MIN_RING_CAPACITY)
                    .order(ByteOrder.LITTLE_ENDIAN);
                region.putLong(RING_OFFSET_HEAD, 64);
                region.putLong(RING_OFFSET_TAIL, 0);
                region.putInt(RING_CONTROL_SIZE, badLen);
                region.putShort(RING_CONTROL_SIZE + 4, (short) kind);
                Ring r = new Ring(region, MIN_RING_CAPACITY);
                assertNull(pop(r));
                assertTrue(r.isEmpty());
            }
        }
    }
}
