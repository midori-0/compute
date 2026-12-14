package io.github.midori0.compute.link;

import com.mojang.serialization.Codec;
import com.mojang.serialization.codecs.RecordCodecBuilder;
import io.github.midori0.compute.disc.DiscData;
import io.netty.buffer.ByteBuf;
import net.minecraft.network.codec.ByteBufCodecs;
import net.minecraft.network.codec.StreamCodec;

import java.util.Optional;

/**
 * What a Link Card item carries: its ID and the stamp of its last use, which
 * follow the disc rules, and the computer it is linked to, with that computer's label as
 * the server last saw it, for the tooltip. A card that has never been linked has none.
 *
 * @param computer the linked computer's ID, or {@link #UNLINKED}
 */
public record LinkCard(int id, long stamp, int computer, Optional<String> label) {
    public static final int UNLINKED = -1;

    public static final Codec<LinkCard> CODEC = RecordCodecBuilder.create(i -> i.group(
        Codec.INT.fieldOf("id").forGetter(LinkCard::id),
        Codec.LONG.fieldOf("stamp").forGetter(LinkCard::stamp),
        Codec.INT.optionalFieldOf("computer", UNLINKED).forGetter(LinkCard::computer),
        // As the computer item's label: the VM bounds labels in characters, not UTF-16 units.
        Codec.STRING.optionalFieldOf("label").forGetter(LinkCard::label)
    ).apply(i, LinkCard::new));

    public static final StreamCodec<ByteBuf, LinkCard> STREAM_CODEC = StreamCodec.composite(
        ByteBufCodecs.VAR_INT, LinkCard::id,
        ByteBufCodecs.VAR_LONG, LinkCard::stamp,
        ByteBufCodecs.VAR_INT, LinkCard::computer,
        ByteBufCodecs.optional(ByteBufCodecs.stringUtf8(64)), LinkCard::label,
        LinkCard::new);

    public boolean linked() {
        return computer >= 0;
    }

    /** The card's identity, as the ID rules see it. */
    public DiscData identity() {
        return new DiscData(id, stamp);
    }
}
