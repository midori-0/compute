package io.github.midori0.compute.network;

import io.github.midori0.compute.Compute;
import net.minecraft.core.BlockPos;
import net.minecraft.network.RegistryFriendlyByteBuf;
import net.minecraft.network.codec.ByteBufCodecs;
import net.minecraft.network.codec.StreamCodec;
import net.minecraft.network.protocol.common.custom.CustomPacketPayload;
import net.minecraft.resources.ResourceLocation;

/**
 * Client to server: the name a player typed for the device of the connector on face
 * {@code face} (a {@code Direction} index) of the cable block at {@code pos}. The server
 * checks that the player can reach the block, and the name, before using it.
 */
public record RenameDevicePayload(BlockPos pos, int face, String name) implements CustomPacketPayload {
    public static final Type<RenameDevicePayload> TYPE =
        new Type<>(ResourceLocation.fromNamespaceAndPath(Compute.MOD_ID, "rename_device"));
    /** Longer than any name allowed, so that the server, not the codec, rejects long names. */
    public static final int MAX_LENGTH = 256;
    public static final StreamCodec<RegistryFriendlyByteBuf, RenameDevicePayload> CODEC = StreamCodec.composite(
        BlockPos.STREAM_CODEC, RenameDevicePayload::pos,
        ByteBufCodecs.VAR_INT, RenameDevicePayload::face,
        ByteBufCodecs.stringUtf8(MAX_LENGTH), RenameDevicePayload::name,
        RenameDevicePayload::new);

    @Override
    public Type<RenameDevicePayload> type() {
        return TYPE;
    }
}
