package io.github.midori0.compute.device;

import net.minecraft.world.item.ItemStack;

import java.util.function.BooleanSupplier;

/**
 * The slots of an inventory, as the loader exposes them: NeoForge's item handler
 * capability or Fabric's item storage, which also wrap blocks that only implement vanilla
 * {@code Container} and respect sided slot rules. Server thread only.
 *
 * <p>Every change can be simulated first, so moves only take out what the other side
 * accepts.
 */
public interface ItemAccess {
    int size();

    /** A copy of the stack in {@code slot}, or {@link ItemStack#EMPTY}. */
    ItemStack get(int slot);

    /** Puts as much of {@code stack} into {@code slot} as it takes; returns how many. */
    int insert(int slot, ItemStack stack, boolean simulate);

    /** Puts as much of {@code stack} anywhere in the inventory as it takes; returns how many. */
    int insertAny(ItemStack stack, boolean simulate);

    /** Takes up to {@code amount} items out of {@code slot}; returns them. */
    ItemStack extract(int slot, int amount, boolean simulate);

    /** The most of {@code stack}'s item that {@code slot} can hold. */
    int limit(int slot, ItemStack stack);

    /**
     * Whether items can be put into a chosen slot. Some modded storages have no fixed
     * slots; their "slots" are only a way to list what they hold.
     */
    default boolean hasFixedSlots() {
        return true;
    }

    /**
     * Runs {@code action} and returns what it returned. If the inventory {@link #canUndo},
     * its changes are kept only if that is true; otherwise they stay either way.
     */
    default boolean atomically(BooleanSupplier action) {
        return action.getAsBoolean();
    }

    /** Whether {@link #atomically} undoes the changes of an action that fails (Fabric's transactions). */
    default boolean canUndo() {
        return false;
    }
}
