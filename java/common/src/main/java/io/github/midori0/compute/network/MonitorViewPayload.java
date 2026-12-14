package io.github.midori0.compute.network;

import io.github.midori0.compute.Compute;
import net.minecraft.network.RegistryFriendlyByteBuf;
import net.minecraft.network.codec.ByteBufCodecs;
import net.minecraft.network.codec.StreamCodec;
import net.minecraft.network.protocol.common.custom.CustomPacketPayload;
import net.minecraft.resources.ResourceLocation;

import java.util.List;

/**
 * Client to server: the monitor walls the player has in view and near enough to see, by
 * their IDs, sent when that changes. The server checks each.
 */
public record MonitorViewPayload(List<Integer> walls) implements CustomPacketPayload {
    public static final Type<MonitorViewPayload> TYPE =
        new Type<>(ResourceLocation.fromNamespaceAndPath(Compute.MOD_ID, "monitor_view"));
    /** The most walls one report may name. */
    public static final int MAX_WALLS = 64;
    public static final StreamCodec<RegistryFriendlyByteBuf, MonitorViewPayload> CODEC = StreamCodec.composite(
        ByteBufCodecs.VAR_INT.apply(ByteBufCodecs.list(MAX_WALLS)), MonitorViewPayload::walls,
        MonitorViewPayload::new);

    @Override
    public Type<MonitorViewPayload> type() {
        return TYPE;
    }
}
