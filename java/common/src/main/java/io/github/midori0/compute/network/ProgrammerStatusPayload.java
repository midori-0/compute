package io.github.midori0.compute.network;

import io.github.midori0.compute.Compute;
import net.minecraft.network.RegistryFriendlyByteBuf;
import net.minecraft.network.codec.ByteBufCodecs;
import net.minecraft.network.codec.StreamCodec;
import net.minecraft.network.protocol.common.custom.CustomPacketPayload;
import net.minecraft.resources.ResourceLocation;

/**
 * Server to client: how the computer a Link Card opened is doing, for the editor's status
 * bar and its Run and Stop buttons. Sent when it changes.
 *
 * @param session     the editor session it is about
 * @param state       what the computer is doing, such as "Computer 12 is at the terminal"
 * @param unreachable why Run and Stop can't reach the computer, or empty if they can
 * @param linkRemoved set when the card's link was removed: {@code state} then says so, and
 *                    the editor is read-only until the card is taken out
 */
public record ProgrammerStatusPayload(int session, String state, String unreachable, boolean linkRemoved)
    implements CustomPacketPayload {
    /** The longest text, in UTF-16 units; a program's name can make the state long. */
    public static final int MAX_TEXT = 512;

    /** {@code text} cut to what the payload carries. */
    public static String fit(String text) {
        return text.length() <= MAX_TEXT ? text : text.substring(0, MAX_TEXT - 1) + "…";
    }

    public static final Type<ProgrammerStatusPayload> TYPE =
        new Type<>(ResourceLocation.fromNamespaceAndPath(Compute.MOD_ID, "programmer_status"));
    public static final StreamCodec<RegistryFriendlyByteBuf, ProgrammerStatusPayload> CODEC = StreamCodec.composite(
        ByteBufCodecs.VAR_INT, ProgrammerStatusPayload::session,
        ByteBufCodecs.stringUtf8(MAX_TEXT), ProgrammerStatusPayload::state,
        ByteBufCodecs.stringUtf8(MAX_TEXT), ProgrammerStatusPayload::unreachable,
        ByteBufCodecs.BOOL, ProgrammerStatusPayload::linkRemoved,
        ProgrammerStatusPayload::new);

    @Override
    public Type<ProgrammerStatusPayload> type() {
        return TYPE;
    }
}
