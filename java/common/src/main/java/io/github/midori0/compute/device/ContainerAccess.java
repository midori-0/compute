package io.github.midori0.compute.device;

import net.minecraft.world.Container;
import net.minecraft.world.item.ItemStack;

/**
 * Chosen slots of a vanilla {@link Container}, used directly rather than through a side:
 * the furnace's slot views reach their slot whichever face their connector is on, and the
 * container's own rules ({@link Container#canPlaceItem}) decide what each slot accepts.
 */
public final class ContainerAccess implements ItemAccess {
    private final Container container;
    private final int[] slots;

    public ContainerAccess(Container container, int... slots) {
        this.container = container;
        this.slots = slots;
    }

    @Override
    public int size() {
        return slots.length;
    }

    @Override
    public ItemStack get(int slot) {
        return container.getItem(slots[slot]).copy();
    }

    @Override
    public int insert(int slot, ItemStack stack, boolean simulate) {
        int s = slots[slot];
        if (stack.isEmpty() || !container.canPlaceItem(s, stack)) return 0;
        ItemStack held = container.getItem(s);
        if (!held.isEmpty() && !ItemStack.isSameItemSameComponents(held, stack)) return 0;
        int n = Math.min(stack.getCount(), limit(slot, stack) - held.getCount());
        if (n <= 0) return 0;
        if (!simulate) {
            container.setItem(s, stack.copyWithCount(held.getCount() + n));
            container.setChanged();
        }
        return n;
    }

    @Override
    public int insertAny(ItemStack stack, boolean simulate) {
        // Top up stacks of the same item first, then fill empty slots.
        int left = stack.getCount();
        for (int pass = 0; pass < 2 && left > 0; pass++) {
            for (int i = 0; i < slots.length && left > 0; i++) {
                if (container.getItem(slots[i]).isEmpty() != (pass == 1)) continue;
                left -= insert(i, stack.copyWithCount(left), simulate);
            }
        }
        return stack.getCount() - left;
    }

    @Override
    public ItemStack extract(int slot, int amount, boolean simulate) {
        int s = slots[slot];
        ItemStack held = container.getItem(s);
        int n = Math.min(amount, held.getCount());
        if (n <= 0) return ItemStack.EMPTY;
        ItemStack out = held.copyWithCount(n);
        if (!simulate) {
            container.removeItem(s, n);
            container.setChanged();
        }
        return out;
    }

    @Override
    public int limit(int slot, ItemStack stack) {
        return Math.min(container.getMaxStackSize(stack), stack.getMaxStackSize());
    }
}
