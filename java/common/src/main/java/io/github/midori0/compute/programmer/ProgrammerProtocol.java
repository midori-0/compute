package io.github.midori0.compute.programmer;

import io.github.midori0.compute.bridge.Values;

import java.io.ByteArrayOutputStream;
import java.util.ArrayList;
import java.util.List;
import java.util.Set;

/**
 * The Handheld Programmer's file requests between client and server, apart from
 * Minecraft's classes so the server's checks can be tested on their own.
 *
 * <p>A request is an encoded value ({@link Messages}) {@code [op, *args]}; a reply is
 * {@code [ok, result or [exception, message], used, capacity]}. Both travel in parts of
 * at most {@link #CHUNK} bytes, because the client may send at most 32 KiB in one packet
 * and a file can be larger. Everything from the client is checked before it reaches the
 * VM: sizes, shapes and types.
 *
 * <table>
 *   <caption>Requests</caption>
 *   <tr><th>op</th><th>args</th><th>result</th></tr>
 *   <tr><td>{@code tree}</td><td>none</td><td>{@code [[[path, is_dir, size], ...], truncated]}</td></tr>
 *   <tr><td>{@code read}</td><td>{@code path}</td><td>bytes; at most {@link #MAX_FILE}</td></tr>
 *   <tr><td>{@code write}</td><td>{@code path, bytes}</td><td>none</td></tr>
 *   <tr><td>{@code mkdir}</td><td>{@code path}</td><td>none</td></tr>
 *   <tr><td>{@code rename}</td><td>{@code from, to}</td><td>none</td></tr>
 *   <tr><td>{@code delete}</td><td>{@code path}</td><td>none</td></tr>
 * </table>
 */
public final class ProgrammerProtocol {
    /** The largest file the editor opens or saves. */
    public static final int MAX_FILE = 64 * 1024;
    /** The longest path a request may name. */
    public static final int MAX_PATH = 1024;
    /** The most bytes in one part: under the 32 KiB a client may send in a packet. */
    public static final int CHUNK = 30_000;
    /** The largest request, assembled: a whole file plus its path. */
    public static final int MAX_REQUEST = MAX_FILE + 2 * MAX_PATH + 64;
    /** The largest reply, assembled: the VM caps the file tree at 256 KiB. */
    public static final int MAX_REPLY = 320 * 1024;
    /** The most entries the file tree lists. */
    public static final int MAX_TREE = 4096;
    /** The most requests a player may have waiting at once. */
    public static final int MAX_IN_FLIGHT = 8;

    private static final Set<String> WRITES = Set.of("write", "mkdir", "rename", "delete");

    /** A request the client sent that isn't one the server serves. */
    public static final class Invalid extends Exception {
        public Invalid(String message) {
            super(message);
        }
    }

    /** A checked request. */
    public record Request(String op, List<Object> args) {
        public boolean writes() {
            return WRITES.contains(op);
        }
    }

    private ProgrammerProtocol() {
    }

    /** Decodes and checks a request body. */
    public static Request parse(byte[] body) throws Invalid {
        if (body.length > MAX_REQUEST) throw new Invalid("request too large");
        Object value;
        try {
            value = Values.decode(body);
        } catch (Values.DecodeException e) {
            throw new Invalid("malformed request");
        }
        if (!(value instanceof List<?> list) || list.isEmpty() || !(list.get(0) instanceof String op)) {
            throw new Invalid("malformed request");
        }
        List<Object> args = new ArrayList<>(list.subList(1, list.size()));
        switch (op) {
            case "tree", "stop", "watch", "unwatch" -> expect(args);
            case "read", "mkdir", "delete", "run" -> expect(args, String.class);
            case "rename" -> expect(args, String.class, String.class);
            case "write" -> {
                expect(args, String.class, byte[].class);
                if (((byte[]) args.get(1)).length > MAX_FILE) throw new Invalid("file larger than the editor allows");
            }
            default -> throw new Invalid("unknown request");
        }
        for (Object arg : args) {
            if (arg instanceof String path && (path.isEmpty() || path.length() > MAX_PATH || path.indexOf('\0') >= 0)) {
                throw new Invalid("bad path");
            }
        }
        return new Request(op, List.copyOf(args));
    }

    private static void expect(List<Object> args, Class<?>... types) throws Invalid {
        if (args.size() != types.length) throw new Invalid("wrong number of arguments");
        for (int i = 0; i < types.length; i++) {
            if (!types[i].isInstance(args.get(i))) throw new Invalid("wrong argument type");
        }
    }

    /** Splits a body into parts of at most {@link #CHUNK} bytes; there is always at least one. */
    public static List<byte[]> split(byte[] body) {
        List<byte[]> parts = new ArrayList<>();
        for (int at = 0; at < body.length || parts.isEmpty(); at += CHUNK) {
            int end = Math.min(body.length, at + CHUNK);
            byte[] part = new byte[end - at];
            System.arraycopy(body, at, part, 0, part.length);
            parts.add(part);
        }
        return parts;
    }

    /**
     * Puts one message's parts back together. Parts must arrive in order, numbered from 0;
     * anything else, or more than {@code max} bytes in all, is refused and starts over.
     */
    public static final class Assembler {
        private final int max;
        private final ByteArrayOutputStream buffer = new ByteArrayOutputStream();
        private int request = -1;
        private int nextPart;

        public Assembler(int max) {
            this.max = max;
        }

        /** Adds a part; returns the whole message once its last part has arrived, else null. */
        public byte[] add(int request, int part, boolean last, byte[] chunk) throws Invalid {
            if (part == 0) {
                buffer.reset();
                this.request = request;
                nextPart = 0;
            }
            if (request != this.request || part != nextPart || chunk.length > CHUNK
                || buffer.size() + chunk.length > max) {
                buffer.reset();
                this.request = -1;
                throw new Invalid("message parts out of order or too large");
            }
            buffer.writeBytes(chunk);
            nextPart++;
            if (!last) return null;
            byte[] whole = buffer.toByteArray();
            buffer.reset();
            this.request = -1;
            return whole;
        }
    }

    /** A reply's body. */
    public static byte[] reply(boolean ok, Object result, long used, long capacity) {
        return Values.encode(java.util.Arrays.asList(ok, result, used, capacity));
    }

    /** An error reply's body. */
    public static byte[] error(String exception, String message, long used, long capacity) {
        return reply(false, List.of(exception, message), used, capacity);
    }
}
