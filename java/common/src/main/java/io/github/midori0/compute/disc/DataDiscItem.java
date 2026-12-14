package io.github.midori0.compute.disc;

import io.github.midori0.compute.ComputeCommon;
import io.github.midori0.compute.ComputeContent;
import io.github.midori0.compute.config.DiscSettings;
import net.minecraft.ChatFormatting;
import net.minecraft.core.component.DataComponents;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.network.chat.Component;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.JukeboxSong;
import net.minecraft.world.item.TooltipFlag;
import net.minecraft.world.level.Level;

import java.util.List;

/**
 * A data disc. It carries the ID the world issued it, its redstone upgrades
 * (never a byte count, so its capacity follows the config), its label, and the music disc
 * it was burned from, whose look it keeps. Its files live on the server, in
 * {@code <world>/compute/discs/<id>/}, so they go wherever the item goes.
 */
public final class DataDiscItem extends Item {
    /** The longest label, as for computers. */
    public static final int MAX_LABEL = 32;

    public DataDiscItem(Properties properties) {
        super(properties);
    }

    public static String label(ItemStack stack) {
        return stack.get(ComputeContent.DISC_LABEL.get());
    }

    public static int upgrades(ItemStack stack) {
        return stack.getOrDefault(ComputeContent.DISC_UPGRADES.get(), 0);
    }

    /** The disc's capacity in bytes under the client-synced config (tooltips). */
    public static long capacity(ItemStack stack) {
        return capacity(stack, SharedDiscData.settings());
    }

    /** The disc's capacity in bytes under the server's authoritative config. */
    public static long serverCapacity(ItemStack stack) {
        return capacity(stack, ComputeCommon.config().disc());
    }

    public static long capacity(ItemStack stack, DiscSettings settings) {
        return settings.capacity(upgrades(stack));
    }

    public static DiscData data(ItemStack stack) {
        return stack.get(ComputeContent.DISC.get());
    }

    /** A disc's label is its name, in place of "Data Disc". */
    @Override
    public Component getName(ItemStack stack) {
        String label = label(stack);
        return label != null ? Component.literal(label) : super.getName(stack);
    }

    @Override
    public void appendHoverText(ItemStack stack, TooltipContext context, List<Component> tooltip, TooltipFlag flag) {
        super.appendHoverText(stack, context, tooltip, flag);
        tooltip.add(Component.translatable("tooltip.compute.disc_capacity", Sizes.format(capacity(stack)))
            .withStyle(ChatFormatting.GRAY));
        DiscData data = data(stack);
        if (data != null) {
            tooltip.add(Component.translatable("tooltip.compute.computer_id", data.id()).withStyle(ChatFormatting.GRAY));
        }
        ResourceLocation from = stack.get(ComputeContent.BURNED_FROM.get());
        if (from != null && BuiltInRegistries.ITEM.containsKey(from)) {
            ItemStack source = new ItemStack(BuiltInRegistries.ITEM.get(from));
            Component name = context.registries() == null ? source.getHoverName()
                : JukeboxSong.fromStack(context.registries(), source).map(s -> s.value().description())
                    .orElse(source.getHoverName());
            tooltip.add(Component.translatable("tooltip.compute.disc_burned_from", name).withStyle(ChatFormatting.GRAY));
        }
    }

    /**
     * Renaming a disc in an anvil sets its label. The anvil gives the item a custom name,
     * which becomes the label as soon as the disc is in a player's inventory.
     */
    @Override
    public void inventoryTick(ItemStack stack, Level level, Entity entity, int slot, boolean selected) {
        if (!level.isClientSide) takeCustomName(stack);
    }

    /** Turns an anvil's custom name into the disc's label. Returns whether the stack changed. */
    public static boolean takeCustomName(ItemStack stack) {
        Component name = stack.get(DataComponents.CUSTOM_NAME);
        if (name == null) return false;
        String label = name.getString().strip();
        if (label.length() > MAX_LABEL) label = label.substring(0, MAX_LABEL);
        stack.remove(DataComponents.CUSTOM_NAME);
        if (label.isEmpty()) stack.remove(ComputeContent.DISC_LABEL.get());
        else stack.set(ComputeContent.DISC_LABEL.get(), label);
        return true;
    }
}
