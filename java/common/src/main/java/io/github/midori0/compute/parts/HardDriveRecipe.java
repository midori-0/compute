package io.github.midori0.compute.parts;

import io.github.midori0.compute.ComputeCommon;
import io.github.midori0.compute.ComputeContent;
import io.github.midori0.compute.config.DiscSettings;
import io.github.midori0.compute.config.DriveSettings;
import io.github.midori0.compute.disc.DataDiscItem;
import io.github.midori0.compute.disc.SharedDiscData;
import net.minecraft.core.HolderLookup;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.crafting.CraftingBookCategory;
import net.minecraft.world.item.crafting.CraftingInput;
import net.minecraft.world.item.crafting.CustomRecipe;
import net.minecraft.world.item.crafting.RecipeSerializer;
import net.minecraft.world.level.Level;

import java.util.Optional;

/**
 * Makes and upgrades hard drives: a Hard Drive Casing or a Hard Drive with 1
 * to 8 data discs anywhere in the crafting grid. A casing becomes a drive holding what the
 * discs held; a drive keeps its ID and files and holds that much more. The discs are used
 * up, with their files. A custom recipe type, because the result depends on the discs.
 */
public final class HardDriveRecipe extends CustomRecipe {
    public HardDriveRecipe(CraftingBookCategory category) {
        super(category);
    }

    private static Optional<DriveSize> after(CraftingInput input, DriveSettings drives, DiscSettings discs) {
        return DriveCrafts.after(input.items(), ItemStack::isEmpty,
            s -> s.is(ComputeContent.HARD_DRIVE_CASING.get()) && s.getCount() == 1,
            s -> s.is(ComputeContent.HARD_DRIVE_ITEM.get()) && s.getCount() == 1,
            s -> s.is(ComputeContent.DATA_DISC.get()), DataDiscItem::upgrades, HardDriveItem::size,
            drives, discs);
    }

    @Override
    public boolean matches(CraftingInput input, Level level) {
        DriveSettings drives = level.isClientSide ? SharedDiscData.drives() : ComputeCommon.config().drive();
        DiscSettings discs = level.isClientSide ? SharedDiscData.settings() : ComputeCommon.config().disc();
        return after(input, drives, discs).isPresent();
    }

    @Override
    public ItemStack assemble(CraftingInput input, HolderLookup.Provider registries) {
        Optional<DriveSize> after = after(input, ComputeCommon.config().drive(), ComputeCommon.config().disc());
        if (after.isEmpty()) return ItemStack.EMPTY;
        ItemStack result = new ItemStack(ComputeContent.HARD_DRIVE_ITEM.get());
        for (ItemStack s : input.items()) {
            // Upgrading: the same drive, with its ID and files; only its size changes.
            if (s.is(ComputeContent.HARD_DRIVE_ITEM.get())) result = s.copyWithCount(1);
        }
        result.set(ComputeContent.DRIVE_SIZE.get(), after.get());
        return result;
    }

    @Override
    public boolean canCraftInDimensions(int width, int height) {
        return width * height >= 2;
    }

    @Override
    public RecipeSerializer<?> getSerializer() {
        return ComputeContent.HARD_DRIVE_SERIALIZER.get();
    }
}
