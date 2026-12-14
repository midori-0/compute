package io.github.midori0.compute.parts;

import io.github.midori0.compute.ComputeCommon;
import io.github.midori0.compute.ComputeContent;
import io.github.midori0.compute.config.DiscSettings;
import io.github.midori0.compute.config.DriveSettings;
import io.github.midori0.compute.disc.DiscData;
import io.github.midori0.compute.disc.SharedDiscData;
import io.github.midori0.compute.disc.Sizes;
import net.minecraft.ChatFormatting;
import net.minecraft.network.chat.Component;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.TooltipFlag;

import java.util.List;

/**
 * A hard drive: a computer's storage, made by combining a Hard Drive Casing
 * with data discs. Computers have no storage of their own. Like a data disc, a drive
 * carries the ID the world issued it, and its files live on the server, in
 * {@code <world>/compute/drives/<id>/}, so they go wherever the drive goes.
 */
public final class HardDriveItem extends Item {
    public HardDriveItem(Properties properties) {
        super(properties);
    }

    /** Its ID and the stamp of its last use, or null before it was first used. */
    public static DiscData data(ItemStack stack) {
        return stack.get(ComputeContent.HARD_DRIVE.get());
    }

    public static DriveSize size(ItemStack stack) {
        return stack.getOrDefault(ComputeContent.DRIVE_SIZE.get(), DriveSize.EMPTY);
    }

    /** The drive's capacity in bytes under the client-synced config (tooltips). */
    public static long capacity(ItemStack stack) {
        return capacity(stack, SharedDiscData.drives(), SharedDiscData.settings());
    }

    /** The drive's capacity in bytes under the server's authoritative config. */
    public static long serverCapacity(ItemStack stack) {
        return capacity(stack, ComputeCommon.config().drive(), ComputeCommon.config().disc());
    }

    public static long capacity(ItemStack stack, DriveSettings drives, DiscSettings discs) {
        return drives.capacity(size(stack), discs);
    }

    @Override
    public void appendHoverText(ItemStack stack, TooltipContext context, List<Component> tooltip, TooltipFlag flag) {
        super.appendHoverText(stack, context, tooltip, flag);
        tooltip.add(Component.literal(Sizes.format(capacity(stack))).withStyle(ChatFormatting.GRAY));
        DiscData data = data(stack);
        if (data != null) {
            tooltip.add(Component.translatable("tooltip.compute.drive_id", data.id()).withStyle(ChatFormatting.GRAY));
        }
    }
}
