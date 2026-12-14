package io.github.midori0.compute.redstone;

import io.github.midori0.compute.device.DeviceException;
import net.minecraft.core.Direction;

import java.util.Locale;

/**
 * A block's six sides as programs name them, relative to the way the block faces: its
 * front, and its left and right as seen from the block looking out of its front.
 */
public enum Side {
    FRONT, BACK, LEFT, RIGHT, TOP, BOTTOM;

    private static final Side[] VALUES = values();

    /** The name programs use, such as {@code "left"}. */
    public String id() {
        return name().toLowerCase(Locale.ROOT);
    }

    /** The side called {@code name}. */
    public static Side of(String name) throws DeviceException {
        for (Side s : VALUES) {
            if (s.id().equals(name)) return s;
        }
        throw new DeviceException("ValueError", "a side is front, back, left, right, top or bottom, not '" + name + "'");
    }

    /** The world direction of this side of a block whose front faces {@code facing}. */
    public Direction direction(Direction facing) {
        return switch (this) {
            case FRONT -> facing;
            case BACK -> facing.getOpposite();
            case LEFT -> facing.getCounterClockWise();
            case RIGHT -> facing.getClockWise();
            case TOP -> Direction.UP;
            case BOTTOM -> Direction.DOWN;
        };
    }

    /** The side of a block whose front faces {@code facing} that looks toward {@code direction}. */
    public static Side of(Direction direction, Direction facing) {
        for (Side s : VALUES) {
            if (s.direction(facing) == direction) return s;
        }
        throw new IllegalArgumentException("no side faces " + direction);
    }
}
