package io.github.midori0.compute.disc;

import io.github.midori0.compute.ComputeContent;
import net.minecraft.ChatFormatting;
import net.minecraft.network.chat.Component;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.TooltipFlag;

import java.util.List;

/**
 * A read-only ROM disc whose files come from a data pack. The item only names
 * its ROM disc, so every copy has the same files and copying one is harmless.
 */
public final class RomDiscItem extends Item {
    public RomDiscItem(Properties properties) {
        super(properties);
    }

    public static ResourceLocation romId(ItemStack stack) {
        return stack.get(ComputeContent.ROM_DISC_ID.get());
    }

    public static RomDiscInfo info(ItemStack stack) {
        ResourceLocation id = romId(stack);
        return id == null ? null : SharedDiscData.romDiscs().get(id);
    }

    @Override
    public Component getName(ItemStack stack) {
        RomDiscInfo info = info(stack);
        return info != null ? Component.literal(info.label()) : super.getName(stack);
    }

    @Override
    public void appendHoverText(ItemStack stack, TooltipContext context, List<Component> tooltip, TooltipFlag flag) {
        super.appendHoverText(stack, context, tooltip, flag);
        ResourceLocation id = romId(stack);
        tooltip.add(Component.translatable(info(stack) != null ? "tooltip.compute.rom_disc" : "tooltip.compute.rom_disc_missing")
            .withStyle(ChatFormatting.GRAY));
        if (id != null && flag.isAdvanced()) tooltip.add(Component.literal(id.toString()).withStyle(ChatFormatting.DARK_GRAY));
    }
}
