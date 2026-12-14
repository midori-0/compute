package io.github.midori0.compute.disc;

import io.netty.buffer.ByteBuf;
import net.minecraft.network.codec.ByteBufCodecs;
import net.minecraft.network.codec.StreamCodec;
import net.minecraft.resources.ResourceLocation;

import java.util.Optional;

/**
 * What clients know of a ROM disc from a data pack: its ID, label and look.
 *
 * @param look the music disc whose look it has, or empty for the ROM disc texture
 */
public record RomDiscInfo(ResourceLocation id, String label, Optional<ResourceLocation> look) {
    public static final StreamCodec<ByteBuf, RomDiscInfo> STREAM_CODEC = StreamCodec.composite(
        ResourceLocation.STREAM_CODEC, RomDiscInfo::id,
        ByteBufCodecs.stringUtf8(DataDiscItem.MAX_LABEL), RomDiscInfo::label,
        ByteBufCodecs.optional(ResourceLocation.STREAM_CODEC), RomDiscInfo::look,
        RomDiscInfo::new);
}
