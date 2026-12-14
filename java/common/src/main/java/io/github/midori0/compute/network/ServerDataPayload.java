package io.github.midori0.compute.network;

import io.github.midori0.compute.Compute;
import io.github.midori0.compute.config.DiscSettings;
import io.github.midori0.compute.config.DriveSettings;
import io.github.midori0.compute.config.MonitorSettings;
import io.github.midori0.compute.disc.RomDiscInfo;
import net.minecraft.network.RegistryFriendlyByteBuf;
import net.minecraft.network.codec.ByteBufCodecs;
import net.minecraft.network.codec.StreamCodec;
import net.minecraft.network.protocol.common.custom.CustomPacketPayload;
import net.minecraft.resources.ResourceLocation;

import java.util.List;

/**
 * Server to client, on joining and after {@code /reload}: the disc and hard drive settings
 * that tooltips and the crafting preview use, the server's ROM discs, and how far away
 * monitors' pictures show.
 */
public record ServerDataPayload(long baseCapacity, long capacityPerRedstone, long maxCapacity,
                                long driveMaxCapacity, List<RomDiscInfo> romDiscs, int monitorViewDistance)
    implements CustomPacketPayload {
    public static final Type<ServerDataPayload> TYPE =
        new Type<>(ResourceLocation.fromNamespaceAndPath(Compute.MOD_ID, "server_data"));
    /** Most ROM discs sent; more than any sensible set of data packs has. */
    public static final int MAX_ROM_DISCS = 4096;
    public static final StreamCodec<RegistryFriendlyByteBuf, ServerDataPayload> CODEC = StreamCodec.composite(
        ByteBufCodecs.VAR_LONG, ServerDataPayload::baseCapacity,
        ByteBufCodecs.VAR_LONG, ServerDataPayload::capacityPerRedstone,
        ByteBufCodecs.VAR_LONG, ServerDataPayload::maxCapacity,
        ByteBufCodecs.VAR_LONG, ServerDataPayload::driveMaxCapacity,
        RomDiscInfo.STREAM_CODEC.apply(ByteBufCodecs.list(MAX_ROM_DISCS)), ServerDataPayload::romDiscs,
        ByteBufCodecs.VAR_INT, ServerDataPayload::monitorViewDistance,
        ServerDataPayload::new);

    public static ServerDataPayload of(DiscSettings settings, DriveSettings drives, List<RomDiscInfo> romDiscs,
                                       MonitorSettings monitors) {
        return new ServerDataPayload(settings.baseCapacity(), settings.capacityPerRedstone(), settings.maxCapacity(),
            drives.maxCapacity(), romDiscs.size() > MAX_ROM_DISCS ? romDiscs.subList(0, MAX_ROM_DISCS) : romDiscs,
            monitors.viewDistance());
    }

    @Override
    public Type<ServerDataPayload> type() {
        return TYPE;
    }
}
