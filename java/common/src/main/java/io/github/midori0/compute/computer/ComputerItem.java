package io.github.midori0.compute.computer;

import io.github.midori0.compute.ComputeContent;
import io.github.midori0.compute.disc.Sizes;
import io.github.midori0.compute.parts.GraphicsCardItem;
import io.github.midori0.compute.parts.HardDriveItem;
import io.github.midori0.compute.parts.MemoryItem;
import io.github.midori0.compute.parts.PartLevel;
import io.github.midori0.compute.parts.Parts;
import net.minecraft.ChatFormatting;
import net.minecraft.core.NonNullList;
import net.minecraft.network.chat.Component;
import net.minecraft.world.InteractionResult;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.item.BlockItem;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.TooltipFlag;
import net.minecraft.world.item.context.BlockPlaceContext;
import net.minecraft.world.item.component.ItemContainerContents;

import java.util.List;

/**
 * A computer as an item. Its tooltip shows the computer's ID, label and parts, when it
 * has them: the parts stay inside when the computer is broken.
 */
public final class ComputerItem extends BlockItem {
    public ComputerItem(ComputerBlock block, Properties properties) {
        super(block, properties);
    }

    /**
     * Placing a computer with an ID uses up the item even in creative mode, as in survival:
     * that computer is now the block, and a copy left in the hand would be a second one.
     */
    @Override
    public InteractionResult place(BlockPlaceContext context) {
        ItemStack stack = context.getItemInHand();
        boolean unique = stack.has(ComputeContent.COMPUTER_ID.get());
        InteractionResult result = super.place(context);
        Player player = context.getPlayer();
        if (unique && result.consumesAction() && player != null && player.hasInfiniteMaterials()
            && player.getItemInHand(context.getHand()) == stack) {
            // In creative mode the game puts back the count of the stack that was used, on
            // both sides, so the hand gets a new stack with one fewer in place of shrinking it.
            player.setItemInHand(context.getHand(), stack.copyWithCount(stack.getCount() - 1));
        }
        return result;
    }

    @Override
    public void appendHoverText(ItemStack stack, TooltipContext context, List<Component> tooltip, TooltipFlag flag) {
        super.appendHoverText(stack, context, tooltip, flag);
        Integer id = stack.get(ComputeContent.COMPUTER_ID.get());
        if (id != null) {
            tooltip.add(Component.translatable("tooltip.compute.computer_id", id).withStyle(ChatFormatting.GRAY));
        }
        String label = stack.get(ComputeContent.COMPUTER_LABEL.get());
        if (label != null) {
            tooltip.add(Component.translatable("tooltip.compute.computer_label", label).withStyle(ChatFormatting.GRAY));
        }
        NonNullList<ItemStack> parts = NonNullList.withSize(Parts.SLOTS, ItemStack.EMPTY);
        stack.getOrDefault(ComputeContent.COMPUTER_PARTS.get(), ItemContainerContents.EMPTY).copyInto(parts);
        ItemStack drive = parts.get(Parts.HARD_DRIVE);
        if (drive.getItem() instanceof HardDriveItem) {
            tooltip.add(Component.translatable("tooltip.compute.part_hard_drive", Sizes.format(HardDriveItem.capacity(drive)))
                .withStyle(ChatFormatting.GRAY));
        }
        ItemStack memory = parts.get(Parts.MEMORY);
        if (memory.getItem() instanceof MemoryItem) {
            tooltip.add(Component.translatable("tooltip.compute.part_memory", Sizes.format(MemoryItem.bytes(memory)))
                .withStyle(ChatFormatting.GRAY));
        }
        ItemStack graphics = parts.get(Parts.GRAPHICS_CARD);
        if (graphics.getItem() instanceof GraphicsCardItem) {
            tooltip.add(Component.translatable("tooltip.compute.part_graphics_card",
                GraphicsCardItem.resolution(PartLevel.of(graphics))).withStyle(ChatFormatting.GRAY));
        }
    }
}
