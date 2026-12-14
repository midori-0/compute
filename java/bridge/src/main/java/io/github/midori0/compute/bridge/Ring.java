package io.github.midori0.compute.bridge;

import java.lang.invoke.MethodHandles;
import java.lang.invoke.VarHandle;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;

import static io.github.midori0.compute.bridge.BridgeLayout.*;

/**
 * One single-producer/single-consumer message ring in the bridge file.
 *
 * <p>Mirrors {@code rust/compute-protocol/src/ring.rs}, which documents the layout and the
 * sleep/wake protocol. One instance is used either as a ring's producer or as its consumer.
 * It doesn't enforce the single-producer, single-consumer rule: callers use the producer
 * methods from one thread at a time, and the consumer methods from one thread at a time.
 */
final class Ring {
    private static final VarHandle LONG =
        MethodHandles.byteBufferViewVarHandle(long[].class, ByteOrder.LITTLE_ENDIAN);

    /** Why a record couldn't be written. */
    enum PushResult {
        /** Written; the consumer is awake, or its doorbell was already rung. */
        OK,
        /** Written; the consumer is asleep and its doorbell must be rung. */
        OK_WAKE,
        /** Not enough free space right now. */
        FULL,
        /** Larger than {@link #maxPayload()}; it can never fit. */
        TOO_LARGE,
    }

    /** Receives the records {@link #pop} takes. */
    @FunctionalInterface
    interface Sink {
        void accept(int kind, int computer, int call, byte[] payload);
    }

    private final ByteBuffer control;
    private final ByteBuffer data;
    private final int capacity;
    /** Producer: the last sleep of the consumer's that it rang the doorbell for. */
    private long rung;
    /** Consumer: the number of its last sleep. */
    private long sleeps;

    /**
     * @param region the ring's control block followed by its data area, little-endian
     * @param capacity the data area's size, a power of two of at least
     *                 {@link BridgeLayout#MIN_RING_CAPACITY}
     */
    Ring(ByteBuffer region, int capacity) {
        if (Integer.bitCount(capacity) != 1 || capacity < MIN_RING_CAPACITY) {
            throw new IllegalArgumentException("ring capacity " + capacity + " must be a power of two >= " + MIN_RING_CAPACITY);
        }
        if (region.capacity() < RING_CONTROL_SIZE + capacity) {
            throw new IllegalArgumentException("ring region is too small");
        }
        this.control = region.slice(0, RING_CONTROL_SIZE).order(ByteOrder.LITTLE_ENDIAN);
        this.data = region.slice(RING_CONTROL_SIZE, capacity).order(ByteOrder.LITTLE_ENDIAN);
        this.capacity = capacity;
    }

    /** Bytes a record with a {@code len}-byte payload occupies. */
    static int recordSize(int len) {
        return RECORD_HEADER + ((len + 7) & ~7);
    }

    /** The size of a bridge file whose rings each have {@code capacity} bytes of data. */
    static long fileSize(int capacity) {
        return HEADER_SIZE + 2L * (RING_CONTROL_SIZE + capacity);
    }

    /** Where ring {@code index} ({@code RING_TO_VM} or {@code RING_TO_JVM}) starts in the bridge file. */
    static long offset(int index, int capacity) {
        return HEADER_SIZE + (long) index * (RING_CONTROL_SIZE + capacity);
    }

    int maxPayload() {
        return capacity / 2 - RECORD_HEADER;
    }

    private void writeHeader(int at, int len, int kind, int computer, int call) {
        data.putInt(at, len);
        data.putShort(at + 4, (short) kind);
        data.putShort(at + 6, (short) 0);
        data.putInt(at + 8, computer);
        data.putInt(at + 12, call);
    }

