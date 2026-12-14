package io.github.midori0.compute.computer;

import io.github.midori0.compute.device.DeviceException;
import io.github.midori0.compute.device.Recipes;
import io.github.midori0.compute.redstone.RedstonePorts;
import io.github.midori0.compute.redstone.Side;
import net.minecraft.server.level.ServerLevel;

import java.util.List;

/**
 * Methods of the computer's own block, which programs call as {@code computer.<name>}:
 * its six redstone sides, and the server's recipes. They touch the world, so
 * they run on the server thread like device calls.
 */
final class ComputerCalls {
    /** The prefix of every method here. */
    static final String PREFIX = "computer.";

    private ComputerCalls() {
    }

    static Object run(ComputerBlockEntity be, String method, List<Object> args) throws DeviceException {
        return switch (method) {
            case "computer.redstone_input" ->
                (long) RedstonePorts.input(be.getLevel(), be.getBlockPos(), side(args).direction(be.facing()));
            case "computer.redstone_output" -> (long) be.redstone().output(side(args).direction(be.facing()));
            case "computer.set_redstone_output" -> {
                Side side = side(args);
                if (args.size() < 2) throw new DeviceException("TypeError", "missing the redstone level");
                be.setRedstoneOutput(side, RedstonePorts.level(args.get(1)));
                yield null;
            }
            case "computer.recipes_making" -> Recipes.making((ServerLevel) be.getLevel(), item(args));
            case "computer.recipes_using" -> Recipes.using((ServerLevel) be.getLevel(), item(args));
            default -> throw new DeviceException("AttributeError", "computers have no method '" + method + "'");
        };
    }

    private static String item(List<Object> args) throws DeviceException {
        if (args.isEmpty() || !(args.getFirst() instanceof String id)) {
            throw new DeviceException("TypeError", "an item is its ID, such as \"minecraft:torch\"");
        }
        return id;
    }

    private static Side side(List<Object> args) throws DeviceException {
        if (args.isEmpty() || !(args.getFirst() instanceof String name)) {
            throw new DeviceException("TypeError", "a side is a str, such as \"left\"");
        }
        return Side.of(name);
    }
}
