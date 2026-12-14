package io.github.midori0.compute.device;

import io.github.midori0.compute.cable.Connector;
import net.minecraft.core.BlockPos;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.level.block.entity.AbstractFurnaceBlockEntity;
import net.minecraft.world.level.block.entity.BrewingStandBlockEntity;

/**
 * Named slot views of devices, such as a furnace's {@code input} or a brewing stand's
 * {@code bottles}. A view reaches its slot whichever face the device's
 * connector is on; the block's own rules still decide what the slot accepts.
 */
final class SlotViews {
    private SlotViews() {
    }

    /** The slot view {@code view} of {@code device}, whose block is at {@code pos}. */
    static ItemAccess open(ServerLevel level, Connector device, BlockPos pos, String view) throws DeviceException {
        if (level.getBlockEntity(pos) instanceof AbstractFurnaceBlockEntity furnace) {
            // AbstractFurnaceBlockEntity's slot numbers.
            int slot = switch (view) {
                case "input" -> 0;
                case "fuel" -> 1;
                case "output" -> 2;
                default -> -1;
            };
            if (slot >= 0) return new ContainerAccess(furnace, slot);
        }
        if (level.getBlockEntity(pos) instanceof BrewingStandBlockEntity stand) {
            // BrewingStandBlockEntity's slot numbers: three bottles, the ingredient, then blaze powder.
            switch (view) {
                case "bottles" -> {
                    return new ContainerAccess(stand, 0, 1, 2);
                }
                case "ingredient" -> {
                    return new ContainerAccess(stand, 3);
                }
                case "fuel" -> {
                    return new ContainerAccess(stand, 4);
                }
                default -> {
                }
            }
        }
        throw DeviceException.device("'" + device.name() + "' has no slot view '" + view + "'");
    }
}
