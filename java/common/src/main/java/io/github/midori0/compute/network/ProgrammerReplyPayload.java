package io.github.midori0.compute.network;

import io.github.midori0.compute.Compute;
import io.github.midori0.compute.programmer.ProgrammerProtocol;
import net.minecraft.network.RegistryFriendlyByteBuf;
import net.minecraft.network.codec.ByteBufCodecs;
import net.minecraft.network.codec.StreamCodec;
import net.minecraft.network.protocol.common.custom.CustomPacketPayload;
import net.minecraft.resources.ResourceLocation;

/** Server to client: one part of the answer to a Handheld Programmer file request. */
public record ProgrammerReplyPayload(int session, int request, int part, boolean last, byte[] chunk)
    implements CustomPacketPayload {
    public static final Type<ProgrammerReplyPayload> TYPE =
        new Type<>(ResourceLocation.fromNamespaceAndPath(Compute.MOD_ID, "programmer_reply"));
    public static final StreamCodec<RegistryFriendlyByteBuf, ProgrammerReplyPayload> CODEC = StreamCodec.composite(
        ByteBufCodecs.VAR_INT, ProgrammerReplyPayload::session,
        ByteBufCodecs.VAR_INT, ProgrammerReplyPayload::request,
        ByteBufCodecs.VAR_INT, ProgrammerReplyPayload::part,
        ByteBufCodecs.BOOL, ProgrammerReplyPayload::last,
        ByteBufCodecs.byteArray(ProgrammerProtocol.CHUNK), ProgrammerReplyPayload::chunk,
        ProgrammerReplyPayload::new);

    @Override
    public Type<ProgrammerReplyPayload> type() {
        return TYPE;
    }
}
