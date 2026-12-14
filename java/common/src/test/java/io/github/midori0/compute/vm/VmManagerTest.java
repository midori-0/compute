package io.github.midori0.compute.vm;

import io.github.midori0.compute.bridge.Messages;
import io.github.midori0.compute.bridge.VmTransport;
import org.junit.jupiter.api.BeforeAll;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

import java.nio.file.Files;
import java.nio.file.Path;
import java.util.concurrent.BlockingQueue;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.LinkedBlockingQueue;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicInteger;

import static org.junit.jupiter.api.Assertions.*;
import static org.junit.jupiter.api.Assumptions.assumeTrue;

/** Runs the real {@code compute-vm} binary, passed in as {@code -Dcompute.vm.binary}. */
class VmManagerTest {
    @BeforeAll
    static void findBinary() {
        String path = System.getProperty("compute.vm.binary");
        assumeTrue(path != null && Files.isExecutable(Path.of(path)),
            "compute.vm.binary not set; build the VM with cargo to run these tests");
    }

    private static ProcessHandle vmProcess() {
        return ProcessHandle.current().children()
            .filter(p -> p.info().command().orElse("").contains("compute-vm"))
            .findFirst().orElseThrow();
    }

    @Test
    void restartsADeadVmWaitingLongerWhileItKeepsDying(@TempDir Path gameDir) throws Exception {
        VmManager vm = new VmManager(gameDir);
        BlockingQueue<Long> restarts = new LinkedBlockingQueue<>();
        vm.start(new VmTransport.Listener() {
            @Override
            public void onMessage(int kind, int computer, int call, byte[] payload) {
            }

            @Override
            public void onClosed() {
            }
        }, () -> restarts.add(System.nanoTime()));
        try {
            assertTrue(vm.isRunning());
            long[] waits = new long[2];
            for (int i = 0; i < waits.length; i++) {
                ProcessHandle process = vmProcess();
                long killed = System.nanoTime();
                process.destroyForcibly();
                // Sending while the VM is gone or restarting drops the message; it never throws.
                while (process.isAlive()) vm.send(Messages.RESYNC, 1, 0, new byte[0]);
                vm.send(Messages.RESYNC, 1, 0, new byte[0]);
                Long restarted = restarts.poll(10, TimeUnit.SECONDS);
                assertNotNull(restarted, "the VM was not restarted");
                waits[i] = TimeUnit.NANOSECONDS.toMillis(restarted - killed);
                assertTrue(vm.isRunning());
            }
            // The first restart waits about 1 s. The VM died again within a minute of
            // starting, so the second waits twice as long.
            assertTrue(waits[0] >= 900, "first wait " + waits[0] + " ms");
            assertTrue(waits[1] >= 1900, "second wait " + waits[1] + " ms");
        } finally {
            vm.stop();
        }
        assertFalse(vm.isRunning());
    }

    @Test
    void theRestartedVmAnswersThroughItsNewTransport(@TempDir Path gameDir) throws Exception {
        BlockingQueue<Integer> pongs = new LinkedBlockingQueue<>();
        AtomicInteger closed = new AtomicInteger();
        CountDownLatch restarted = new CountDownLatch(1);
        VmManager vm = new VmManager(gameDir);
        vm.start(new VmTransport.Listener() {
            @Override
            public void onMessage(int kind, int computer, int call, byte[] payload) {
                if (kind == Messages.PONG) pongs.add(call);
            }

            @Override
            public void onClosed() {
                closed.incrementAndGet();
            }
        }, restarted::countDown);
        try {
            assertTrue(vm.send(Messages.PING, 0, 1, new byte[0]));
            assertEquals(1, pongs.poll(10, TimeUnit.SECONDS));
            vmProcess().destroyForcibly();
            assertTrue(restarted.await(20, TimeUnit.SECONDS), "the VM was not restarted");
            assertEquals(1, closed.get());
            assertTrue(vm.send(Messages.PING, 0, 2, new byte[0]));
            assertEquals(2, pongs.poll(10, TimeUnit.SECONDS));
        } finally {
            vm.stop();
        }
    }
}
