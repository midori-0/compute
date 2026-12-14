package io.github.midori0.compute.bridge;

/** Thrown when the VM can't be started or the handshake fails. */
public class VmStartException extends Exception {
    public VmStartException(String message) {
        super(message);
    }

    public VmStartException(String message, Throwable cause) {
        super(message, cause);
    }
}
