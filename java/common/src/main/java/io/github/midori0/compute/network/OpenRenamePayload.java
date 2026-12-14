package io.github.midori0.compute.network;

import io.github.midori0.compute.Compute;
import net.minecraft.core.BlockPos;
import net.minecraft.network.RegistryFriendlyByteBuf;
import net.minecraft.network.codec.ByteBufCodecs;
import net.minecraft.network.codec.StreamCodec;
import net.minecraft.network.protocol.common.custom.CustomPacketPayload;
import net.minecraft.resources.ResourceLocation;

/**
 * Server to client: open the box for renaming the device of the connector on face
 * {@code face} of the cable block at {@code pos}, showing its current name.
 */
public record OpenRenamePayload(BlockPos pos, int face, String name) implements CustomPacketPayload {
    public static final Type<OpenRenamePayload> TYPE =
        new Type<>(ResourceLocation.fromNamespaceAndPath(Compute.MOD_ID, "open_rename"));
    public static final StreamCodec<RegistryFriendlyByteBuf, OpenRenamePayload> CODEC = StreamCodec.composite(
        BlockPos.STREAM_CODEC, OpenRenamePayload::pos,
        ByteBufCodecs.VAR_INT, OpenRenamePayload::face,
        ByteBufCodecs.stringUtf8(RenameDevicePayload.MAX_LENGTH), OpenRenamePayload::name,
        OpenRenamePayload::new);

    @Override
    public Type<OpenRenamePayload> type() {
        return TYPE;
    }
}
