package io.github.midori0.compute.bridge;

import java.io.ByteArrayOutputStream;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.CharacterCodingException;
import java.nio.charset.CharsetDecoder;
import java.nio.charset.CodingErrorAction;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * The encoding of message payloads: one value, as {@code compute-protocol}'s {@code msg::Value}
 * encodes it. Values map to Java as: {@code None} to {@code null}, bool to {@link Boolean},
 * int to {@link Long}, float to {@link Double}, str to {@link String}, bytes to
 * {@code byte[]}, list to {@link List}, and dict to a {@link LinkedHashMap}.
 */
public final class Values {
    private static final ThreadLocal<CharsetDecoder> UTF8_DECODER = ThreadLocal.withInitial(() ->
        StandardCharsets.UTF_8.newDecoder()
            .onMalformedInput(CodingErrorAction.REPORT)
            .onUnmappableCharacter(CodingErrorAction.REPORT));

    private Values() {
    }

    /** Thrown for a payload that isn't a valid encoding. */
    public static final class DecodeException extends Exception {
        DecodeException(String message) {
            super(message);
        }
    }

    public static byte[] encode(Object value) {
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        encodeInto(value, out);
        return out.toByteArray();
    }

    /**
     * Wraps pre-encoded items into an encoded list without re-encoding them.
     * Each entry in {@code encodedItems} must be a complete value produced by {@link #encode}.
     */
    public static byte[] encodeRawList(List<byte[]> encodedItems) {
        int total = 5;
        for (byte[] item : encodedItems) total += item.length;
        ByteArrayOutputStream out = new ByteArrayOutputStream(total);
        out.write(7);
        putInt(out, encodedItems.size());
        for (byte[] item : encodedItems) out.writeBytes(item);
        return out.toByteArray();
    }

    /** Exact number of bytes {@link #encode} will write for {@code value}, without allocating. */
    public static long encodedSize(Object value) {
        return switch (value) {
            case null -> 1L;
            case Boolean ignored -> 1L;
            case Long ignored -> 9L;
            case Integer ignored -> 9L;
            case Double ignored -> 9L;
            case String s -> 5L + utf8Length(s);
            case byte[] bytes -> 5L + bytes.length;
            case List<?> list -> {
                long total = 5L;
                for (Object item : list) total += encodedSize(item);
                yield total;
            }
            case Map<?, ?> map -> {
                long total = 5L;
                for (Map.Entry<?, ?> e : map.entrySet()) {
                    total += encodedSize(e.getKey()) + encodedSize(e.getValue());
                }
                yield total;
            }
            default -> throw new IllegalArgumentException("cannot encode " + value.getClass().getName());
        };
    }

    private static int utf8Length(String s) {
        int len = 0;
        for (int i = 0, n = s.length(); i < n; i++) {
            char c = s.charAt(i);
            if (c < 0x80) {
                len += 1;
            } else if (c < 0x800) {
                len += 2;
            } else if (Character.isHighSurrogate(c) && i + 1 < n && Character.isLowSurrogate(s.charAt(i + 1))) {
                len += 4;
                i++;
            } else if (Character.isSurrogate(c)) {
                // String.getBytes(UTF_8) replaces unpaired surrogates with '?' (1 byte).
                len += 1;
            } else {
                len += 3;
            }
        }
        return len;
    }

    private static void putInt(ByteArrayOutputStream out, int v) {
        out.write(v);
        out.write(v >>> 8);
        out.write(v >>> 16);
        out.write(v >>> 24);
    }

    private static void putLong(ByteArrayOutputStream out, long v) {
        putInt(out, (int) v);
        putInt(out, (int) (v >>> 32));
    }

    private static void encodeInto(Object value, ByteArrayOutputStream out) {
        switch (value) {
            case null -> out.write(0);
            case Boolean b -> out.write(b ? 2 : 1);
            case Long l -> {
                out.write(3);
                putLong(out, l);
            }
            case Integer i -> {
                out.write(3);
                putLong(out, i);
            }
            case Double d -> {
                out.write(4);
                putLong(out, Double.doubleToRawLongBits(d));
            }
            case String s -> {
                byte[] bytes = s.getBytes(StandardCharsets.UTF_8);
                out.write(5);
                putInt(out, bytes.length);
                out.writeBytes(bytes);
            }
            case byte[] bytes -> {
                out.write(6);
                putInt(out, bytes.length);
                out.writeBytes(bytes);
            }
            case List<?> list -> {
                out.write(7);
                putInt(out, list.size());
                for (Object item : list) encodeInto(item, out);
            }
            case Map<?, ?> map -> {
                out.write(8);
                putInt(out, map.size());
                for (Map.Entry<?, ?> e : map.entrySet()) {
                    encodeInto(e.getKey(), out);
                    encodeInto(e.getValue(), out);
                }
            }
            default -> throw new IllegalArgumentException("cannot encode " + value.getClass().getName());
        }
    }

    /** Decodes one value that must use all of {@code bytes}. */
    public static Object decode(byte[] bytes) throws DecodeException {
        ByteBuffer in = ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN);
        Object v = decode(in, 0);
        if (in.hasRemaining()) throw new DecodeException("trailing bytes");
        return v;
    }

    private static int length(ByteBuffer in) throws DecodeException {
        need(in, 4);
        int n = in.getInt();
        if (n < 0) throw new DecodeException("length out of range");
        return n;
    }

    private static void need(ByteBuffer in, int n) throws DecodeException {
        if (in.remaining() < n) throw new DecodeException("truncated");
    }

    private static Object decode(ByteBuffer in, int depth) throws DecodeException {
        if (depth > Messages.MAX_DEPTH) throw new DecodeException("nested too deeply");
        need(in, 1);
        int tag = in.get();
        switch (tag) {
            case 0:
                return null;
            case 1:
                return Boolean.FALSE;
            case 2:
                return Boolean.TRUE;
            case 3:
                need(in, 8);
                return in.getLong();
            case 4:
                need(in, 8);
                return in.getDouble();
            case 5: {
                int n = length(in);
                need(in, n);
                if (n == 0) return "";
                ByteBuffer slice = in.slice(in.position(), n);
                in.position(in.position() + n);
                CharsetDecoder decoder = UTF8_DECODER.get();
                decoder.reset();
                try {
                    return decoder.decode(slice).toString();
                } catch (CharacterCodingException e) {
                    throw new DecodeException("invalid UTF-8");
                }
            }
            case 6: {
                int n = length(in);
                need(in, n);
                byte[] b = new byte[n];
                in.get(b);
                return b;
            }
            case 7: {
                int n = length(in);
                // Every value takes at least one byte, which bounds the allocation.
                if (n > in.remaining()) throw new DecodeException("truncated");
                List<Object> list = new ArrayList<>(n);
                for (int i = 0; i < n; i++) list.add(decode(in, depth + 1));
                return list;
            }
            case 8: {
                int n = length(in);
                if (n > in.remaining() / 2) throw new DecodeException("truncated");
                Map<Object, Object> map = new LinkedHashMap<>();
                for (int i = 0; i < n; i++) {
                    Object k = decode(in, depth + 1);
                    map.put(k, decode(in, depth + 1));
                }
                return map;
            }
            default:
                throw new DecodeException("unknown tag " + tag);
        }
    }
}
