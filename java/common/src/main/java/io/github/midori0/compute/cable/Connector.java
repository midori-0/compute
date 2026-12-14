package io.github.midori0.compute.cable;

import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;

import java.util.List;

/**
 * One connector: a plate on face {@link #face} of the cable block at {@link #cable},
 * attaching the block in front of it to the cable's network.
 *
 * <p>The cable's block entity owns it and saves {@link #enabled}, {@link #name} and
 * {@link #customName}. {@link LevelCables} fills in what it faces, and
 * {@link CableNetworks} gives it its name on the network.
 */
public final class Connector {
    /** What a connector faces. */
    public enum Target {
        /** Nothing a network can use: air, a plain block, or a block in an unloaded chunk. */
        NOTHING,
        /** A device: a block with at least one device type. */
        DEVICE,
        /** A computer, which joins the network to use its devices. */
        COMPUTER
    }

    /** The cable block's position, as {@link BlockPos#asLong}. */
    final long cable;
    final Direction face;
    /** A connector that is off attaches nothing. New ones are on. */
    boolean enabled = true;
    /** Its device's name; null until it first faces a device. */
    String name;
    /** Whether a player chose {@link #name}; otherwise it is automatic. */
    boolean customName;

    /** What it faced when last looked at. */
    Target target = Target.NOTHING;
    /** The device's types, when it faces a device. */
    List<String> types = List.of();
    /**
     * The ID path of the plain form of the block it faces, which automatic names are made
     * from (see {@link io.github.midori0.compute.device.DeviceTypes#baseForm}).
     */
    String blockPath = "";
    /** The full ID of the block it faces, such as {@code minecraft:chest}, which programs see. */
    String block = "";

    /** How {@link CableNetworks} has it registered now. */
    Target registered = Target.NOTHING;
    /** When it last joined a network as a device: older devices keep their names. */
    long joined;

    Connector(long cable, Direction face) {
        this.cable = cable;
        this.face = face;
    }

    /** The position of the block it faces. */
    public long targetPos() {
        return BlockPos.offset(cable, face);
    }

    public BlockPos cablePos() {
        return BlockPos.of(cable);
    }

    public Direction face() {
        return face;
    }

    public boolean enabled() {
        return enabled;
    }

    public String name() {
        return name;
    }

    public List<String> types() {
        return types;
    }

    /** The full ID of the block it faces, such as {@code minecraft:chest}. */
    public String block() {
        return block;
    }

    public Target target() {
        return target;
    }

    /** Whether it is attached to its network as a device now. */
    public boolean isDevice() {
        return registered == Target.DEVICE;
    }
}
