package io.github.midori0.compute.device;

import io.github.midori0.compute.ComputeContent;
import io.github.midori0.compute.disc.DataDiscItem;
import io.github.midori0.compute.drive.DiscDriveBlockEntity;
import net.minecraft.world.item.ItemStack;

import java.util.List;

/**
 * The disc drive's device type. The ROM's {@code Drive} reads the disc's space
 * from the VM, which has it mounted, so these only see the item.
 */
final class DriveMethods {
    private DriveMethods() {
    }

    static void register() {
        String t = DeviceTypes.DRIVE;
        DeviceCalls.add(t, "disc", c -> drive(c).describeDisc());
        DeviceCalls.add(t, "set_label", c -> {
            // The disc the program was looking at, so a label never lands on a disc put in since.
            Long id = c.optionalInteger(0);
            String label = c.optionalString(1);
            DiscDriveBlockEntity drive = drive(c);
            ItemStack disc = drive.disc();
            if (drive.rom() != null && id == null) {
                throw new DeviceException("PermissionError", "a ROM disc's label can't be changed");
            }
            if (!disc.is(ComputeContent.DATA_DISC.get()) || id == null || drive.discId() != id) {
                throw DeviceException.device("that disc is no longer in '" + c.device().name() + "'");
            }
            if (label != null) {
                label = label.strip();
                if (label.length() > DataDiscItem.MAX_LABEL) {
                    throw new DeviceException("ValueError", "a label is at most " + DataDiscItem.MAX_LABEL + " characters");
                }
                if (label.isEmpty()) label = null;
            }
            drive.setLabel(label);
            return label;
        });
        DeviceCalls.add(t, "burn", c -> {
            DiscDriveBlockEntity drive = drive(c);
            ItemStack disc = drive.disc();
            String name = c.device().name();
            if (disc.isEmpty()) throw DeviceException.device("'" + name + "' is empty");
            if (disc.is(ComputeContent.DATA_DISC.get())) throw DeviceException.device("'" + name + "' already holds a data disc");
            if (!disc.is(DiscDriveBlockEntity.MUSIC_DISCS)) throw DeviceException.device("'" + name + "' holds no music disc");
            if (drive.burning()) throw DeviceException.device("'" + name + "' is already burning its disc");
            int number = drive.startBurn(c.level());
            return List.of((long) number, drive.burnSecondsLeft(number));
        });
        DeviceCalls.add(t, "burn_left", c -> {
            Double left = drive(c).burnSecondsLeft((int) c.integer(0));
            if (left == null) throw DeviceException.device("the disc was taken out of '" + c.device().name() + "' while it burned");
            return left;
        });
        DeviceCalls.add(t, "eject", c -> {
            drive(c).eject(c.level());
            return null;
        });
    }

    private static DiscDriveBlockEntity drive(DeviceCall c) throws DeviceException {
        return c.blockEntity(DiscDriveBlockEntity.class, "a disc drive");
    }
}
