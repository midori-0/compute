package io.github.midori0.compute.neoforge;

import io.github.midori0.compute.device.ItemAccess;
import net.minecraft.world.item.ItemStack;
import net.neoforged.neoforge.items.IItemHandler;
import net.neoforged.neoforge.items.ItemHandlerHelper;

/** An inventory through NeoForge's item handler capability. */
final class HandlerItemAccess implements ItemAccess {
    private final IItemHandler handler;

    HandlerItemAccess(IItemHandler handler) {
        this.handler = handler;
    }

    @Override
    public int size() {
        return handler.getSlots();
    }

    @Override
    public ItemStack get(int slot) {
        return handler.getStackInSlot(slot).copy();
    }

    @Override
    public int insert(int slot, ItemStack stack, boolean simulate) {
        return stack.getCount() - handler.insertItem(slot, stack.copy(), simulate).getCount();
    }

    @Override
    public int insertAny(ItemStack stack, boolean simulate) {
        return stack.getCount() - ItemHandlerHelper.insertItemStacked(handler, stack.copy(), simulate).getCount();
    }

    @Override
    public ItemStack extract(int slot, int amount, boolean simulate) {
        return handler.extractItem(slot, amount, simulate);
    }

    @Override
    public int limit(int slot, ItemStack stack) {
        return Math.min(handler.getSlotLimit(slot), stack.getMaxStackSize());
    }
}
