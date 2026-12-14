package io.github.midori0.compute.bridge;

import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.ByteBuffer;
import java.time.Duration;
import java.util.ArrayDeque;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.locks.LockSupport;

import static io.github.midori0.compute.bridge.BridgeLayout.*;

/**
 * The shared-memory transport: two {@link Ring}s in the bridge file, with the VM's standard
 * streams as doorbells. The JVM writes a byte to the VM's stdin when it puts a message in a
 * ring the VM sleeps on, and the VM writes a byte to its stdout for the other ring.
 *
 * <p><b>Sending never waits</b>, so any thread may send, the server thread included. A
 * message goes straight into the ring when it has room. When it hasn't, the message waits
 * in a backlog, and later ones queue behind it to keep their order, until this transport's
 * sending thread moves them in as the VM reads. A VM that reads nothing for the stall
 * timeout, or lets the backlog grow past {@link #MAX_BACKLOG_BYTES}, is taken as hung and
 * stopped.
 *
 * <p><b>Receiving</b> runs on a thread of its own, which hands each message to the
 * {@link Listener}. With nothing to read, it spins for a moment, since more usually follows
 * soon, and then sleeps on the VM's stdout until the VM rings.
 *
 * <p><b>Heartbeat:</b> the sending thread pings the VM every second. The thread that reads
 * the VM's ring answers each ping at once, so a VM that hasn't answered for the heartbeat
 * timeout has a stuck bridge, and is stopped too. A stopped VM's stdout closes, which closes
 * this transport, and its supervisor starts another.
 */
final class SharedMemoryTransport implements VmTransport {
    private static final Logger LOGGER = LoggerFactory.getLogger("compute-vm");
    /** The most bytes the backlog may hold; more means the VM has stopped reading. */
    static final long MAX_BACKLOG_BYTES = 64L << 20;
    /** The call ID of this transport's own pings, whose answers aren't passed on. */
    private static final int HEARTBEAT_CALL = -1;
    private static final byte[] EMPTY = new byte[0];
    /**
     * How long the receiving thread spins on an empty ring before it sleeps. Messages tend
     * to come in bursts, and waking a sleeping thread takes far longer than a short spin.
     * With one core, spinning only delays the VM that would fill the ring.
     */
    private static final long SPIN_NANOS = Runtime.getRuntime().availableProcessors() > 1 ? 50_000 : 0;
    /** How long the sending thread first waits for ring space, doubling up to the max. */
    private static final long MIN_PAUSE_NANOS = 20_000, MAX_PAUSE_NANOS = 1_000_000;

    /** How long a VM may go without reading, and how often and how long the heartbeat runs. */
    record Timeouts(Duration stall, Duration heartbeatInterval, Duration heartbeat) {
        static final Timeouts DEFAULT = new Timeouts(Duration.ofSeconds(5), Duration.ofSeconds(1), Duration.ofSeconds(10));
    }

    private record Pending(int kind, int computer, int call, byte[] payload) {
    }

    private final Ring toVm;
    private final Ring toJvm;
    private final OutputStream vmStdin;
    private final InputStream vmStdout;
    private final Runnable hung;
    private final Timeouts timeouts;
    /** Guards {@link #toVm}'s producer end, the backlog and {@link #closed}'s setting. */
    private final Object sendLock = new Object();
    private final ArrayDeque<Pending> backlog = new ArrayDeque<>();
    private long backlogBytes;
    private volatile Listener listener;
    private volatile boolean closed;
    /** How many pings the VM has answered. Only the receiving thread writes it. */
    private volatile long pongs;

    /**
     * @param file     the mapped bridge file
     * @param capacity each ring's data-area size
     * @param vmStdin  the VM's standard input, its doorbell
     * @param vmStdout the VM's standard output, this side's doorbell
     * @param hung     stops a VM that has stopped reading or answering, so that its stdout
     *                 closes and the transport closes with it
     */
    SharedMemoryTransport(ByteBuffer file, int capacity, OutputStream vmStdin, InputStream vmStdout, Runnable hung) {
        this(file, capacity, vmStdin, vmStdout, hung, Timeouts.DEFAULT);
    }

