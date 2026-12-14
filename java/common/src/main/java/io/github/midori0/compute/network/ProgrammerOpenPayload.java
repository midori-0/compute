package io.github.midori0.compute.network;

import io.github.midori0.compute.Compute;
import net.minecraft.network.RegistryFriendlyByteBuf;
import net.minecraft.network.codec.ByteBufCodecs;
import net.minecraft.network.codec.StreamCodec;
import net.minecraft.network.protocol.common.custom.CustomPacketPayload;
import net.minecraft.resources.ResourceLocation;

/**
 * Server to client: open the Handheld Programmer's editor on the disc in it.
 *
 * @param session  names the session in the player's file requests
 * @param title    the disc's label, or what to call it without one
 * @param discKey  identifies the disc, so the client can remember its open tabs
 * @param capacity the disc's capacity in bytes
 * @param computer the ID of the computer whose files a Link Card opened, or -1 for a disc
 */
public record ProgrammerOpenPayload(int session, String title, String discKey, boolean readOnly, long capacity,
                                    int computer)
    implements CustomPacketPayload {
    /** The longest title, in UTF-16 units: "Computer 12 · " and a label of 32 characters fit. */
    public static final int MAX_TITLE = 128;

    /** {@code title} cut to what the payload carries. */
    public static String fit(String title) {
        return title.length() <= MAX_TITLE ? title : title.substring(0, MAX_TITLE - 1) + "…";
    }

    public static final Type<ProgrammerOpenPayload> TYPE =
        new Type<>(ResourceLocation.fromNamespaceAndPath(Compute.MOD_ID, "programmer_open"));
    public static final StreamCodec<RegistryFriendlyByteBuf, ProgrammerOpenPayload> CODEC = StreamCodec.composite(
        ByteBufCodecs.VAR_INT, ProgrammerOpenPayload::session,
        ByteBufCodecs.stringUtf8(MAX_TITLE), ProgrammerOpenPayload::title,
        ByteBufCodecs.stringUtf8(256), ProgrammerOpenPayload::discKey,
        ByteBufCodecs.BOOL, ProgrammerOpenPayload::readOnly,
        ByteBufCodecs.VAR_LONG, ProgrammerOpenPayload::capacity,
        ByteBufCodecs.VAR_INT, ProgrammerOpenPayload::computer,
        ProgrammerOpenPayload::new);

    @Override
    public Type<ProgrammerOpenPayload> type() {
        return TYPE;
    }
}
