package io.github.midori0.compute.client;

import io.github.midori0.compute.bridge.Values;
import io.github.midori0.compute.network.ProgrammerOpenPayload;
import io.github.midori0.compute.network.ProgrammerReplyPayload;
import io.github.midori0.compute.network.ProgrammerRequestPayload;
import io.github.midori0.compute.network.ProgrammerStatusPayload;
import io.github.midori0.compute.programmer.ProgrammerProtocol;
import net.minecraft.client.Minecraft;
import net.minecraft.network.protocol.common.ServerboundCustomPayloadPacket;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Map;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.function.Consumer;

/**
 * The client's end of the Handheld Programmer's file requests: the editor asks, the
 * server checks and the VM answers. The editor never waits: each request is a future
 * completed on the client thread when its reply arrives.
 */
public final class ProgrammerClient {
    /**
     * The disc the editor is open on.
     *
     * @param computer for a Link Card, the computer whose files are open; else -1
     */
    public record Session(int id, String title, String discKey, boolean readOnly, long capacity, int computer) {
        public boolean linked() {
            return computer >= 0;
        }
    }

    /** An answer: the result if {@code ok}, else the exception and message to show. */
    public record Reply(boolean ok, Object value, String exception, String message, long used, long capacity) {
        static Reply failed(String message) {
            return new Reply(false, null, "OSError", message, -1, -1);
        }
    }

    private static final long TIMEOUT_SECONDS = 30;
    private static final AtomicInteger nextRequest = new AtomicInteger();
    private static final Map<Integer, CompletableFuture<Reply>> pending = new ConcurrentHashMap<>();
    private static final Map<Integer, ProgrammerProtocol.Assembler> replies = new ConcurrentHashMap<>();
    private static volatile Session session;
    private static volatile ProgrammerStatusPayload status;
    /** Opens the editor for a new session; set at start-up, kept apart so tests can swap it. */
    static volatile Consumer<Session> opener = s -> {
    };

    private ProgrammerClient() {
    }

    public static Session session() {
        return session;
    }

    /** How the open session's computer is doing, as the server last said; null before it has. */
    public static ProgrammerStatusPayload status() {
        Session s = session;
        ProgrammerStatusPayload st = status;
        return s != null && st != null && st.session() == s.id() ? st : null;
    }

    static void onStatus(ProgrammerStatusPayload p) {
        status = p;
    }

    static void onOpen(ProgrammerOpenPayload p) {
        pending.values().forEach(f -> f.complete(Reply.failed("The editor was opened again.")));
        pending.clear();
        replies.clear();
        session = new Session(p.session(), p.title(), p.discKey(), p.readOnly(), Math.max(0, p.capacity()), p.computer());
        opener.accept(session);
    }

    /** Sends a request about the open disc's files. */
    public static CompletableFuture<Reply> request(String op, Object... args) {
        Session s = session;
        if (s == null) return CompletableFuture.completedFuture(Reply.failed("The editor isn't open on a disc."));
        List<Object> body = new ArrayList<>();
        body.add(op);
        body.addAll(Arrays.asList(args));
        byte[] encoded = Values.encode(body);
        if (encoded.length > ProgrammerProtocol.MAX_REQUEST) {
            return CompletableFuture.completedFuture(Reply.failed("That is larger than the editor can save."));
        }
        var connection = Minecraft.getInstance().getConnection();
        if (connection == null) return CompletableFuture.completedFuture(Reply.failed("Not connected."));
        int id = nextRequest.incrementAndGet();
        CompletableFuture<Reply> reply = new CompletableFuture<>();
        pending.put(id, reply);
        List<byte[]> parts = ProgrammerProtocol.split(encoded);
        for (int i = 0; i < parts.size(); i++) {
            connection.send(new ServerboundCustomPayloadPacket(
                new ProgrammerRequestPayload(s.id(), id, i, i == parts.size() - 1, parts.get(i))));
        }
        return reply.completeOnTimeout(Reply.failed("The server didn't answer."), TIMEOUT_SECONDS, TimeUnit.SECONDS)
            .whenComplete((r, e) -> {
                pending.remove(id);
                replies.remove(id);
            });
    }

    static void onReply(ProgrammerReplyPayload p) {
        Session s = session;
        CompletableFuture<Reply> waiting = pending.get(p.request());
        if (s == null || s.id() != p.session() || waiting == null) return;
        byte[] body;
        try {
            body = replies.computeIfAbsent(p.request(), k -> new ProgrammerProtocol.Assembler(ProgrammerProtocol.MAX_REPLY))
                .add(p.request(), p.part(), p.last(), p.chunk());
        } catch (ProgrammerProtocol.Invalid e) {
            waiting.complete(Reply.failed("The server's answer was garbled."));
            return;
        }
        if (body == null) return;
        waiting.complete(decode(body));
    }

    /** A reply body: {@code [ok, result or [exception, message], used, capacity]}. */
    static Reply decode(byte[] body) {
        try {
            if (Values.decode(body) instanceof List<?> l && l.size() == 4 && l.get(0) instanceof Boolean ok
                && l.get(2) instanceof Long used && l.get(3) instanceof Long capacity) {
                if (ok) return new Reply(true, l.get(1), null, null, used, capacity);
                if (l.get(1) instanceof List<?> err && err.size() == 2 && err.get(0) instanceof String exception
                    && err.get(1) instanceof String message) {
                    return new Reply(false, null, exception, message, used, capacity);
                }
            }
        } catch (Values.DecodeException ignored) {
            // Falls through to the failure below.
        }
        return Reply.failed("The server's answer was garbled.");
    }
}