    SharedMemoryTransport(ByteBuffer file, int capacity, OutputStream vmStdin, InputStream vmStdout, Runnable hung,
                          Timeouts timeouts) {
        this.toVm = new Ring(file.slice((int) Ring.offset(RING_TO_VM, capacity), RING_CONTROL_SIZE + capacity), capacity);
        this.toJvm = new Ring(file.slice((int) Ring.offset(RING_TO_JVM, capacity), RING_CONTROL_SIZE + capacity), capacity);
        this.vmStdin = vmStdin;
        this.vmStdout = vmStdout;
        this.hung = hung;
        this.timeouts = timeouts;
    }

    @Override
    public void setListener(Listener listener) {
        this.listener = listener;
    }

    /** Starts the threads that receive messages, move the backlog and run the heartbeat. */
    void start() {
        startDaemon(this::receiveLoop, "compute-vm-receive");
        startDaemon(this::sendLoop, "compute-vm-send");
    }

    private static void startDaemon(Runnable task, String name) {
        Thread thread = new Thread(task, name);
        thread.setDaemon(true);
        thread.start();
    }

    private static long queuedBytes(byte[] payload) {
        return Ring.recordSize(payload.length);
    }

    @Override
    public boolean send(int kind, int computer, int call, byte[] payload) {
        if (payload.length > toVm.maxPayload()) {
            throw new IllegalArgumentException("message of " + payload.length
                + " bytes is larger than the bridge allows (" + toVm.maxPayload() + ")");
        }
        boolean wake = false;
        boolean overflow = false;
        synchronized (sendLock) {
            if (closed) return false;
            Ring.PushResult result = backlog.isEmpty()
                ? toVm.tryPush(kind, computer, call, payload)
                : Ring.PushResult.FULL;
            if (result == Ring.PushResult.FULL) {
                long size = queuedBytes(payload);
                if (backlogBytes + size > MAX_BACKLOG_BYTES) {
                    overflow = true;
                } else {
                    if (backlog.isEmpty()) sendLock.notifyAll();
                    backlog.add(new Pending(kind, computer, call, payload));
                    backlogBytes += size;
                    return true;
                }
            } else {
                wake = result == Ring.PushResult.OK_WAKE;
            }
        }
        if (overflow) {
            stopHungVm("let more than " + (MAX_BACKLOG_BYTES >> 20) + " MiB of messages wait");
            return false;
        }
        return !wake || ringDoorbell();
    }

    /** Fails every later send at once, and stops this transport's threads. */
    void close() {
        synchronized (sendLock) {
            closed = true;
            backlog.clear();
            backlogBytes = 0;
            sendLock.notifyAll();
        }
    }

    /** Closes this transport and stops the VM, which no longer works. */
    private void stopHungVm(String what) {
        synchronized (sendLock) {
            if (closed) return;
            close();
        }
        LOGGER.error("The VM {}; stopping it", what);
        hung.run();
    }

    private boolean ringDoorbell() {
        try {
            vmStdin.write(1);
            vmStdin.flush();
            return true;
        } catch (IOException e) {
            close();
            return false;
        }
    }

