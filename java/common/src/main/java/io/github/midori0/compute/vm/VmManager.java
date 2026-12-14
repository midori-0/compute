package io.github.midori0.compute.vm;

import io.github.midori0.compute.Compute;
import io.github.midori0.compute.bridge.LocalVmHost;
import io.github.midori0.compute.bridge.NativeBinaries;
import io.github.midori0.compute.bridge.VmHost;
import io.github.midori0.compute.bridge.VmInfo;
import io.github.midori0.compute.bridge.VmStartException;
import io.github.midori0.compute.bridge.VmTransport;

import java.nio.file.Path;
import java.time.Duration;
import java.util.List;

/**
 * Owns the VM for one running server, and restarts it if it dies.
 *
 * <p>If the VM can't start, the error is logged and the server keeps running; computers
 * stay off until it can.
 *
 * <p>Sending never waits (see the bridge's transport), so the server thread can send
 * replies and device changes directly.
 *
 * <p>Two JVM system properties let operators work around hosts that restrict executables:
 * <ul>
 *   <li>{@code compute.vm.binary}: use this {@code compute-vm} executable instead of the
 *       bundled one.</li>
 *   <li>{@code compute.vm.extractDir}: extract the bundled binary here instead of
 *       {@code <game dir>/.compute/vm}.</li>
 * </ul>
 */
public final class VmManager {
    private static final Duration HANDSHAKE_TIMEOUT = Duration.ofSeconds(10);
    private static final Duration MAX_BACKOFF = Duration.ofSeconds(30);
    /** A VM that ran this long before dying restarts after the shortest wait again. */
    private static final Duration STABLE_UPTIME = Duration.ofMinutes(1);

    /** Called after the VM restarts, on whatever thread restarted it. */
    public interface RestartListener {
        void restarted();
    }

    private final Path computeDir;
    /** What the process is called in logs, such as "Compute VM". */
    private final String name;
    /** Arguments for the binary, such as {@code --language-service}. */
    private final List<String> args;
    private volatile VmHost host;
    /** The running host's transport, kept here so that sending never waits on the host. */
    private volatile VmTransport transport;
    private VmTransport.Listener listener;
    private RestartListener restartListener;
    private volatile boolean stopped;
    private Duration backoff = Duration.ofSeconds(1);
    private long launchedAt;
    private Thread restarter;

    public VmManager(Path gameDir) {
        this(gameDir, "Compute VM", List.of());
    }

    /**
     * Supervises another process run from the same binary, such as the editor's language
     * service, the same way.
     *
     * @param name what logs call it
     * @param args the binary's arguments, before the bridge's own
     */
    public VmManager(Path gameDir, String name, List<String> args) {
        this.computeDir = gameDir.resolve(".compute");
        this.name = name;
        this.args = List.copyOf(args);
    }

    /** Starts the VM, sending its messages to {@code listener}. */
    public synchronized void start(VmTransport.Listener listener, RestartListener restartListener) {
        this.listener = listener;
        this.restartListener = restartListener;
        if (!launch() && !stopped) {
            startRestarter();
        }
    }

    private synchronized boolean launch() {
        if (stopped) return false;
        try {
            Path binary = resolveBinary();
            VmHost newHost = new LocalVmHost(binary, computeDir.resolve("run"), HANDSHAKE_TIMEOUT, args);
            VmInfo info = newHost.start();
            newHost.transport().setListener(new VmTransport.Listener() {
                @Override
                public void onMessage(int kind, int computer, int call, byte[] payload) {
                    listener.onMessage(kind, computer, call, payload);
                }

                @Override
                public void onClosed() {
                    listener.onClosed();
                    vmDied(newHost);
                }
            });
            host = newHost;
            transport = newHost.transport();
            newHost.startTransport();
            Compute.LOGGER.info("{} {} started (pid {}, protocol {})",
                name, info.version(), info.pid(), info.protocolVersion());
            launchedAt = System.nanoTime();
            return true;
        } catch (VmStartException e) {
            Compute.LOGGER.error("{} failed to start", name, e);
            host = null;
            transport = null;
            return false;
        }
    }

    private void vmDied(VmHost dead) {
        synchronized (this) {
            if (stopped || host != dead) return;
            host = null;
            transport = null;
            dead.close();
            if (System.nanoTime() - launchedAt >= STABLE_UPTIME.toNanos()) backoff = Duration.ofSeconds(1);
            Compute.LOGGER.error("{} stopped unexpectedly; restarting it", name);
            startRestarter();
        }
    }

    private synchronized void startRestarter() {
        if (stopped || (restarter != null && restarter.isAlive())) return;
        Thread thread = new Thread(this::restartLoop, "compute-vm-restart");
        thread.setDaemon(true);
        restarter = thread;
        thread.start();
    }

    private void restartLoop() {
        try {
            while (!stopped) {
                Duration wait;
                synchronized (this) {
                    if (stopped) return;
                    wait = backoff;
                    backoff = backoff.multipliedBy(2).compareTo(MAX_BACKOFF) > 0 ? MAX_BACKOFF : backoff.multipliedBy(2);
                }
                try {
                    Thread.sleep(wait.toMillis());
                } catch (InterruptedException e) {
                    return;
                }
                if (launch()) {
                    RestartListener rl = restartListener;
                    if (rl != null) rl.restarted();
                    return;
                }
            }
        } finally {
            synchronized (this) {
                if (restarter == Thread.currentThread()) restarter = null;
            }
        }
    }

    public boolean isRunning() {
        VmHost h = host;
        return h != null && h.isRunning();
    }

    /** Whether {@link #stop()} has been called on this manager. */
    public boolean isStopped() {
        return stopped;
    }

    /**
     * Sends a message to the VM, without waiting. Any thread may call it.
     *
     * @return false if it can't be sent: the VM isn't running, or the message is larger
     *         than the bridge carries
     */
    public boolean send(int kind, int computer, int call, byte[] payload) {
        VmTransport t = transport;
        if (t == null) return false;
        try {
            return t.send(kind, computer, call, payload);
        } catch (IllegalArgumentException e) {
            Compute.LOGGER.error("Dropping a message of kind {} for computer {}", kind, computer, e);
            return false;
        }
    }

    public synchronized void stop() {
        stopped = true;
        transport = null;
        if (restarter != null) {
            restarter.interrupt();
            restarter = null;
        }
        if (host != null) {
            host.close();
            host = null;
            Compute.LOGGER.info("{} stopped", name);
        }
    }

    private Path resolveBinary() throws VmStartException {
        String override = System.getProperty("compute.vm.binary");
        if (override != null) return Path.of(override);

        String extractDir = System.getProperty("compute.vm.extractDir");
        return NativeBinaries.extract(extractDir != null ? Path.of(extractDir) : computeDir.resolve("vm"));
    }
}
