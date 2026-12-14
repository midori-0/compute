package io.github.midori0.compute.disc;

import io.github.midori0.compute.ComputeCommon;
import io.github.midori0.compute.ComputeContent;
import io.github.midori0.compute.config.DiscSettings;
import net.minecraft.core.HolderLookup;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.Items;
import net.minecraft.world.item.crafting.CraftingBookCategory;
import net.minecraft.world.item.crafting.CraftingInput;
import net.minecraft.world.item.crafting.CustomRecipe;
import net.minecraft.world.item.crafting.RecipeSerializer;
import net.minecraft.world.level.Level;

import java.util.OptionalInt;

/**
 * Upgrades a data disc's capacity: a data disc surrounded by 1 to 8 redstone dust in the
 * crafting grid. A custom recipe type, because the result depends on how many
 * dust are used. A craft that would take the disc past the maximum isn't allowed.
 *
 * <p>Minecraft hands recipes only the part of the grid that holds items, so "around" is
 * checked where the items are: each dust must touch the disc, diagonals included, wherever
 * in the grid the disc sits.
 */
public final class DiscUpgradeRecipe extends CustomRecipe {
    public DiscUpgradeRecipe(CraftingBookCategory category) {
        super(category);
    }

    private static OptionalInt upgradesAfter(CraftingInput input, DiscSettings settings) {
        return DiscUpgrades.upgradesAfter(input.items(), input.width(), ItemStack::isEmpty,
            s -> s.is(ComputeContent.DATA_DISC.get()) && s.getCount() == 1,
            s -> s.is(Items.REDSTONE), DataDiscItem::upgrades, settings);
    }

    @Override
    public boolean matches(CraftingInput input, Level level) {
        DiscSettings settings = level.isClientSide ? SharedDiscData.settings() : ComputeCommon.config().disc();
        return upgradesAfter(input, settings).isPresent();
    }

    @Override
    public ItemStack assemble(CraftingInput input, HolderLookup.Provider registries) {
        OptionalInt after = upgradesAfter(input, ComputeCommon.config().disc());
        if (after.isEmpty()) return ItemStack.EMPTY;
        for (ItemStack s : input.items()) {
            if (s.is(ComputeContent.DATA_DISC.get())) {
                // The same disc: its ID, label and files stay; only the upgrades change.
                ItemStack result = s.copyWithCount(1);
                result.set(ComputeContent.DISC_UPGRADES.get(), after.getAsInt());
                return result;
            }
        }
        return ItemStack.EMPTY;
    }

    @Override
    public boolean canCraftInDimensions(int width, int height) {
        return width * height >= 2;
    }

    @Override
    public RecipeSerializer<?> getSerializer() {
        return ComputeContent.DISC_UPGRADE_SERIALIZER.get();
    }
}