    /** Moves the backlog into the ring as the VM makes room, and runs the heartbeat. */
    private void sendLoop() {
        long nextPing = System.nanoTime();
        // The oldest ping still unanswered: when it went, and the answers so far then. Only
        // an unanswered ping counts, so a pause of the whole JVM, as in a long garbage
        // collection, can't make a healthy VM look stuck.
        long pingedAt = 0, pongsThen = -1;
        long stuckSince = 0;
        long pause = MIN_PAUSE_NANOS;
        try {
            while (!closed) {
                long now = System.nanoTime();
                if (now - nextPing >= 0) {
                    if (pongsThen >= 0 && pongs != pongsThen) pongsThen = -1;
                    if (pongsThen >= 0 && now - pingedAt > timeouts.heartbeat().toNanos()) {
                        stopHungVm("hasn't answered for " + timeouts.heartbeat().toSeconds() + " s");
                        return;
                    }
                    long answered = pongs;
                    send(Messages.PING, 0, HEARTBEAT_CALL, EMPTY);
                    if (pongsThen < 0) {
                        pingedAt = now;
                        pongsThen = answered;
                    }
                    nextPing = now + timeouts.heartbeatInterval().toNanos();
                }
                boolean moved = false, wake = false, waiting;
                synchronized (sendLock) {
                    Pending p;
                    while ((p = backlog.peek()) != null) {
                        Ring.PushResult result = toVm.tryPush(p.kind(), p.computer(), p.call(), p.payload());
                        if (result == Ring.PushResult.FULL) break;
                        backlog.poll();
                        backlogBytes -= queuedBytes(p.payload());
                        moved = true;
                        wake |= result == Ring.PushResult.OK_WAKE;
                    }
                    waiting = !backlog.isEmpty();
                }
                if (wake) ringDoorbell();
                if (!waiting) {
                    stuckSince = 0;
                    pause = MIN_PAUSE_NANOS;
                    synchronized (sendLock) {
                        long sleep = nextPing - System.nanoTime();
                        if (backlog.isEmpty() && !closed && sleep > 0) TimeUnit.NANOSECONDS.timedWait(sendLock, sleep);
                    }
                    continue;
                }
                // The ring is full: give the VM time to read, longer the longer it takes.
                now = System.nanoTime();
                if (moved || stuckSince == 0) {
                    stuckSince = now;
                    pause = MIN_PAUSE_NANOS;
                } else if (now - stuckSince > timeouts.stall().toNanos()) {
                    stopHungVm("stopped reading messages for " + timeouts.stall().toSeconds() + " s");
                    return;
                }
                LockSupport.parkNanos(pause);
                pause = Math.min(pause * 2, MAX_PAUSE_NANOS);
            }
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
        }
    }

    /** Hands the VM's messages to the listener until the VM goes away. */
    private void receiveLoop() {
        byte[] bell = new byte[256];
        Ring.Sink sink = this::dispatch;
        try {
            while (true) {
                while (toJvm.pop(sink)) {
                    // Everything published so far.
                }
                if (spinUntilMessage()) continue;
                toJvm.willSleep();
                if (!toJvm.isEmpty()) {
                    toJvm.awake();
                    continue;
                }
                int n;
                try {
                    n = vmStdout.read(bell);
                } catch (IOException e) {
                    n = -1;
                }
                toJvm.awake();
                if (n < 0) break;
            }
            // Deliver whatever the VM wrote before it went away.
            while (toJvm.pop(sink)) {
                // Everything left.
            }
        } finally {
            close();
            Listener l = listener;
            if (l != null) l.onClosed();
        }
    }

    /** Spins for up to {@link #SPIN_NANOS} until a message arrives; returns whether one did. */
    private boolean spinUntilMessage() {
        if (SPIN_NANOS == 0) return false;
        long end = System.nanoTime() + SPIN_NANOS;
        do {
            if (!toJvm.isEmpty()) return true;
            Thread.onSpinWait();
        } while (System.nanoTime() - end < 0);
        return false;
    }

    private void dispatch(int kind, int computer, int call, byte[] payload) {
        if (kind == Messages.PONG) {
            pongs++;
            if (call == HEARTBEAT_CALL) return;
        }
        Listener l = listener;
        if (l == null) return;
        try {
            l.onMessage(kind, computer, call, payload);
        } catch (RuntimeException e) {
            LOGGER.error("Error handling a message of kind {} from the VM", kind, e);
        }
    }
}
