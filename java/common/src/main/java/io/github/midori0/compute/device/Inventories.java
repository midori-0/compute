package io.github.midori0.compute.device;

import io.github.midori0.compute.ComputeCommon;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.entity.decoration.ItemFrame;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.entity.CampfireBlockEntity;

/**
 * The inventory of a device: the loader's item capability, or, for what holds items without
 * one, Compute's own access to it (campfires, and item frames). Server thread only.
 */
final class Inventories {
    private Inventories() {
    }

    /** Whether the block at {@code pos} has an inventory seen from {@code side}. */
    static boolean has(ServerLevel level, BlockPos pos, Direction side, BlockEntity be) {
        return be instanceof CampfireBlockEntity || ComputeCommon.platform().items(level, pos, side) != null;
    }

    /**
     * The inventory of the block at {@code pos}, seen from {@code side}, or of the item frame
     * hanging there; null if there is none.
     */
    static ItemAccess open(ServerLevel level, BlockPos pos, Direction side) {
        BlockEntity be = level.getBlockEntity(pos);
        if (be instanceof CampfireBlockEntity campfire) return new CampfireAccess(level, campfire);
        ItemAccess items = ComputeCommon.platform().items(level, pos, side);
        if (items != null || be != null) return items;
        ItemFrame frame = ItemFrames.at(level, pos, side);
        return frame == null ? null : new FrameAccess(frame);
    }
}
