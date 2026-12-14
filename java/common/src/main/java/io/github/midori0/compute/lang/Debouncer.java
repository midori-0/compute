package io.github.midori0.compute.lang;

/**
 * Holds back analysis while the player types: a version of the text is sent once it has
 * stood unchanged for a moment, so a burst of keys costs one request, not one each.
 * Driven by the caller's clock (the client tick), so it needs no thread of its own.
 */
public final class Debouncer {
    private final long delayNanos;
    private long lastEdit;
    private int edited = -1;
    private int sent = -1;

    public Debouncer(long delayNanos) {
        this.delayNanos = delayNanos;
    }

    /** The text changed to {@code version} at {@code now}. */
    public void edited(int version, long now) {
        edited = version;
        lastEdit = now;
    }

    /** The version to send now, or -1 if none is due yet. */
    public int due(long now) {
        if (edited <= sent || now - lastEdit < delayNanos) return -1;
        sent = edited;
        return edited;
    }

    /** Send the current version again (the service restarted and forgot everything). */
    public void resend() {
        sent = -1;
        lastEdit = Long.MIN_VALUE / 2;
    }
}
