package io.github.midori0.compute.disc;

import com.mojang.serialization.Codec;
import com.mojang.serialization.codecs.RecordCodecBuilder;
import io.netty.buffer.ByteBuf;
import net.minecraft.network.codec.ByteBufCodecs;
import net.minecraft.network.codec.StreamCodec;

/**
 * On a data disc: the ID the world issued it, and the stamp of its last use (see
 * {@link DiscRegistry}).
 */
public record DiscData(int id, long stamp) {
    public static final Codec<DiscData> CODEC = RecordCodecBuilder.create(i -> i.group(
        Codec.INT.fieldOf("id").forGetter(DiscData::id),
        Codec.LONG.fieldOf("stamp").forGetter(DiscData::stamp)
    ).apply(i, DiscData::new));
    public static final StreamCodec<ByteBuf, DiscData> STREAM_CODEC = StreamCodec.composite(
        ByteBufCodecs.VAR_INT, DiscData::id,
        ByteBufCodecs.VAR_LONG, DiscData::stamp,
        DiscData::new);
}
