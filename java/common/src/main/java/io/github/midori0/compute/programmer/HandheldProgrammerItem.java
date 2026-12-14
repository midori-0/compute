package io.github.midori0.compute.programmer;

import io.github.midori0.compute.ComputeCommon;
import io.github.midori0.compute.ComputeContent;
import net.minecraft.network.chat.Component;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.InteractionResultHolder;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.level.Level;

/**
 * The Handheld Programmer: a held editor for programs, whose storage is the
 * disc in its one slot. Shift+right-click opens the disc menu; right-click opens the editor
 * on the client, which loads and saves the disc's files through the server.
 */
public final class HandheldProgrammerItem extends Item {
    public HandheldProgrammerItem(Properties properties) {
        super(properties);
    }

    /** The disc in a Programmer's slot (do not change it), or empty. */
    public static ItemStack disc(ItemStack programmer) {
        ItemStack disc = programmer.get(ComputeContent.PROGRAMMER_DISC.get());
        return disc == null ? ItemStack.EMPTY : disc;
    }

    /** Whether an item can go in a Programmer's slot: a disc, or a Link Card. */
    public static boolean accepts(ItemStack stack) {
        return stack.is(ComputeContent.DATA_DISC.get()) || stack.is(ComputeContent.ROM_DISC.get())
            || stack.is(ComputeContent.LINK_CARD_ITEM.get());
    }

    @Override
    public InteractionResultHolder<ItemStack> use(Level level, Player player, InteractionHand hand) {
        ItemStack stack = player.getItemInHand(hand);
        if (!(player instanceof ServerPlayer serverPlayer)) return InteractionResultHolder.success(stack);
        if (player.isSecondaryUseActive()) {
            ProgrammerMenu.open(serverPlayer, hand);
        } else if (disc(stack).isEmpty()) {
            player.displayClientMessage(Component.translatable("message.compute.programmer_no_disc"), true);
        } else {
            ProgrammerSessions sessions = ComputeCommon.programmers();
            if (sessions != null) sessions.open(serverPlayer, hand);
        }
        return InteractionResultHolder.consume(stack);
    }
}