    /** Producer: appends a record. */
    PushResult tryPush(int kind, int computer, int call, byte[] payload) {
        if (payload.length > maxPayload()) return PushResult.TOO_LARGE;
        int total = recordSize(payload.length);
        long head = (long) LONG.get(control, RING_OFFSET_HEAD);
        long tail = (long) LONG.getAcquire(control, RING_OFFSET_TAIL);
        long used = head - tail;
        // The other process writes `tail`: if it is ahead of `head` or behind by more than the
        // ring, it is corrupt, and no space can be trusted to be free.
        if (used < 0 || used > capacity) return PushResult.FULL;
        int at = (int) (head & (capacity - 1));
        int toEnd = capacity - at;
        int pad = toEnd < total ? toEnd : 0;
        if (used + pad + total > capacity) return PushResult.FULL;
        long pos = head;
        if (pad > 0) {
            if (pad >= RECORD_HEADER) writeHeader(at, pad - RECORD_HEADER, KIND_PAD, 0, 0);
            pos += pad;
        }
        at = (int) (pos & (capacity - 1));
        writeHeader(at, payload.length, kind, computer, call);
        data.put(at + RECORD_HEADER, payload);
        LONG.setRelease(control, RING_OFFSET_HEAD, pos + total);
        return wakeDue() ? PushResult.OK_WAKE : PushResult.OK;
    }

    /**
     * Producer: whether the consumer is asleep, or about to be, and its doorbell hasn't been
     * rung for this sleep yet. True once per sleep: the caller must then ring it.
     */
    boolean wakeDue() {
        VarHandle.fullFence();
        long sleep = (long) LONG.get(control, RING_OFFSET_WAITING);
        if (sleep == 0 || sleep == rung) return false;
        rung = sleep;
        return true;
    }

    /** Consumer: hands the next record to {@code sink}; returns false if there is none. */
    boolean pop(Sink sink) {
        long start = (long) LONG.get(control, RING_OFFSET_TAIL);
        long head = (long) LONG.getAcquire(control, RING_OFFSET_HEAD);
        // The other process writes `head`: one behind `tail`, or ahead by more than the ring,
        // is corrupt, and everything published is dropped. Within the ring, each step below
        // moves `tail` forward, so reading ends.
        long ahead = head - start;
        long tail = ahead < 0 || ahead > capacity ? head : start;
        long remaining = head - tail;
        int kind = KIND_PAD, computer = 0, call = 0;
        byte[] payload = null;
        while (remaining > 0) {
            int at = (int) (tail & (capacity - 1));
            int toEnd = capacity - at;
            if (toEnd < RECORD_HEADER) {
                if (remaining < toEnd) {
                    tail = head;
                    break;
                }
                tail += toEnd;
                remaining -= toEnd;
                continue;
            }
            int len = data.getInt(at);
            if (len < 0 || len > toEnd - RECORD_HEADER) {
                // A corrupt record: drop everything published so far rather than read out of
                // bounds or overflow 32-bit recordSize arithmetic.
                tail = head;
                break;
            }
            long size = RECORD_HEADER + (((long) len + 7L) & ~7L);
            if (size > toEnd || remaining < size) {
                tail = head;
                break;
            }
            tail += size;
            remaining -= size;
            kind = Short.toUnsignedInt(data.getShort(at + 4));
            if (kind == KIND_PAD) continue;
            computer = data.getInt(at + 8);
            call = data.getInt(at + 12);
            payload = new byte[len];
            data.get(at + RECORD_HEADER, payload);
            break;
        }
        if (tail != start) LONG.setRelease(control, RING_OFFSET_TAIL, tail);
        // The record's space is released before it is handled, so the producer can reuse it
        // while the sink works.
        if (payload == null) return false;
        sink.accept(kind, computer, call, payload);
        return true;
    }

    /** Consumer: whether there is nothing to read. */
    boolean isEmpty() {
        return (long) LONG.get(control, RING_OFFSET_TAIL) == (long) LONG.getAcquire(control, RING_OFFSET_HEAD);
    }

    /**
     * Consumer: announces that it is about to sleep on its doorbell. Check {@link #isEmpty()}
     * once more afterwards and sleep only if it still is; either way, call {@link #awake()}
     * once running again.
     */
    void willSleep() {
        LONG.set(control, RING_OFFSET_WAITING, ++sleeps);
        VarHandle.fullFence();
    }

    /** Consumer: announces that it is running, so producers needn't ring. */
    void awake() {
        LONG.set(control, RING_OFFSET_WAITING, 0L);
    }
}
