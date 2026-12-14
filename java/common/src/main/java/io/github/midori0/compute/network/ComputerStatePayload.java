package io.github.midori0.compute.network;

import io.github.midori0.compute.Compute;
import net.minecraft.network.RegistryFriendlyByteBuf;
import net.minecraft.network.codec.ByteBufCodecs;
import net.minecraft.network.codec.StreamCodec;
import net.minecraft.network.protocol.common.custom.CustomPacketPayload;
import net.minecraft.resources.ResourceLocation;

/** Server to client: a computer's power state changed ({@code Messages.STATE_*}). */
public record ComputerStatePayload(int computer, int state, String message) implements CustomPacketPayload {
    public static final int MAX_MESSAGE_BYTES = 4096;
    public static final Type<ComputerStatePayload> TYPE =
        new Type<>(ResourceLocation.fromNamespaceAndPath(Compute.MOD_ID, "state"));
    public static final StreamCodec<RegistryFriendlyByteBuf, ComputerStatePayload> CODEC = StreamCodec.composite(
        ByteBufCodecs.VAR_INT, ComputerStatePayload::computer,
        ByteBufCodecs.VAR_INT, ComputerStatePayload::state,
        ByteBufCodecs.stringUtf8(MAX_MESSAGE_BYTES), ComputerStatePayload::message,
        ComputerStatePayload::new);

    public ComputerStatePayload {
        message = truncate(message, MAX_MESSAGE_BYTES);
    }

    /**
     * Truncates {@code s} so its UTF-16 length and UTF-8 encoded byte length both stay
     * within {@code maxBytes} without splitting a surrogate pair.
     */
    public static String truncate(String s, int maxBytes) {
        if (s == null || s.isEmpty() || maxBytes <= 0) return "";
        if (s.length() <= maxBytes && utf8Bytes(s) <= maxBytes) return s;
        String suffix = maxBytes >= 3 ? "..." : "";
        int limit = maxBytes - suffix.length();
        int bytes = 0;
        int i = 0;
        int n = s.length();
        while (i < n) {
            char c = s.charAt(i);
            int charBytes;
            int step;
            if (c < 0x80) {
                charBytes = 1;
                step = 1;
            } else if (c < 0x800) {
                charBytes = 2;
                step = 1;
            } else if (Character.isHighSurrogate(c) && i + 1 < n && Character.isLowSurrogate(s.charAt(i + 1))) {
                charBytes = 4;
                step = 2;
            } else {
                charBytes = 3;
                step = 1;
            }
            if (bytes + charBytes > limit || i + step > limit) break;
            bytes += charBytes;
            i += step;
        }
        return s.substring(0, i) + suffix;
    }

    private static int utf8Bytes(String s) {
        int bytes = 0;
        for (int i = 0, n = s.length(); i < n; i++) {
            char c = s.charAt(i);
            if (c < 0x80) {
                bytes += 1;
            } else if (c < 0x800) {
                bytes += 2;
            } else if (Character.isHighSurrogate(c) && i + 1 < n && Character.isLowSurrogate(s.charAt(i + 1))) {
                bytes += 4;
                i++;
            } else {
                bytes += 3;
            }
        }
        return bytes;
    }

    @Override
    public Type<ComputerStatePayload> type() {
        return TYPE;
    }
}
