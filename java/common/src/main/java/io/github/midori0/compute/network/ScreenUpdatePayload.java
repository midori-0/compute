package io.github.midori0.compute.network;

import io.github.midori0.compute.Compute;
import io.github.midori0.compute.bridge.Messages;
import net.minecraft.network.RegistryFriendlyByteBuf;
import net.minecraft.network.codec.ByteBufCodecs;
import net.minecraft.network.codec.StreamCodec;
import net.minecraft.network.protocol.common.custom.CustomPacketPayload;
import net.minecraft.resources.ResourceLocation;

/**
 * Server to client: changes to a computer's screen, exactly as the VM encoded them (see
 * {@code compute-protocol}'s {@code msg::screen}). The server forwards these without
 * decoding them, from the bridge thread, never the tick thread.
 */
public record ScreenUpdatePayload(int computer, byte[] data) implements CustomPacketPayload {
    public static final Type<ScreenUpdatePayload> TYPE =
        new Type<>(ResourceLocation.fromNamespaceAndPath(Compute.MOD_ID, "screen"));
    /** Largest update accepted: the largest the VM sends. */
    public static final int MAX_SIZE = Messages.MAX_SCREEN_UPDATE;
    public static final StreamCodec<RegistryFriendlyByteBuf, ScreenUpdatePayload> CODEC = StreamCodec.composite(
        ByteBufCodecs.VAR_INT, ScreenUpdatePayload::computer,
        ByteBufCodecs.byteArray(MAX_SIZE), ScreenUpdatePayload::data,
        ScreenUpdatePayload::new);

    @Override
    public Type<ScreenUpdatePayload> type() {
        return TYPE;
    }
}
