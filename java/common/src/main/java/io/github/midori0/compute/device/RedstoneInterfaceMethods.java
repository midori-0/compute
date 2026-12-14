package io.github.midori0.compute.device;

import io.github.midori0.compute.redstone.RedstoneInterfaceBlockEntity;
import io.github.midori0.compute.redstone.RedstonePorts;
import io.github.midori0.compute.redstone.Side;

/** The {@code redstone_interface} device type: a Redstone Interface's six sides. */
final class RedstoneInterfaceMethods {
    private RedstoneInterfaceMethods() {
    }

    static void register() {
        String t = DeviceTypes.REDSTONE_INTERFACE;
        DeviceCalls.add(t, "input", c -> {
            RedstoneInterfaceBlockEntity be = block(c);
            return (long) RedstonePorts.input(c.level(), c.pos(), Side.of(c.string(0)).direction(be.facing()));
        });
        DeviceCalls.add(t, "output", c -> {
            RedstoneInterfaceBlockEntity be = block(c);
            return (long) be.redstone().output(Side.of(c.string(0)).direction(be.facing()));
        });
        DeviceCalls.add(t, "set_output", c -> {
            block(c).setOutput(Side.of(c.string(0)), RedstonePorts.level(c.arg(1)));
            return null;
        });
    }

    private static RedstoneInterfaceBlockEntity block(DeviceCall c) throws DeviceException {
        return c.blockEntity(RedstoneInterfaceBlockEntity.class, "a Redstone Interface");
    }
}
