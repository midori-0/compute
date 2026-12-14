package io.github.midori0.compute.bridge;

/**
 * How Minecraft reaches a VM.
 *
 * <p>{@link LocalVmHost} launches and supervises a {@code compute-vm} process on this machine.
 * A remote host that connects to an already-running VM can be added later behind this same
 * interface.
 */
public interface VmHost extends AutoCloseable {
    /**
     * Starts or connects to the VM and completes the handshake.
     *
     * @return what the VM reported about itself
     * @throws VmStartException if the VM can't be reached or rejects the handshake
     */
    VmInfo start() throws VmStartException;

    /**
     * The transport to the VM. Set a listener on it, then call {@link #startTransport()}.
     *
     * @throws IllegalStateException if the VM hasn't been started
     */
    VmTransport transport();

    /** Starts delivering messages from the VM to the transport's listener. */
    void startTransport();

    /** Whether the VM is currently reachable. */
    boolean isRunning();

    /** Shuts the VM down or disconnects from it. Safe to call more than once. */
    @Override
    void close();
}
