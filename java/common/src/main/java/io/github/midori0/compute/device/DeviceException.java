package io.github.midori0.compute.device;

/** A device call that failed: the program gets an {@link #exception()} with this message. */
public final class DeviceException extends Exception {
    private final String exception;

    public DeviceException(String exception, String message) {
        super(message, null, false, false);
        this.exception = exception;
    }

    /** A {@code DeviceError}: the device is gone, refuses, or can't do it. */
    public static DeviceException device(String message) {
        return new DeviceException("DeviceError", message);
    }

    /** The name of the builtin exception the program gets, such as {@code IndexError}. */
    public String exception() {
        return exception;
    }
}
