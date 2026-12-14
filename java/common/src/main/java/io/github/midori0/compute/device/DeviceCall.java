package io.github.midori0.compute.device;

import io.github.midori0.compute.cable.CableNetworks;
import io.github.midori0.compute.cable.Connector;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.state.BlockState;

import java.util.List;

/**
 * One call to a device method, being run on the server thread: the device, the network
 * the calling computer is on, and the arguments after the device's name.
 */
public record DeviceCall(ServerLevel level, CableNetworks.Network network, Connector device, List<Object> args) {
    /** The device's block. */
    public BlockPos pos() {
        return BlockPos.of(device.targetPos());
    }

    /** The face of the device's block that its connector touches. */
    public Direction side() {
        return device.face().getOpposite();
    }

    public BlockEntity blockEntity() {
        return level.getBlockEntity(pos());
    }

    /**
     * The device's block entity as a {@code type}, or a DeviceError saying it is no longer
     * {@code what} (such as "a jukebox"): the block changed since the network last looked.
     */
    public <T> T blockEntity(Class<T> type, String what) throws DeviceException {
        BlockEntity be = blockEntity();
        if (type.isInstance(be)) return type.cast(be);
        throw DeviceException.device("'" + device.name() + "' is no longer " + what);
    }

    /** The device's block state. */
    public BlockState state() {
        return level.getBlockState(pos());
    }

    public boolean bool(int i) throws DeviceException {
        if (arg(i) instanceof Boolean b) return b;
        throw new DeviceException("TypeError", "argument " + (i + 1) + " must be a bool");
    }

    public Object arg(int i) throws DeviceException {
        if (i >= args.size()) throw new DeviceException("TypeError", "missing argument " + (i + 1));
        return args.get(i);
    }

    public long integer(int i) throws DeviceException {
        if (arg(i) instanceof Long n) return n;
        throw new DeviceException("TypeError", "argument " + (i + 1) + " must be an int");
    }

    /** An int argument, or null if it is None. */
    public Long optionalInteger(int i) throws DeviceException {
        return arg(i) == null ? null : integer(i);
    }

    public String string(int i) throws DeviceException {
        if (arg(i) instanceof String s) return s;
        throw new DeviceException("TypeError", "argument " + (i + 1) + " must be a str");
    }

    /** A str argument, or null if it is None. */
    public String optionalString(int i) throws DeviceException {
        return arg(i) == null ? null : string(i);
    }
}
