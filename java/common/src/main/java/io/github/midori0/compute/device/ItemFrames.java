package io.github.midori0.compute.device;

import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.entity.decoration.ItemFrame;
import net.minecraft.world.phys.AABB;

import java.util.Comparator;
import java.util.List;

/**
 * Item frames as devices. A frame is an entity, not a block: a connector facing
 * the space a frame hangs in attaches it. If several frames hang in that space, the one
 * facing the connector is chosen, else the oldest. Server thread only.
 */
public final class ItemFrames {
    private ItemFrames() {
    }

    /**
     * The frame hanging in the space at {@code pos}, seen from the side {@code side} of that
     * space (toward the connector), or null.
     */
    public static ItemFrame at(ServerLevel level, BlockPos pos, Direction side) {
        if (!level.isLoaded(pos)) return null;
        List<ItemFrame> frames = level.getEntitiesOfClass(ItemFrame.class, new AABB(pos),
            f -> f.isAlive() && f.getPos().equals(pos));
        if (frames.isEmpty()) return null;
        for (ItemFrame f : frames) {
            if (f.getDirection() == side) return f;
        }
        return frames.stream().min(Comparator.comparingInt(ItemFrame::getId)).orElse(null);
    }
}
