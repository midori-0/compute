package io.github.midori0.compute.network;

import io.github.midori0.compute.Compute;
import io.github.midori0.compute.bridge.Messages;
import net.minecraft.network.RegistryFriendlyByteBuf;
import net.minecraft.network.codec.ByteBufCodecs;
import net.minecraft.network.codec.StreamCodec;
import net.minecraft.network.protocol.common.custom.CustomPacketPayload;
import net.minecraft.resources.ResourceLocation;

/**
 * Server to client: changes to a monitor wall's picture, exactly as the VM encoded them (see
 * {@code compute-protocol}'s {@code msg::screen}), for a player looking at it. {@code wall}
 * is the ID the server gave the wall, which its origin's block entity carries. Forwarded
 * from the bridge thread, never the tick thread.
 */
public record MonitorUpdatePayload(int wall, byte[] data) implements CustomPacketPayload {
    public static final Type<MonitorUpdatePayload> TYPE =
        new Type<>(ResourceLocation.fromNamespaceAndPath(Compute.MOD_ID, "monitor"));
    public static final StreamCodec<RegistryFriendlyByteBuf, MonitorUpdatePayload> CODEC = StreamCodec.composite(
        ByteBufCodecs.VAR_INT, MonitorUpdatePayload::wall,
        ByteBufCodecs.byteArray(Messages.MAX_SCREEN_UPDATE), MonitorUpdatePayload::data,
        MonitorUpdatePayload::new);

    @Override
    public Type<MonitorUpdatePayload> type() {
        return TYPE;
    }
}
