package io.github.midori0.compute.parts;

import io.github.midori0.compute.ComputeContent;
import net.minecraft.world.item.ItemStack;

/** The level of a memory module or graphics card, kept on the item. */
public final class PartLevel {
    private PartLevel() {
    }

    /** The stack's level, 1 if it has none. */
    public static int of(ItemStack stack) {
        return Math.max(1, stack.getOrDefault(ComputeContent.PART_LEVEL.get(), 1));
    }

    /** A stack of {@code item} at {@code level}. */
    public static ItemStack stack(net.minecraft.world.item.Item item, int level) {
        ItemStack stack = new ItemStack(item);
        stack.set(ComputeContent.PART_LEVEL.get(), level);
        return stack;
    }
}
