package io.github.midori0.compute.device;

import io.github.midori0.compute.ComputeCommon;
import io.github.midori0.compute.cable.Connector;
import net.minecraft.core.BlockPos;
import net.minecraft.server.level.ServerLevel;

import java.util.List;

/** The {@code fluid_tank} device type: reading tanks, and moving fluid between them. */
final class FluidMethods {
    private FluidMethods() {
    }

    static void register() {
        String t = DeviceTypes.FLUID_TANK;
        DeviceCalls.add(t, "size", c -> (long) open(c.level(), c.device()).tanks());
        DeviceCalls.add(t, "get", c -> {
            FluidAccess tanks = open(c.level(), c.device());
            long i = c.integer(0);
            int size = tanks.tanks();
            if (i < 0) i += size;
            if (i < 0 || i >= size) {
                throw new DeviceException("IndexError", "tank " + c.integer(0) + " is out of range, as '" + c.device().name()
                    + "' has " + size);
            }
            FluidAccess.Tank tank = tanks.tank((int) i);
            return tank.fluid() == null ? null : List.of(tank.fluid(), tank.amount(), tank.capacity());
        });
        DeviceCalls.add(t, "move", c -> {
            FluidAccess from = open(c.level(), c.device());
            String toName = c.string(0);
            Connector target = c.network().device(toName);
            if (target == null) throw DeviceException.device("no device named '" + toName + "' on this network");
            if (!target.types().contains(DeviceTypes.FLUID_TANK)) throw DeviceException.device("'" + toName + "' has no tanks");
            Long amount = c.optionalInteger(1);
            if (amount != null && amount < 0) throw new DeviceException("ValueError", "amount must not be negative");
            return from.moveTo(open(c.level(), target), c.optionalString(2), amount == null ? Long.MAX_VALUE : amount);
        });
    }

    private static FluidAccess open(ServerLevel level, Connector device) throws DeviceException {
        DeviceCalls.checkLoaded(level, device);
        FluidAccess tanks = ComputeCommon.platform().fluids(level, BlockPos.of(device.targetPos()), device.face().getOpposite());
        if (tanks == null) throw DeviceException.device("'" + device.name() + "' has no tanks any more");
        return tanks;
    }
}
