package io.github.midori0.compute.bridge;

/**
 * Sends and receives messages to and from the VM, whatever carries them.
 *
 * <p>Message kinds and payloads are in {@link Messages}. Everything above the transport uses
 * this interface only, so a network transport can replace shared memory later.
 */
public interface VmTransport {
    /** Receives messages from the VM, on the transport's own thread. */
    interface Listener {
        void onMessage(int kind, int computer, int call, byte[] payload);

        /** The VM is gone; no more messages will arrive. */
        void onClosed();
    }

    /** Sets where messages from the VM go. Call before the first message can arrive. */
    void setListener(Listener listener);

    /**
     * Sends a message to the VM, without waiting: any thread may call it, the server thread
     * included. Messages from one thread arrive in the order they were sent.
     *
     * @return {@code false} if the VM is gone, or has stopped reading
     * @throws IllegalArgumentException if the payload is larger than the transport allows
     */
    boolean send(int kind, int computer, int call, byte[] payload);
}
