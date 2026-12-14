package io.github.midori0.compute.redstone;

import io.github.midori0.compute.device.DeviceException;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.world.level.Level;

import java.util.ArrayList;
import java.util.List;

/**
 * The redstone of a block whose six sides programs read and set: the computer, and the
 * Redstone Interface. It holds the signal sent out of each side, and the input last seen
 * on each, so programs hear when one changes. By world direction. Server thread.
 *
 * <p>Outputs are weak signals, as a redstone block's are: they power dust and mechanisms
 * next to the block, but not through a solid block. So a side never reads its own output
 * back through the block it powers.
 */
public final class RedstonePorts {
    private final int[] out = new int[6];
    private final int[] in = new int[6];

    /** The signal sent out of the side facing {@code d}. */
    public int output(Direction d) {
        return out[d.get3DDataValue()];
    }

    /** Sets the signal sent out toward {@code d}. Returns whether it changed. */
    public boolean setOutput(Direction d, int level) {
        int i = d.get3DDataValue();
        if (out[i] == level) return false;
        out[i] = level;
        return true;
    }

    /** Turns every output off. Returns whether any was on. */
    public boolean clear() {
        boolean any = false;
        for (int i = 0; i < 6; i++) {
            any |= out[i] != 0;
            out[i] = 0;
        }
        return any;
    }

    /**
     * The signal reaching the side of the block at {@code pos} that faces {@code d}; 0 from a
     * chunk that isn't loaded, which reading would load.
     */
    public static int input(Level level, BlockPos pos, Direction d) {
        BlockPos from = pos.relative(d);
        return level.isLoaded(from) ? level.getSignal(from, d) : 0;
    }

    /** Reads every side's input again, and returns the directions whose input changed. */
    public List<Direction> refreshInputs(Level level, BlockPos pos) {
        List<Direction> changed = new ArrayList<>(0);
        for (Direction d : Direction.values()) {
            int now = input(level, pos, d);
            int i = d.get3DDataValue();
            if (in[i] != now) {
                in[i] = now;
                changed.add(d);
            }
        }
        return changed;
    }

    /** A program's argument as a signal level: an int from 0 to 15. */
    public static int level(Object value) throws DeviceException {
        if (!(value instanceof Long n) || value instanceof Boolean) {
            throw new DeviceException("TypeError", "a redstone level is an int from 0 to 15");
        }
        if (n < 0 || n > 15) throw new DeviceException("ValueError", "a redstone level is from 0 to 15, not " + n);
        return n.intValue();
    }

    /** The input last seen on the side facing {@code d}. */
    public int lastInput(Direction d) {
        return in[d.get3DDataValue()];
    }
}
