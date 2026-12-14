package io.github.midori0.compute.vm;

import io.github.midori0.compute.bridge.Messages;
import io.github.midori0.compute.bridge.Values;

import java.nio.file.Path;
import java.time.Duration;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Map;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicInteger;

/**
 * Minecraft's own requests on a volume's files, served by the VM ({@code Messages.FILES})
 * under the same rules as programs' file calls. Requests are sent directly without waiting
 * and answered on the bridge thread, so neither blocks the server thread.
 */
public final class VmFiles {
    /** How long a request may take before it fails. */
    private static final Duration TIMEOUT = Duration.ofSeconds(20);

    /**
     * What the VM answered.
     *
     * @param value     the result, if {@code ok}
     * @param exception the exception's name, if not {@code ok}
     * @param used      what the volume now uses, in bytes (-1 if unknown)
     * @param capacity  its capacity
     */
    public record Result(boolean ok, Object value, String exception, String message, long used, long capacity) {
        static Result failed(String exception, String message) {
            return new Result(false, null, exception, message, -1, -1);
        }
    }

    private final VmManager vm;
    private final AtomicInteger nextCall = new AtomicInteger(1);
    private final Map<Integer, CompletableFuture<Result>> pending = new ConcurrentHashMap<>();

    public VmFiles(VmManager vm) {
        this.vm = vm;
    }

    /**
     * Sends a request on the files in {@code root}. Never throws; failures complete the result.
     *
     * @param rom whether to see the files as a computer's programs do, with the ROM at
     *            {@code /rom}, rather than as a disc's
     */
    public CompletableFuture<Result> request(Path root, long capacity, boolean readOnly, boolean rom, String op,
                                             Object... args) {
        int call = nextCall.getAndUpdate(n -> n == Integer.MAX_VALUE ? 1 : n + 1);
        CompletableFuture<Result> result = new CompletableFuture<>();
        pending.put(call, result);
        List<Object> payload = new ArrayList<>(List.of(root.toAbsolutePath().normalize().toString(), capacity, readOnly, rom, op));
        payload.addAll(Arrays.asList(args));
        byte[] encoded = Values.encode(payload);
        if (!vm.send(Messages.FILES, 0, call, encoded)) {
            complete(call, unavailable());
            return result;
        }
        return result.completeOnTimeout(Result.failed("TimeoutError", "the VM took too long to answer"),
                TIMEOUT.toMillis(), TimeUnit.MILLISECONDS)
            .whenComplete((r, e) -> pending.remove(call));
    }

    /** A {@code FILES_REPLY} or {@code FILES_ERROR} from the VM. Bridge thread. */
    public void onReply(int kind, int call, byte[] payload) {
        Object decoded;
        try {
            decoded = Values.decode(payload);
        } catch (Values.DecodeException e) {
            complete(call, Result.failed("OSError", "malformed reply from the VM"));
            return;
        }
        if (kind == Messages.FILES_REPLY && decoded instanceof List<?> l && l.size() == 3
            && l.get(1) instanceof Long used && l.get(2) instanceof Long capacity) {
            complete(call, new Result(true, l.get(0), null, null, used, capacity));
        } else if (kind == Messages.FILES_ERROR && decoded instanceof List<?> l && l.size() == 2
            && l.get(0) instanceof String exception && l.get(1) instanceof String message) {
            complete(call, Result.failed(exception, message));
        } else {
            complete(call, Result.failed("OSError", "malformed reply from the VM"));
        }
    }

    /** The VM is gone: every waiting request fails at once. */
    public void onClosed() {
        for (Integer call : List.copyOf(pending.keySet())) complete(call, unavailable());
    }

    private void complete(int call, Result result) {
        CompletableFuture<Result> f = pending.remove(call);
        if (f != null) f.complete(result);
    }

    private static Result unavailable() {
        return Result.failed("OSError", "the computer VM isn't running. Try again in a moment");
    }
}
