package io.github.midori0.compute.network;

import io.github.midori0.compute.Compute;
import net.minecraft.network.RegistryFriendlyByteBuf;
import net.minecraft.network.codec.ByteBufCodecs;
import net.minecraft.network.codec.StreamCodec;
import net.minecraft.network.protocol.common.custom.CustomPacketPayload;
import net.minecraft.resources.ResourceLocation;

/**
 * Client to server: the power button on the screen the player has open, asking for the
 * computer to be on or off. It says which rather than toggling, so a second click sent
 * before the first took effect does nothing.
 */
public record ComputerPowerPayload(int computer, boolean on) implements CustomPacketPayload {
    public static final Type<ComputerPowerPayload> TYPE =
        new Type<>(ResourceLocation.fromNamespaceAndPath(Compute.MOD_ID, "power"));
    public static final StreamCodec<RegistryFriendlyByteBuf, ComputerPowerPayload> CODEC = StreamCodec.composite(
        ByteBufCodecs.VAR_INT, ComputerPowerPayload::computer,
        ByteBufCodecs.BOOL, ComputerPowerPayload::on,
        ComputerPowerPayload::new);

    @Override
    public Type<ComputerPowerPayload> type() {
        return TYPE;
    }
}
