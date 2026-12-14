package io.github.midori0.compute.bridge;

import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.Test;

import java.io.IOException;
import java.io.OutputStream;
import java.io.PipedInputStream;
import java.io.PipedOutputStream;
import java.nio.ByteBuffer;
import java.time.Duration;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicInteger;

import static io.github.midori0.compute.bridge.BridgeLayout.*;
import static org.junit.jupiter.api.Assertions.*;

/** The transport against a stand-in VM that works the other ends of the rings. */
class SharedMemoryTransportTest {
    private static final int CAPACITY = MIN_RING_CAPACITY;

    private final ByteBuffer file = ByteBuffer.allocateDirect((int) Ring.fileSize(CAPACITY));
    /** The VM's ends: it reads messages to it, and writes messages to the JVM. */
    private final Ring vmIn = new Ring(file.slice((int) Ring.offset(RING_TO_VM, CAPACITY), RING_CONTROL_SIZE + CAPACITY), CAPACITY);
    private final Ring vmOut = new Ring(file.slice((int) Ring.offset(RING_TO_JVM, CAPACITY), RING_CONTROL_SIZE + CAPACITY), CAPACITY);
    /** The VM's stdout: the JVM's doorbell, and closing it is the VM exiting. */
    private final PipedOutputStream vmStdout = new PipedOutputStream();
    private final AtomicInteger stops = new AtomicInteger();
    private final AtomicBoolean vmRunning = new AtomicBoolean(true);
    private final List<Integer> received = Collections.synchronizedList(new ArrayList<>());

    private SharedMemoryTransport start(SharedMemoryTransport.Timeouts timeouts) throws IOException {
        SharedMemoryTransport transport = new SharedMemoryTransport(file, CAPACITY, OutputStream.nullOutputStream(),
            new PipedInputStream(vmStdout), stops::incrementAndGet, timeouts);
        transport.setListener(new VmTransport.Listener() {
            @Override
            public void onMessage(int kind, int computer, int call, byte[] payload) {
                received.add(call);
            }

            @Override
            public void onClosed() {
            }
        });
        transport.start();
        return transport;
    }

    /** Runs the stand-in VM: it takes every message, in order, and answers pings if asked. */
    private Thread vm(List<Integer> calls, boolean answerPings) {
        Thread vm = new Thread(() -> {
            while (vmRunning.get()) {
                boolean got = vmIn.pop((kind, computer, call, payload) -> {
                    if (kind == Messages.PING) {
                        if (answerPings) {
                            while (vmOut.tryPush(Messages.PONG, computer, call, payload) == Ring.PushResult.FULL) {
                                Thread.onSpinWait();
                            }
                            ring();
                        }
                    } else {
                        calls.add(call);
                    }
                });
                if (!got) Thread.onSpinWait();
            }
        });
        vm.setDaemon(true);
        vm.start();
        return vm;
    }

    private void ring() {
        try {
            vmStdout.write(1);
            vmStdout.flush();
        } catch (IOException e) {
            throw new RuntimeException(e);
        }
    }

    @AfterEach
    void stopVm() throws IOException {
        vmRunning.set(false);
        vmStdout.close();
    }

    @Test
    void sendsNeverWaitAndAVmThatStopsReadingIsStoppedOnce() throws Exception {
        SharedMemoryTransport transport = start(new SharedMemoryTransport.Timeouts(
            Duration.ofMillis(300), Duration.ofSeconds(60), Duration.ofSeconds(60)));
        // Nothing reads the ring, which fills; later messages wait in the backlog instead of
        // making their senders wait.
        long start = System.nanoTime();
        for (int i = 0; i < 1000; i++) assertTrue(transport.send(1, 0, i, new byte[100]));
        assertTrue(System.nanoTime() - start < 200_000_000L, "sends must not wait");

        long deadline = System.nanoTime() + 5_000_000_000L;
        while (stops.get() == 0 && System.nanoTime() < deadline) Thread.sleep(10);
        assertEquals(1, stops.get(), "a VM that stops reading is stopped");
        assertFalse(transport.send(1, 0, 0, new byte[100]), "later sends fail at once");
        Thread.sleep(400);
        assertEquals(1, stops.get(), "and it is stopped only once");
    }

    @Test
    void theBacklogKeepsTheOrder() throws Exception {
        SharedMemoryTransport transport = start(SharedMemoryTransport.Timeouts.DEFAULT);
        // Far more than the ring holds, sent before the VM reads anything.
        int count = 2000;
        for (int i = 0; i < count; i++) assertTrue(transport.send(1, 0, i, new byte[100]));
        List<Integer> calls = Collections.synchronizedList(new ArrayList<>());
        vm(calls, true);
        long deadline = System.nanoTime() + 10_000_000_000L;
        while (calls.size() < count && System.nanoTime() < deadline) Thread.sleep(5);
        List<Integer> expected = new ArrayList<>();
        for (int i = 0; i < count; i++) expected.add(i);
        assertEquals(expected, calls);
        assertEquals(0, stops.get());
    }

    @Test
    void aVmThatDoesNotAnswerPingsIsStopped() throws Exception {
        start(new SharedMemoryTransport.Timeouts(Duration.ofSeconds(60), Duration.ofMillis(20), Duration.ofMillis(200)));
        // It reads every message, so the ring never fills, but answers nothing.
        vm(Collections.synchronizedList(new ArrayList<>()), false);
        long deadline = System.nanoTime() + 5_000_000_000L;
        while (stops.get() == 0 && System.nanoTime() < deadline) Thread.sleep(10);
        assertEquals(1, stops.get());
    }

    @Test
    void aVmThatAnswersKeepsRunningAndOnlyOtherPongsArePassedOn() throws Exception {
        SharedMemoryTransport transport = start(new SharedMemoryTransport.Timeouts(
            Duration.ofSeconds(60), Duration.ofMillis(20), Duration.ofMillis(200)));
        vm(Collections.synchronizedList(new ArrayList<>()), true);
        assertTrue(transport.send(Messages.PING, 0, 7, new byte[0]));
        Thread.sleep(600);
        assertEquals(0, stops.get());
        // The heartbeat's own answers stay inside the transport.
        assertEquals(List.of(7), received);
    }
}
