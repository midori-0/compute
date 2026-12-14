package io.github.midori0.compute.parts;

import com.mojang.serialization.Codec;
import com.mojang.serialization.codecs.RecordCodecBuilder;
import io.netty.buffer.ByteBuf;
import net.minecraft.network.codec.ByteBufCodecs;
import net.minecraft.network.codec.StreamCodec;

/**
 * On a hard drive: how many data discs went into it and how many redstone upgrades those
 * discs had between them. Its capacity comes from these and the config
 * ({@link io.github.midori0.compute.config.DriveSettings}).
 */
public record DriveSize(int discs, int upgrades) {
    public static final DriveSize EMPTY = new DriveSize(0, 0);
    public static final Codec<DriveSize> CODEC = RecordCodecBuilder.create(i -> i.group(
        Codec.intRange(0, Integer.MAX_VALUE).fieldOf("discs").forGetter(DriveSize::discs),
        Codec.intRange(0, Integer.MAX_VALUE).fieldOf("upgrades").forGetter(DriveSize::upgrades)
    ).apply(i, DriveSize::new));
    public static final StreamCodec<ByteBuf, DriveSize> STREAM_CODEC = StreamCodec.composite(
        ByteBufCodecs.VAR_INT, DriveSize::discs,
        ByteBufCodecs.VAR_INT, DriveSize::upgrades,
        DriveSize::new);
}
