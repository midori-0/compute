package io.github.midori0.compute.bridge;

import org.junit.jupiter.api.BeforeAll;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.attribute.PosixFilePermissions;
import java.time.Duration;
import java.util.Arrays;
import java.util.List;
import java.util.concurrent.BlockingQueue;
import java.util.concurrent.LinkedBlockingQueue;
import java.util.concurrent.TimeUnit;

import static org.junit.jupiter.api.Assertions.*;
import static org.junit.jupiter.api.Assumptions.assumeTrue;

/** Launches the real {@code compute-vm} binary, passed in as {@code -Dcompute.vm.binary}. */
class LocalVmHostTest {
    private static Path binary;

    @BeforeAll
    static void findBinary() {
        String path = System.getProperty("compute.vm.binary");
        assumeTrue(path != null && Files.isExecutable(Path.of(path)),
            "compute.vm.binary not set; build the VM with cargo to run these tests");
        binary = Path.of(path);
    }

    @Test
    void handshakeSucceedsAndCloseStopsVm(@TempDir Path runDir) throws Exception {
        LocalVmHost host = new LocalVmHost(binary, runDir, Duration.ofSeconds(10));
        VmInfo info = host.start();

        assertTrue(host.isRunning());
        assertTrue(info.pid() > 0);
        assertFalse(info.version().isEmpty());
        assertEquals(BridgeLayout.PROTOCOL_VERSION, info.protocolVersion());

        try (var files = Files.list(runDir)) {
            Path shm = files.findFirst().orElseThrow();
            if (shm.getFileSystem().supportedFileAttributeViews().contains("posix")) {
                assertEquals(PosixFilePermissions.fromString("rw-------"), Files.getPosixFilePermissions(shm));
            }
        }

        ProcessHandle vm = ProcessHandle.of(info.pid()).orElseThrow();
        host.close();
        assertFalse(host.isRunning());
        assertFalse(vm.isAlive());
        try (var files = Files.list(runDir)) {
            assertEquals(0, files.count(), "shared-memory file should be removed");
        }
    }

    private record Received(int kind, int computer, Object value) {
    }

    @Test
    void startsAComputerAndReceivesItsScreenAndState(@TempDir Path runDir) throws Exception {
        try (LocalVmHost host = new LocalVmHost(binary, runDir, Duration.ofSeconds(10))) {
            host.start();
            BlockingQueue<Received> received = new LinkedBlockingQueue<>();
            host.transport().setListener(new VmTransport.Listener() {
                @Override
                public void onMessage(int kind, int computer, int call, byte[] payload) {
                    Object value = null;
                    if (kind == Messages.STATE) {
                        try {
                            value = Values.decode(payload);
                        } catch (Values.DecodeException e) {
                            value = e;
                        }
                    }
                    received.add(new Received(kind, computer, value));
                }

                @Override
                public void onClosed() {
                }
            });
            host.startTransport();

            // Without a /startup.py the computer would run the terminal and wait for input.
            Path root = Files.createDirectories(runDir.resolve("computer-7"));
            Files.writeString(root.resolve("startup.py"), "print('hello')\n");
            List<Object> start = Arrays.asList(root.toString(), 128L, 72L, 6L, 1L << 22, 1L << 20, null);
            assertTrue(host.transport().send(Messages.START, 7, 0, Values.encode(start)));

            // The program runs and ends; the computer reports running, sends its screen, and
            // reports off.
            boolean running = false, screen = false, off = false;
            while (!off) {
                Received r = received.poll(10, TimeUnit.SECONDS);
                assertNotNull(r, "timed out waiting for the VM");
                assertEquals(7, r.computer());
                if (r.kind() == Messages.SCREEN) screen = true;
                if (r.kind() == Messages.STATE) {
                    long state = (Long) ((List<?>) r.value()).get(0);
                    if (state == Messages.STATE_RUNNING) running = true;
                    if (state == Messages.STATE_OFF) off = true;
                }
            }
            assertTrue(running && screen);
        }
    }

    @Test
    void pingsAreAnsweredWithTheirCallAndPayload(@TempDir Path runDir) throws Exception {
        try (LocalVmHost host = new LocalVmHost(binary, runDir, Duration.ofSeconds(10))) {
            host.start();
            BlockingQueue<byte[]> pongs = new LinkedBlockingQueue<>();
            host.transport().setListener(new VmTransport.Listener() {
                @Override
                public void onMessage(int kind, int computer, int call, byte[] payload) {
                    if (kind == Messages.PONG && computer == 3 && call == 41) pongs.add(payload);
                }

                @Override
                public void onClosed() {
                }
            });
            host.startTransport();
            assertTrue(host.transport().send(Messages.PING, 3, 41, new byte[] {1, 2, 3}));
            assertArrayEquals(new byte[] {1, 2, 3}, pongs.poll(10, TimeUnit.SECONDS));
        }
    }

    @Test
    void missingBinaryFailsToStart(@TempDir Path runDir) {
        LocalVmHost host = new LocalVmHost(runDir.resolve("no-such-vm"), runDir, Duration.ofSeconds(1));
        assertThrows(VmStartException.class, host::start);
        assertFalse(host.isRunning());
    }

    @Test
    void staleFilesFromDeadJvmsAreRemoved(@TempDir Path runDir) throws Exception {
        Path stale = Files.createFile(runDir.resolve("bridge-2147483646-1.shm"));
        Path live = Files.createFile(runDir.resolve("bridge-" + ProcessHandle.current().pid() + "-1.shm"));

        try (LocalVmHost host = new LocalVmHost(binary, runDir, Duration.ofSeconds(10))) {
            host.start();
        }
        assertFalse(Files.exists(stale));
        assertTrue(Files.exists(live));
    }
}
