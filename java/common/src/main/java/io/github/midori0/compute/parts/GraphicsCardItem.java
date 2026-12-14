package io.github.midori0.compute.parts;

import net.minecraft.ChatFormatting;
import net.minecraft.network.chat.Component;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.TooltipFlag;

import java.util.List;

/**
 * A graphics card for a computer's graphics slot. Its level sets the screen's
 * resolution; one card is upgraded through the levels.
 */
public final class GraphicsCardItem extends Item {
    public GraphicsCardItem(Properties properties) {
        super(properties);
    }

    /** "256 by 144 pixels", for tooltips. */
    public static net.minecraft.network.chat.MutableComponent resolution(int level) {
        return Component.translatable("tooltip.compute.resolution", Parts.width(level), Parts.height(level));
    }

    @Override
    public void appendHoverText(ItemStack stack, TooltipContext context, List<Component> tooltip, TooltipFlag flag) {
        super.appendHoverText(stack, context, tooltip, flag);
        tooltip.add(resolution(PartLevel.of(stack)).withStyle(ChatFormatting.GRAY));
    }
}
