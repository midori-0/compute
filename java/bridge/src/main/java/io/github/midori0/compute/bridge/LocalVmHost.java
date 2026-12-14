package io.github.midori0.compute.bridge;

import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.io.BufferedReader;
import java.io.IOException;
import java.io.InputStreamReader;
import java.nio.charset.StandardCharsets;
import java.nio.file.DirectoryStream;
import java.nio.file.Files;
import java.nio.file.Path;
import java.security.SecureRandom;
import java.time.Duration;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.TimeUnit;

/**
 * Launches a {@code compute-vm} process on this machine and connects to it over shared memory.
 *
 * <p>The VM's stdin and stdout carry the bridge's doorbells (see
 * {@link SharedMemoryTransport}); its stderr is copied to the log.
 *
 * <p>The VM exits when its stdin closes. {@link #close()} closes it, and the operating system
 * closes it if this JVM dies, so the VM never outlives Minecraft.
 */
public final class LocalVmHost implements VmHost {
    private static final Logger LOGGER = LoggerFactory.getLogger("compute-vm");
    private static final String SHM_PREFIX = "bridge-";
    private static final String SHM_SUFFIX = ".shm";
    private static final Duration SHUTDOWN_GRACE = Duration.ofSeconds(5);
    /** Size of each ring's data area. A message can be up to half of it. */
    static final int RING_CAPACITY = 1 << 20;

    private final Path binary;
    private final Path runDir;
    private final Duration handshakeTimeout;
    /** Arguments before the bridge's own, such as {@code --language-service}. */
    private final List<String> args;

    private volatile Process process;
    private volatile boolean running;
    private Path shmPath;
    private SharedMemoryTransport transport;

    /**
     * @param binary           the {@code compute-vm} executable
     * @param runDir           directory for the shared-memory file; created if missing
     * @param handshakeTimeout how long to wait for the VM to report ready
     */
    public LocalVmHost(Path binary, Path runDir, Duration handshakeTimeout) {
        this(binary, runDir, handshakeTimeout, List.of());
    }

    /**
     * @param args arguments for the binary before the bridge's own, such as
     *             {@code --language-service} for the editor's language service
     */
    public LocalVmHost(Path binary, Path runDir, Duration handshakeTimeout, List<String> args) {
        this.binary = binary;
        this.runDir = runDir;
        this.handshakeTimeout = handshakeTimeout;
        this.args = List.copyOf(args);
    }

    @Override
    public synchronized VmInfo start() throws VmStartException {
        if (process != null) throw new IllegalStateException("VM already started");

        long nonce = new SecureRandom().nextLong();
        SharedHeader header;
        try {
            Files.createDirectories(runDir);
            deleteStaleFiles();
            shmPath = runDir.resolve(SHM_PREFIX + ProcessHandle.current().pid() + "-"
                + Long.toHexString(nonce) + SHM_SUFFIX);
            header = SharedHeader.create(shmPath, nonce, RING_CAPACITY);
        } catch (IOException e) {
            throw new VmStartException("Cannot create shared memory in " + runDir, e);
        }

        try {
            List<String> command = new ArrayList<>();
            command.add(binary.toString());
            command.addAll(args);
            command.addAll(List.of("--shm", shmPath.toString(), "--nonce", Long.toHexString(nonce)));
            process = new ProcessBuilder(command).start();
        } catch (IOException e) {
            close();
            throw new VmStartException("Cannot launch " + binary, e);
        }
        pumpStderr(process);

        VmInfo info;
        try {
            info = awaitHandshake(header);
        } catch (VmStartException e) {
            close();
            throw e;
        }
        Process vm = process;
        transport = new SharedMemoryTransport(header.buffer(), RING_CAPACITY,
            vm.getOutputStream(), vm.getInputStream(), vm::destroyForcibly);
        running = true;
        return info;
    }

    @Override
    public synchronized VmTransport transport() {
        if (transport == null) throw new IllegalStateException("VM not started");
        return transport;
    }

