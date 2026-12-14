package io.github.midori0.compute.device;

import io.github.midori0.compute.ComputeCommon;
import io.github.midori0.compute.bridge.Values;
import io.github.midori0.compute.cable.CableNetworks;
import io.github.midori0.compute.cable.Connector;
import io.github.midori0.compute.computer.ServerComputers;
import net.minecraft.core.BlockPos;
import net.minecraft.server.level.ServerLevel;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;

/**
 * Events about devices, which go to every running computer on the device's
 * network. Each is sent as {@code [name, [device, types, block], ...]}. Server thread.
 */
public final class DeviceEvents {
    private DeviceEvents() {
    }

    /** Sends event {@code name} about {@code device}, with {@code extra} after the device. */
    public static void send(ServerLevel level, CableNetworks.Network network, Connector device, String name,
                            Object... extra) {
        ServerComputers computers = ComputeCommon.computers();
        if (computers == null || !network.hasComputer()) return;
        List<Object> event = new ArrayList<>(2 + extra.length);
        event.add(name);
        event.add(List.of(device.name(), device.types(), device.block()));
        event.addAll(Arrays.asList(extra));
        byte[] encoded = Values.encode(event);
        int count = network.devices().size();
        for (long pos : network.computers()) computers.sendEvent(level, BlockPos.of(pos), count, encoded);
    }
}
