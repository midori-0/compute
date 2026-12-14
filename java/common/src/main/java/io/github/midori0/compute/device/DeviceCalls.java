package io.github.midori0.compute.device;

import io.github.midori0.compute.cable.CableNetworks;
import io.github.midori0.compute.cable.Connector;
import io.github.midori0.compute.cable.LevelCables;
import net.minecraft.core.BlockPos;
import net.minecraft.server.level.ServerLevel;

import java.util.HashMap;
import java.util.List;
import java.util.Map;

/**
 * The device methods programs can call, and running them on the server thread.
 *
 * <p>This is the table the IDL will generate: each method's device type, name
 * and handler. Every method so far touches the world, so all of them are main-thread calls
 * with the VM's default timeout, and the per-tick budget charges them by the time they
 * take ({@link CallQueue}).
 *
 * <p>A call names its device; the device is looked up on the calling computer's network
 * when the call runs, so a device that went away in the meantime fails cleanly.
 */
public final class DeviceCalls {
    /** Runs one method. */
    @FunctionalInterface
    public interface Handler {
        Object call(DeviceCall call) throws DeviceException;
    }

    /** A method of a device type, called as {@code <type>.<name>}. */
    public record Method(String type, String name, Handler handler) {
    }

    private static final Map<String, Method> METHODS = new HashMap<>();

    static {
        InventoryMethods.register();
        FurnaceMethods.register();
        RedstoneInterfaceMethods.register();
        WorkstationMethods.register();
        MusicMethods.register();
        TextMethods.register();
        SensorMethods.register();
        BlockInfoMethods.register();
        FluidMethods.register();
        EnergyMethods.register();
        ItemFrameMethods.register();
        DriveMethods.register();
    }

    private DeviceCalls() {
    }

    static void add(String type, String name, Handler handler) {
        METHODS.put(type + "." + name, new Method(type, name, handler));
    }

    /**
     * Runs {@code method} for the computer at {@code computer}, which may use up to
     * {@code deviceLimit} devices. {@code args} starts with the device's name.
     */
    public static Object run(ServerLevel level, BlockPos computer, int deviceLimit, String method, List<Object> args)
        throws DeviceException {
        Method m = METHODS.get(method);
        if (m == null) throw new DeviceException("AttributeError", "devices have no method '" + method + "'");
        if (args.isEmpty() || !(args.getFirst() instanceof String name)) {
            throw new DeviceException("TypeError", "a device call needs the device's name");
        }
        LevelCables cables = LevelCables.of(level);
        // A disc a player put in since the tick ended is mounted before the call can see it.
        cables.announceDrives();
        CableNetworks.Network network = cables.networkOf(computer);
        Connector device = network == null ? null : network.device(name);
        if (device == null) throw DeviceException.device("no device named '" + name + "'");
        int count = network.devices().size();
        if (count > deviceLimit) {
            throw DeviceException.device("this computer can use at most " + deviceLimit
                + " devices, and its network has " + count);
        }
        if (!device.types().contains(m.type())) {
            throw new DeviceException("AttributeError", "'" + name + "' isn't a " + m.type() + " device");
        }
        checkLoaded(level, device);
        try {
            return m.handler().call(new DeviceCall(level, network, device, args.subList(1, args.size())));
        } finally {
            // A disc the call moved is mounted or unmounted before the program has the reply.
            cables.announceDrives();
        }
    }

    /**
     * Fails if {@code device}'s chunk has unloaded. It leaves the network at the end of the
     * tick; until then, reading its block would load the chunk again.
     */
    static void checkLoaded(ServerLevel level, Connector device) throws DeviceException {
        if (!level.isLoaded(BlockPos.of(device.targetPos()))) {
            throw DeviceException.device("'" + device.name() + "' is in a chunk that isn't loaded");
        }
    }
}
