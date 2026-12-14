package io.github.midori0.compute.disc;

import io.github.midori0.compute.config.DiscSettings;
import io.github.midori0.compute.config.DriveSettings;
import net.minecraft.resources.ResourceLocation;

import java.util.Map;

/**
 * What the server shares with clients about discs and hard drives: the settings that
 * tooltips and the crafting preview need, and the ROM discs its data packs provide. The server sets it when
 * it loads its data, and clients when the server sends it (see {@code ServerDataPayload});
 * in singleplayer both are the same.
 */
public final class SharedDiscData {
    private static volatile DiscSettings settings = DiscSettings.DEFAULTS;
    private static volatile DriveSettings drives = DriveSettings.DEFAULTS;
    private static volatile Map<ResourceLocation, RomDiscInfo> romDiscs = Map.of();

    private SharedDiscData() {
    }

    public static DiscSettings settings() {
        return settings;
    }

    public static DriveSettings drives() {
        return drives;
    }

    public static Map<ResourceLocation, RomDiscInfo> romDiscs() {
        return romDiscs;
    }

    public static void set(DiscSettings settings, DriveSettings drives, Map<ResourceLocation, RomDiscInfo> romDiscs) {
        SharedDiscData.settings = settings;
        SharedDiscData.drives = drives;
        SharedDiscData.romDiscs = Map.copyOf(romDiscs);
    }
}
