package io.github.midori0.compute.device;

import net.minecraft.sounds.SoundEvents;
import net.minecraft.world.entity.decoration.ItemFrame;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.level.gameevent.GameEvent;

/**
 * An item frame's one slot as an inventory: one item goes in while it is empty, and the
 * item comes out, as when a player puts it in or knocks it out.
 */
final class FrameAccess implements ItemAccess {
    private final ItemFrame frame;

    FrameAccess(ItemFrame frame) {
        this.frame = frame;
    }

    @Override
    public int size() {
        return 1;
    }

    @Override
    public ItemStack get(int slot) {
        return frame.getItem().copy();
    }

    @Override
    public int insert(int slot, ItemStack stack, boolean simulate) {
        if (stack.isEmpty() || !frame.getItem().isEmpty() || !frame.isAlive()) return 0;
        if (!simulate) {
            frame.setItem(stack.copyWithCount(1));
            frame.gameEvent(GameEvent.BLOCK_CHANGE);
        }
        return 1;
    }

    @Override
    public int insertAny(ItemStack stack, boolean simulate) {
        return insert(0, stack, simulate);
    }

    @Override
    public ItemStack extract(int slot, int amount, boolean simulate) {
        ItemStack held = frame.getItem();
        if (held.isEmpty() || amount <= 0 || !frame.isAlive()) return ItemStack.EMPTY;
        ItemStack out = held.copy();
        if (!simulate) {
            frame.setItem(ItemStack.EMPTY);
            frame.playSound(SoundEvents.ITEM_FRAME_REMOVE_ITEM, 1.0f, 1.0f);
            frame.gameEvent(GameEvent.BLOCK_CHANGE);
        }
        return out;
    }

    @Override
    public int limit(int slot, ItemStack stack) {
        return 1;
    }
}
