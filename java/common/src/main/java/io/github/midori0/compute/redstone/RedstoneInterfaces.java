package io.github.midori0.compute.redstone;

import io.github.midori0.compute.ComputeCommon;
import io.github.midori0.compute.cable.CableNetworks;
import io.github.midori0.compute.cable.Connector;
import io.github.midori0.compute.cable.LevelCables;
import io.github.midori0.compute.computer.ServerComputers;
import io.github.midori0.compute.device.DeviceEvents;
import io.github.midori0.compute.device.DeviceTypes;
import net.minecraft.core.BlockPos;
import net.minecraft.server.level.ServerLevel;

/** What Redstone Interfaces do across a network: their events, and turning their outputs off. Server thread. */
public final class RedstoneInterfaces {
    private RedstoneInterfaces() {
    }

    /** Tells the running computers on every network the interface at {@code pos} is on that an input changed. */
    static void inputChanged(ServerLevel level, BlockPos pos, Side side, int signal) {
        LevelCables cables = LevelCables.of(level);
        for (Connector c : cables.devicesAt(pos)) {
            if (!c.types().contains(DeviceTypes.REDSTONE_INTERFACE)) continue;
            CableNetworks.Network network = cables.networkOf(c);
            if (network != null) DeviceEvents.send(level, network, c, "redstone", side.id(), (long) signal);
        }
    }

    /**
     * The computer at {@code pos} stopped: if no other program runs on its network, the
     * network's interfaces turn their outputs off.
     */
    public static void computerStopped(ServerLevel level, BlockPos pos) {
        CableNetworks.Network network = LevelCables.of(level).networkOf(pos);
        ServerComputers computers = ComputeCommon.computers();
        if (network == null || computers == null) return;
        for (long computer : network.computers()) {
            if (computers.isRunningAt(level, BlockPos.of(computer))) return;
        }
        clear(level, network);
    }

    /** Turns off the outputs of every interface on {@code network}. */
    public static void clear(ServerLevel level, CableNetworks.Network network) {
        for (Connector c : network.devices()) {
            if (!c.types().contains(DeviceTypes.REDSTONE_INTERFACE)) continue;
            BlockPos pos = BlockPos.of(c.targetPos());
            if (level.isLoaded(pos) && level.getBlockEntity(pos) instanceof RedstoneInterfaceBlockEntity be) be.clearOutputs();
        }
    }
}
