package io.github.midori0.compute.device;

import net.minecraft.nbt.CompoundTag;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.crafting.CampfireCookingRecipe;
import net.minecraft.world.item.crafting.RecipeHolder;
import net.minecraft.world.level.block.entity.CampfireBlockEntity;
import net.minecraft.world.level.gameevent.GameEvent;

import java.util.Optional;

/**
 * A campfire's four cooking spots as an inventory: food goes into an empty
 * spot, one item each, if the campfire cooks it, as when a player places it. Nothing comes
 * out: cooked food drops as usual.
 */
final class CampfireAccess implements ItemAccess {
    private final ServerLevel level;
    private final CampfireBlockEntity campfire;

    CampfireAccess(ServerLevel level, CampfireBlockEntity campfire) {
        this.level = level;
        this.campfire = campfire;
    }

    @Override
    public int size() {
        return campfire.getItems().size();
    }

    @Override
    public ItemStack get(int slot) {
        return campfire.getItems().get(slot).copy();
    }

    @Override
    public int insert(int slot, ItemStack stack, boolean simulate) {
        if (stack.isEmpty() || !campfire.getItems().get(slot).isEmpty()) return 0;
        Optional<RecipeHolder<CampfireCookingRecipe>> recipe = campfire.getCookableRecipe(stack);
        if (recipe.isEmpty()) return 0;
        if (!simulate) place(slot, stack, recipe.get().value().getCookingTime());
        return 1;
    }

    @Override
    public int insertAny(ItemStack stack, boolean simulate) {
        for (int i = 0; i < size(); i++) {
            if (insert(i, stack, simulate) > 0) return 1;
        }
        return 0;
    }

    @Override
    public ItemStack extract(int slot, int amount, boolean simulate) {
        return ItemStack.EMPTY;
    }

    @Override
    public int limit(int slot, ItemStack stack) {
        return 1;
    }

    /**
     * Puts one of {@code stack} in spot {@code slot} with its cooking time. The times are
     * only reachable through the campfire's saved form, as for players' food.
     */
    private void place(int slot, ItemStack stack, int cookTime) {
        campfire.getItems().set(slot, stack.copyWithCount(1));
        var registries = level.registryAccess();
        CompoundTag tag = campfire.saveCustomOnly(registries);
        int[] times = tag.getIntArray("CookingTimes");
        int[] totals = tag.getIntArray("CookingTotalTimes");
        if (times.length == size() && totals.length == size()) {
            times[slot] = 0;
            totals[slot] = cookTime;
            tag.putIntArray("CookingTimes", times);
            tag.putIntArray("CookingTotalTimes", totals);
        }
        campfire.loadCustomOnly(tag, registries);
        campfire.setChanged();
        level.sendBlockUpdated(campfire.getBlockPos(), campfire.getBlockState(), campfire.getBlockState(), 3);
        level.gameEvent(GameEvent.BLOCK_CHANGE, campfire.getBlockPos(), GameEvent.Context.of(campfire.getBlockState()));
    }
}
