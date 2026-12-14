package io.github.midori0.compute.device;

import io.github.midori0.compute.ComputeCommon;
import net.minecraft.core.BlockPos;

/** The {@code energy_storage} device type: reading a block's stored energy. */
final class EnergyMethods {
    private EnergyMethods() {
    }

    static void register() {
        String t = DeviceTypes.ENERGY_STORAGE;
        DeviceCalls.add(t, "energy", c -> read(c).stored());
        DeviceCalls.add(t, "capacity", c -> read(c).capacity());
        DeviceCalls.add(t, "can_insert", c -> read(c).canInsert());
        DeviceCalls.add(t, "can_extract", c -> read(c).canExtract());
    }

    private static Energy read(DeviceCall c) throws DeviceException {
        Energy energy = ComputeCommon.platform().energy(c.level(), BlockPos.of(c.device().targetPos()),
            c.device().face().getOpposite());
        if (energy == null) throw DeviceException.device("'" + c.device().name() + "' stores no energy any more");
        return energy;
    }
}
