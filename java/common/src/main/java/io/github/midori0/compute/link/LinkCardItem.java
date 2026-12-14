package io.github.midori0.compute.link;

import io.github.midori0.compute.ComputeCommon;
import io.github.midori0.compute.ComputeContent;
import io.github.midori0.compute.computer.ComputerBlockEntity;
import io.github.midori0.compute.computer.ServerComputers;
import io.github.midori0.compute.disc.DiscRegistry;
import net.minecraft.ChatFormatting;
import net.minecraft.network.chat.Component;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.world.InteractionResult;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.TooltipFlag;
import net.minecraft.world.item.context.UseOnContext;

import java.util.List;
import java.util.Optional;

/**
 * The Link Card: put in a Handheld Programmer's slot, it makes a computer's
 * own files the Programmer's storage, with Run and Stop. Shift+right-clicking a computer
 * that has linking on links the card to it. An anvil can rename the card, but nothing
 * uses the name: the card goes by its ID.
 */
public final class LinkCardItem extends Item {
    public LinkCardItem(Properties properties) {
        super(properties);
    }

    /** What the card carries, or null if it has never been linked. */
    public static LinkCard card(ItemStack stack) {
        return stack.get(ComputeContent.LINK_CARD.get());
    }

    @Override
    public InteractionResult useOn(UseOnContext context) {
        if (!context.isSecondaryUseActive()
            || !(context.getLevel().getBlockEntity(context.getClickedPos()) instanceof ComputerBlockEntity computer)) {
            return InteractionResult.PASS;
        }
        if (context.getPlayer() instanceof ServerPlayer player) link(player, context.getItemInHand(), computer);
        return InteractionResult.sidedSuccess(context.getLevel().isClientSide);
    }

    /** Links the card to the computer, if the computer accepts links, and says what happened. */
    private static void link(ServerPlayer player, ItemStack stack, ComputerBlockEntity computer) {
        MinecraftServer server = player.getServer();
        int id = computer.computerId();
        LinkTable table = LinkCards.get(server);
        if (id < 0 || !table.linkingOn(id)) {
            player.displayClientMessage(id < 0 ? Component.translatable("message.compute.link_off_new")
                : Component.translatable("message.compute.link_off", id), true);
            return;
        }
        LinkCard before = card(stack);
        DiscRegistry.Claim claim = table.claim(before == null ? null : before.identity());
        int cardId = claim.data().id();
        int was = claim.fresh() || before == null ? LinkCard.UNLINKED : table.computerOf(cardId);
        Component message;
        // A card reaches the files on the computer's drive, even while it isn't loaded.
        LinkCards.driveChanged(server, id, computer.drive());
        if (was == id) {
            message = Component.translatable("message.compute.link_already", cardId, id);
        } else {
            table.link(cardId, id);
            message = was == LinkCard.UNLINKED ? Component.translatable("message.compute.linked", cardId, id)
                : Component.translatable("message.compute.link_moved", cardId, id, was);
        }
        LinkCards.changed(server);
        stack.set(ComputeContent.LINK_CARD.get(),
            new LinkCard(cardId, claim.data().stamp(), id, Optional.ofNullable(computer.label()).filter(l -> !l.isEmpty())));
        player.displayClientMessage(message, true);
        ServerComputers computers = ComputeCommon.computers();
        if (computers != null) {
            computers.sendLinks(id);
            if (was != LinkCard.UNLINKED && was != id) computers.sendLinks(was);
        }
    }

    @Override
    public void appendHoverText(ItemStack stack, TooltipContext context, List<Component> tooltip, TooltipFlag flag) {
        super.appendHoverText(stack, context, tooltip, flag);
        LinkCard card = card(stack);
        if (card != null) {
            tooltip.add(Component.translatable("tooltip.compute.link_card_id", card.id()).withStyle(ChatFormatting.GRAY));
        }
        if (card != null && card.linked()) {
            tooltip.add((card.label().isPresent()
                ? Component.translatable("tooltip.compute.link_card_linked_label", card.computer(), card.label().get())
                : Component.translatable("tooltip.compute.link_card_linked", card.computer())).withStyle(ChatFormatting.GRAY));
        } else {
            tooltip.add(Component.translatable("tooltip.compute.link_card_unlinked").withStyle(ChatFormatting.GRAY));
        }
    }
}
