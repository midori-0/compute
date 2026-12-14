package io.github.midori0.compute.parts;

import io.github.midori0.compute.disc.Sizes;
import net.minecraft.ChatFormatting;
import net.minecraft.network.chat.Component;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.TooltipFlag;

import java.util.List;

/** Memory for a computer's memory slot. Its level sets the computer's memory cap. */
public final class MemoryItem extends Item {
    public MemoryItem(Properties properties) {
        super(properties);
    }

    /** The memory this stack gives, in bytes. */
    public static long bytes(ItemStack stack) {
        return Parts.memory(PartLevel.of(stack));
    }

    @Override
    public void appendHoverText(ItemStack stack, TooltipContext context, List<Component> tooltip, TooltipFlag flag) {
        super.appendHoverText(stack, context, tooltip, flag);
        tooltip.add(Component.literal(Sizes.format(bytes(stack))).withStyle(ChatFormatting.GRAY));
    }
}
