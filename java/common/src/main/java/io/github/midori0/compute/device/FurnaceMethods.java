package io.github.midori0.compute.device;

import net.minecraft.nbt.CompoundTag;
import net.minecraft.world.level.block.entity.AbstractFurnaceBlockEntity;

/**
 * The {@code furnace} device type: furnaces, blast furnaces and smokers. Their
 * {@code input}, {@code fuel} and {@code output} slot views are in {@link SlotViews}.
 */
final class FurnaceMethods {
    private FurnaceMethods() {
    }

    static void register() {
        String t = DeviceTypes.FURNACE;
        DeviceCalls.add(t, "progress", c -> {
            CompoundTag s = state(c);
            int total = s.getShort("CookTimeTotal");
            return total <= 0 ? 0.0 : Math.min(1.0, s.getShort("CookTime") / (double) total);
        });
        DeviceCalls.add(t, "fuel_time", c -> state(c).getShort("BurnTime") / 20.0);
        DeviceCalls.add(t, "burning", c -> state(c).getShort("BurnTime") > 0);
    }

    /**
     * The furnace's saved state. Its timers are only visible to Minecraft's own classes; the
     * saved form is public on both loaders and holds them all.
     */
    private static CompoundTag state(DeviceCall call) throws DeviceException {
        if (!(call.blockEntity() instanceof AbstractFurnaceBlockEntity furnace)) {
            throw DeviceException.device("'" + call.device().name() + "' is no longer a furnace");
        }
        return furnace.saveCustomOnly(call.level().registryAccess());
    }
}
