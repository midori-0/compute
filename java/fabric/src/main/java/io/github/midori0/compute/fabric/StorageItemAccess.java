package io.github.midori0.compute.fabric;

import io.github.midori0.compute.device.ItemAccess;
import net.fabricmc.fabric.api.transfer.v1.item.ItemVariant;
import net.fabricmc.fabric.api.transfer.v1.storage.SlottedStorage;
import net.fabricmc.fabric.api.transfer.v1.storage.Storage;
import net.fabricmc.fabric.api.transfer.v1.storage.StorageView;
import net.fabricmc.fabric.api.transfer.v1.transaction.Transaction;
import net.fabricmc.fabric.api.transfer.v1.transaction.TransactionContext;
import net.minecraft.world.item.ItemStack;

import java.util.ArrayList;
import java.util.List;
import java.util.function.BooleanSupplier;

/**
 * An inventory through Fabric's item storage. Slotted storages (every vanilla container,
 * and double chests as one) have real slots. Other storages are listed by their views,
 * which can be read and taken from but not put into one at a time.
 */
final class StorageItemAccess implements ItemAccess {
    private final Storage<ItemVariant> storage;
    /** The slots, or the views of a storage without slots, as they were when this was made. */
    private final List<? extends StorageView<ItemVariant>> views;
    private final SlottedStorage<ItemVariant> slotted;

    StorageItemAccess(Storage<ItemVariant> storage) {
        this.storage = storage;
        if (storage instanceof SlottedStorage<ItemVariant> s) {
            slotted = s;
            views = s.getSlots();
        } else {
            slotted = null;
            List<StorageView<ItemVariant>> list = new ArrayList<>();
            storage.iterator().forEachRemaining(list::add);
            views = list;
        }
    }

    /** A transaction inside the one already open, if any, so atomically() can undo it. */
    private static Transaction open() {
        TransactionContext outer = Transaction.getCurrentUnsafe();
        return outer == null ? Transaction.openOuter() : outer.openNested();
    }

    @Override
    public int size() {
        return views.size();
    }

    @Override
    public ItemStack get(int slot) {
        StorageView<ItemVariant> v = views.get(slot);
        if (v.isResourceBlank() || v.getAmount() == 0) return ItemStack.EMPTY;
        return v.getResource().toStack((int) Math.min(v.getAmount(), Integer.MAX_VALUE));
    }

    @Override
    public int insert(int slot, ItemStack stack, boolean simulate) {
        if (slotted == null || stack.isEmpty()) return 0;
        try (Transaction tx = open()) {
            long n = slotted.getSlot(slot).insert(ItemVariant.of(stack), stack.getCount(), tx);
            if (!simulate) tx.commit();
            return (int) n;
        }
    }

    @Override
    public int insertAny(ItemStack stack, boolean simulate) {
        if (stack.isEmpty()) return 0;
        try (Transaction tx = open()) {
            long n = storage.insert(ItemVariant.of(stack), stack.getCount(), tx);
            if (!simulate) tx.commit();
            return (int) n;
        }
    }

    @Override
    public ItemStack extract(int slot, int amount, boolean simulate) {
        StorageView<ItemVariant> v = views.get(slot);
        if (v.isResourceBlank() || amount <= 0) return ItemStack.EMPTY;
        ItemVariant variant = v.getResource();
        try (Transaction tx = open()) {
            long n = v.extract(variant, amount, tx);
            if (!simulate) tx.commit();
            return n == 0 ? ItemStack.EMPTY : variant.toStack((int) n);
        }
    }

    @Override
    public int limit(int slot, ItemStack stack) {
        if (slotted == null) return stack.getMaxStackSize();
        long capacity = slotted.getSlot(slot).getCapacity();
        return (int) Math.min(capacity, stack.getMaxStackSize());
    }

    @Override
    public boolean hasFixedSlots() {
        return slotted != null;
    }

    @Override
    public boolean canUndo() {
        return true;
    }

    @Override
    public boolean atomically(BooleanSupplier action) {
        try (Transaction tx = open()) {
            boolean ok = action.getAsBoolean();
            if (ok) tx.commit();
            return ok;
        }
    }
}
