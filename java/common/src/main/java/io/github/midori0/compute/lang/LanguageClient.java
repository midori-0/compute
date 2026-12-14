package io.github.midori0.compute.lang;

import io.github.midori0.compute.Compute;
import io.github.midori0.compute.bridge.Messages;
import io.github.midori0.compute.bridge.Values;
import io.github.midori0.compute.bridge.VmTransport;
import io.github.midori0.compute.vm.VmManager;

import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Map;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.Executor;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicInteger;

/**
 * The editor's end of the language service: {@code compute-vm
 * --language-service}, run on the player's computer and supervised like the server's VM,
 * restarting with backoff when it dies.
 *
 * <p>Nothing here waits. Start-up runs on {@code sender} off the caller's thread, sends go
 * directly to the non-blocking bridge in order, and answers arrive on the bridge thread and
 * go to the {@link Listener}. While the service is down, requests are dropped and
 * completions come back empty, so the editor keeps working without highlighting and errors
 * until it is back.
 */
public final class LanguageClient {
    /** Highlighting and errors for one version of a document. */
    public record Analysis(int document, int version, int[] spans, List<Diagnostic> diagnostics) {
    }

    /** An error to underline; positions are 0-based, columns in UTF-16 units as Java counts them. */
    public record Diagnostic(int line, int col, int endLine, int endCol, String message) {
    }

    public record Item(String label, int kind, String detail, String doc) {
    }

    /** Completions replacing the line from column {@code start} to the requested position. */
    public record Completions(int start, List<Item> items) {
        public static final Completions NONE = new Completions(0, List.of());
    }

    /** Where answers go. Called on the bridge thread, or the thread that restarted the service. */
    public interface Listener {
        void analysis(Analysis analysis);

        /** The service stopped ({@code false}) or is running again ({@code true}). */
        void availability(boolean available);
    }

    private static final long COMPLETION_TIMEOUT_MS = 5000;

    private final VmManager vm;
    private final Executor sender;
    /** Each document's newest version asked for: answers for older ones are dropped. */
    private final Map<Integer, Integer> latest = new ConcurrentHashMap<>();
    private final Map<Integer, CompletableFuture<Completions>> pending = new ConcurrentHashMap<>();
    private final AtomicInteger nextDocument = new AtomicInteger(1);
    private final AtomicInteger nextRequest = new AtomicInteger(1);
    private volatile Listener listener = new Listener() {
        @Override
        public void analysis(Analysis analysis) {
        }

        @Override
        public void availability(boolean available) {
        }
    };
    private volatile boolean available;

    /**
     * @param gameDir the game directory; the binary is extracted under {@code .compute}
     * @param sender  runs start-up off the caller's thread
     */
    public LanguageClient(Path gameDir, Executor sender) {
        this.vm = new VmManager(gameDir, "Compute language service", List.of("--language-service"));
        this.sender = sender;
    }

    /** Starts the service in the background. */
    public void start(Listener listener) {
        this.listener = listener;
        sender.execute(() -> {
            vm.start(new VmTransport.Listener() {
                @Override
                public void onMessage(int kind, int document, int call, byte[] payload) {
                    receive(kind, document, call, payload);
                }

                @Override
                public void onClosed() {
                    setAvailable(false);
                }
            }, () -> setAvailable(true));
            setAvailable(vm.isRunning());
        });
    }

    public boolean available() {
        return available;
    }

    private void setAvailable(boolean now) {
        available = now;
        if (!now) {
            for (Integer id : List.copyOf(pending.keySet())) {
                CompletableFuture<Completions> f = pending.remove(id);
                if (f != null) f.complete(Completions.NONE);
            }
        }
        listener.availability(now);
    }

    /** A new document's ID. */
    public int newDocument() {
        return nextDocument.getAndIncrement();
    }

    /** Asks for highlighting and errors for {@code version} of a document's text. */
    public void analyze(int document, int version, String text) {
        latest.put(document, version);
        if (!available) return;
        byte[] payload = Values.encode(text);
        vm.send(Messages.ANALYZE, document, version, payload);
    }

    /** Forgets a closed document. */
    public void close(int document) {
        latest.remove(document);
    }

    /**
     * Asks for completions at a position; completes empty if the service is down or slow.
     *
     * @param modules the other modules the document could import
     */
    public CompletableFuture<Completions> complete(int document, String text, int line, int col, List<String> modules) {
        if (!available) return CompletableFuture.completedFuture(Completions.NONE);
        int request = nextRequest.getAndIncrement();
        CompletableFuture<Completions> result = new CompletableFuture<>();
        pending.put(request, result);
        byte[] payload = Values.encode(Arrays.asList(text, (long) line, (long) col, new ArrayList<Object>(modules)));
        if (!vm.send(Messages.COMPLETE, document, request, payload)) {
            pending.remove(request);
            return CompletableFuture.completedFuture(Completions.NONE);
        }
        return result.completeOnTimeout(Completions.NONE, COMPLETION_TIMEOUT_MS, TimeUnit.MILLISECONDS)
            .whenComplete((r, e) -> pending.remove(request));
    }

    /** Stops the service. */
    public void stop() {
        available = false;
        vm.stop();
    }

    private void receive(int kind, int document, int call, byte[] payload) {
        try {
            switch (kind) {
                case Messages.ANALYSIS -> {
                    // An answer for text that has changed since doesn't fit it any more.
                    Integer newest = latest.get(document);
                    if (newest == null || newest != call) return;
                    if (!(Values.decode(payload) instanceof List<?> l) || l.size() != 2
                        || !(l.get(0) instanceof byte[] tokens) || !(l.get(1) instanceof List<?> diags)) {
                        return;
                    }
                    listener.analysis(new Analysis(document, call, Spans.decode(tokens), diagnostics(diags)));
                }
                case Messages.COMPLETIONS -> {
                    CompletableFuture<Completions> f = pending.remove(call);
                    if (f == null) return;
                    if (!(Values.decode(payload) instanceof List<?> l) || l.size() != 2
                        || !(l.get(0) instanceof Long start) || !(l.get(1) instanceof List<?> items)) {
                        f.complete(Completions.NONE);
                        return;
                    }
                    f.complete(new Completions((int) (long) start, items(items)));
                }
                default -> {
                }
            }
        } catch (Values.DecodeException | IllegalArgumentException e) {
            Compute.LOGGER.warn("Ignoring a malformed answer from the language service: {}", e.getMessage());
        }
    }

    private static List<Diagnostic> diagnostics(List<?> raw) {
        List<Diagnostic> out = new ArrayList<>();
        for (Object o : raw) {
            if (o instanceof List<?> d && d.size() == 5 && d.get(0) instanceof Long line && d.get(1) instanceof Long col
                && d.get(2) instanceof Long endLine && d.get(3) instanceof Long endCol && d.get(4) instanceof String msg) {
                out.add(new Diagnostic(clamp(line), clamp(col), clamp(endLine), clamp(endCol), msg));
            }
        }
        return out;
    }

    private static List<Item> items(List<?> raw) {
        List<Item> out = new ArrayList<>();
        for (Object o : raw) {
            if (o instanceof List<?> i && i.size() == 4 && i.get(0) instanceof String label && i.get(1) instanceof Long kind
                && i.get(2) instanceof String detail && i.get(3) instanceof String doc) {
                out.add(new Item(label, clamp(kind), detail, doc));
            }
        }
        return out;
    }

    private static int clamp(long v) {
        return (int) Math.max(0, Math.min(Integer.MAX_VALUE, v));
    }
}
