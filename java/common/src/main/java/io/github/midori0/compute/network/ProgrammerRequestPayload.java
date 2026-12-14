package io.github.midori0.compute.network;

import io.github.midori0.compute.Compute;
import io.github.midori0.compute.programmer.ProgrammerProtocol;
import net.minecraft.network.RegistryFriendlyByteBuf;
import net.minecraft.network.codec.ByteBufCodecs;
import net.minecraft.network.codec.StreamCodec;
import net.minecraft.network.protocol.common.custom.CustomPacketPayload;
import net.minecraft.resources.ResourceLocation;

/**
 * Client to server: one part of a Handheld Programmer file request (see
 * {@link ProgrammerProtocol}). The server treats everything in it as untrusted.
 */
public record ProgrammerRequestPayload(int session, int request, int part, boolean last, byte[] chunk)
    implements CustomPacketPayload {
    public static final Type<ProgrammerRequestPayload> TYPE =
        new Type<>(ResourceLocation.fromNamespaceAndPath(Compute.MOD_ID, "programmer_request"));
    public static final StreamCodec<RegistryFriendlyByteBuf, ProgrammerRequestPayload> CODEC = StreamCodec.composite(
        ByteBufCodecs.VAR_INT, ProgrammerRequestPayload::session,
        ByteBufCodecs.VAR_INT, ProgrammerRequestPayload::request,
        ByteBufCodecs.VAR_INT, ProgrammerRequestPayload::part,
        ByteBufCodecs.BOOL, ProgrammerRequestPayload::last,
        ByteBufCodecs.byteArray(ProgrammerProtocol.CHUNK), ProgrammerRequestPayload::chunk,
        ProgrammerRequestPayload::new);

    @Override
    public Type<ProgrammerRequestPayload> type() {
        return TYPE;
    }
}
