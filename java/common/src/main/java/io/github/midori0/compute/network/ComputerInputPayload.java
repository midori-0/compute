package io.github.midori0.compute.network;

import io.github.midori0.compute.Compute;
import net.minecraft.network.RegistryFriendlyByteBuf;
import net.minecraft.network.codec.ByteBufCodecs;
import net.minecraft.network.codec.StreamCodec;
import net.minecraft.network.protocol.common.custom.CustomPacketPayload;
import net.minecraft.resources.ResourceLocation;

/**
 * Client to server: an input event for the computer whose screen the player has open, as an
 * encoded value {@code [name, *args]} (see {@code Messages}). The server checks it before
 * passing it to the VM.
 */
public record ComputerInputPayload(int computer, byte[] event) implements CustomPacketPayload {
    public static final Type<ComputerInputPayload> TYPE =
        new Type<>(ResourceLocation.fromNamespaceAndPath(Compute.MOD_ID, "input"));
    /** Largest event accepted, enough for a long paste. */
    public static final int MAX_SIZE = 16 * 1024;
    public static final StreamCodec<RegistryFriendlyByteBuf, ComputerInputPayload> CODEC = StreamCodec.composite(
        ByteBufCodecs.VAR_INT, ComputerInputPayload::computer,
        ByteBufCodecs.byteArray(MAX_SIZE), ComputerInputPayload::event,
        ComputerInputPayload::new);

    @Override
    public Type<ComputerInputPayload> type() {
        return TYPE;
    }
}