    @Override
    public synchronized void startTransport() {
        if (transport == null) throw new IllegalStateException("VM not started");
        transport.start();
    }

    private VmInfo awaitHandshake(SharedHeader header) throws VmStartException {
        long deadline = System.nanoTime() + handshakeTimeout.toNanos();
        while (true) {
            int state = header.state();
            if (state == BridgeLayout.STATE_READY) {
                return new VmInfo(header.vmPid(), header.vmVersion(), BridgeLayout.PROTOCOL_VERSION);
            }
            if (state == BridgeLayout.STATE_FAILED) {
                throw new VmStartException("VM rejected the handshake" + exitDetail());
            }
            if (!process.isAlive()) {
                throw new VmStartException("VM exited during the handshake" + exitDetail());
            }
            if (System.nanoTime() - deadline > 0) {
                throw new VmStartException("VM did not finish the handshake within " + handshakeTimeout);
            }
            try {
                Thread.sleep(5);
            } catch (InterruptedException e) {
                Thread.currentThread().interrupt();
                throw new VmStartException("Interrupted while waiting for the VM", e);
            }
        }
    }

    private String exitDetail() {
        try {
            if (process.waitFor(1, TimeUnit.SECONDS)) {
                return " (exit code " + process.exitValue() + ", see the compute-vm log above)";
            }
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
        }
        return "";
    }

    @Override
    public boolean isRunning() {
        Process p = process;
        return running && p != null && p.isAlive();
    }

    @Override
    public synchronized void close() {
        running = false;
        if (transport != null) transport.close();
        if (process != null) {
            try {
                process.getOutputStream().close();
            } catch (IOException ignored) {
                // The pipe is already closed, so the VM is already shutting down.
            }
            try {
                if (!process.waitFor(SHUTDOWN_GRACE.toMillis(), TimeUnit.MILLISECONDS)) {
                    LOGGER.warn("VM did not exit within {}, killing it", SHUTDOWN_GRACE);
                    process.destroyForcibly();
                }
            } catch (InterruptedException e) {
                Thread.currentThread().interrupt();
                process.destroyForcibly();
            }
            process = null;
            transport = null;
        }
        if (shmPath != null) {
            try {
                Files.deleteIfExists(shmPath);
            } catch (IOException ignored) {
                // Still mapped (Windows can't delete mapped files); removed on the next start.
            }
            shmPath = null;
        }
    }

    /** Removes bridge files left behind by earlier JVMs that didn't shut down cleanly. */
    private void deleteStaleFiles() throws IOException {
        try (DirectoryStream<Path> files = Files.newDirectoryStream(runDir, SHM_PREFIX + "*" + SHM_SUFFIX)) {
            for (Path path : files) {
                if (ownerIsAlive(path.getFileName().toString())) continue;
                try {
                    Files.deleteIfExists(path);
                } catch (IOException ignored) {
                    // Still mapped by a VM that hasn't exited yet; try again next start.
                }
            }
        }
    }

    /** Whether the JVM whose PID is encoded in a bridge file name is still running. */
    private static boolean ownerIsAlive(String fileName) {
        String rest = fileName.substring(SHM_PREFIX.length());
        int dash = rest.indexOf('-');
        if (dash < 0) return false;
        try {
            long pid = Long.parseLong(rest.substring(0, dash));
            return ProcessHandle.of(pid).map(ProcessHandle::isAlive).orElse(false);
        } catch (NumberFormatException e) {
            return false;
        }
    }

    private static void pumpStderr(Process process) {
        Thread thread = new Thread(() -> {
            try (BufferedReader reader = new BufferedReader(
                new InputStreamReader(process.getErrorStream(), StandardCharsets.UTF_8))) {
                String line;
                while ((line = reader.readLine()) != null) {
                    LOGGER.info(line);
                }
            } catch (IOException ignored) {
                // The VM exited and the pipe closed.
            }
        }, "compute-vm-log");
        thread.setDaemon(true);
        thread.start();
    }
}
