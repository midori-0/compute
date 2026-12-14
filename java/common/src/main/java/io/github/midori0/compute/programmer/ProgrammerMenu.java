package io.github.midori0.compute.programmer;

import io.github.midori0.compute.ComputeCommon;
import io.github.midori0.compute.ComputeContent;
import io.github.midori0.compute.disc.DataDiscItem;
import io.github.midori0.compute.disc.DiscIds;
import io.github.midori0.compute.disc.DiscRegistry;
import io.github.midori0.compute.link.LinkCard;
import io.github.midori0.compute.link.LinkCardItem;
import io.github.midori0.compute.link.LinkCards;
import io.github.midori0.compute.link.LinkTable;
import net.minecraft.network.RegistryFriendlyByteBuf;
import net.minecraft.network.chat.Component;
import net.minecraft.network.codec.ByteBufCodecs;
import net.minecraft.network.codec.StreamCodec;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.MenuProvider;
import net.minecraft.world.SimpleContainer;
import net.minecraft.world.entity.player.Inventory;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.inventory.AbstractContainerMenu;
import net.minecraft.world.inventory.ClickType;
import net.minecraft.world.inventory.Slot;
import net.minecraft.world.item.ItemStack;

/**
 * The Programmer's disc menu: its one slot, and the player's inventory. The slot is the
 * held Programmer's own storage, written back to the item at every change, so taking the
 * disc out unmounts it at once.
 */
public final class ProgrammerMenu extends AbstractContainerMenu {
    /** Which hand holds the Programmer. */
    public record OpenData(int hand) {
        public static final StreamCodec<RegistryFriendlyByteBuf, OpenData> CODEC =
            ByteBufCodecs.VAR_INT.map(OpenData::new, OpenData::hand).cast();
    }

    public static final int DISC_SLOT = 0;
    private static final int INVENTORY_START = 1;
    private static final int INVENTORY_END = INVENTORY_START + 36;

    private final Player player;
    private final InteractionHand hand;
    private final SimpleContainer slot = new SimpleContainer(1);

    public ProgrammerMenu(int containerId, Inventory inventory, OpenData data) {
        super(ComputeContent.PROGRAMMER_MENU.get(), containerId);
        this.player = inventory.player;
        this.hand = data.hand() == 1 ? InteractionHand.OFF_HAND : InteractionHand.MAIN_HAND;
        if (!player.level().isClientSide) {
            slot.setItem(0, HandheldProgrammerItem.disc(player.getItemInHand(hand)).copy());
            slot.addListener(c -> writeBack());
        }
        addSlot(new Slot(slot, 0, 80, 20) {
            @Override
            public boolean mayPlace(ItemStack stack) {
                return HandheldProgrammerItem.accepts(stack);
            }

            @Override
            public int getMaxStackSize() {
                return 1;
            }
        });
        for (int row = 0; row < 3; row++) {
            for (int col = 0; col < 9; col++) addSlot(new Slot(inventory, col + row * 9 + 9, 8 + col * 18, 51 + row * 18));
        }
        for (int col = 0; col < 9; col++) addSlot(new Slot(inventory, col, 8 + col * 18, 109));
    }

    /** Opens the menu for the Programmer in {@code hand}. */
    public static void open(ServerPlayer player, InteractionHand hand) {
        OpenData data = new OpenData(hand == InteractionHand.OFF_HAND ? 1 : 0);
        MenuProvider provider = new MenuProvider() {
            @Override
            public Component getDisplayName() {
                return player.getItemInHand(hand).getHoverName();
            }

            @Override
            public AbstractContainerMenu createMenu(int id, Inventory inventory, Player p) {
                return new ProgrammerMenu(id, inventory, data);
            }
        };
        ComputeCommon.platform().openMenu(player, provider, data, OpenData.CODEC);
    }

    /** Stores the slot in the held Programmer. A data disc put in is checked like any use of it. */
    private void writeBack() {
        ItemStack programmer = player.getItemInHand(hand);
        if (!programmer.is(ComputeContent.PROGRAMMER.get()) || !(player instanceof ServerPlayer serverPlayer)) return;
        ItemStack disc = slot.getItem(0);
        ItemStack stored = HandheldProgrammerItem.disc(programmer);
        if (disc.is(ComputeContent.DATA_DISC.get()) && !ItemStack.isSameItemSameComponents(disc, stored)) {
            DataDiscItem.takeCustomName(disc);
            DiscRegistry.Claim claim = DiscIds.claim(serverPlayer.getServer(), DataDiscItem.data(disc), null);
            disc.set(ComputeContent.DISC.get(), claim.data());
        }
        LinkCard card = LinkCardItem.card(disc);
        if (card != null && !ItemStack.isSameItemSameComponents(disc, stored)) {
            // A card put in is checked like any use of it: a stale copy becomes a new, unlinked card.
            LinkTable links = LinkCards.get(serverPlayer.getServer());
            DiscRegistry.Claim claim = links.claim(card.identity());
            LinkCards.changed(serverPlayer.getServer());
            disc.set(ComputeContent.LINK_CARD.get(), claim.fresh()
                ? new LinkCard(claim.data().id(), claim.data().stamp(), LinkCard.UNLINKED, java.util.Optional.empty())
                : new LinkCard(card.id(), claim.data().stamp(), card.computer(), card.label()));
        }
        programmer.set(ComputeContent.PROGRAMMER_DISC.get(), disc.copy());
        ProgrammerSessions sessions = ComputeCommon.programmers();
        if (sessions != null) sessions.discChanged(serverPlayer);
    }

    /** The player inventory slot that holds the Programmer itself, which can't be moved meanwhile. */
    private boolean isProgrammerSlot(int slotId) {
        if (hand != InteractionHand.MAIN_HAND || slotId < INVENTORY_START || slotId >= INVENTORY_END) return false;
        Slot s = slots.get(slotId);
        return s.container == player.getInventory() && s.getContainerSlot() == player.getInventory().selected;
    }

    @Override
    public void clicked(int slotId, int button, ClickType type, Player p) {
        if (slotId >= 0 && isProgrammerSlot(slotId)) return;
        if (type == ClickType.SWAP && (hand == InteractionHand.MAIN_HAND ? button == p.getInventory().selected : button == 40)) {
            return;
        }
        super.clicked(slotId, button, type, p);
    }

    @Override
    public ItemStack quickMoveStack(Player p, int index) {
        Slot from = slots.get(index);
        if (!from.hasItem() || isProgrammerSlot(index)) return ItemStack.EMPTY;
        ItemStack stack = from.getItem();
        ItemStack before = stack.copy();
        if (index == DISC_SLOT) {
            if (!moveItemStackTo(stack, INVENTORY_START, INVENTORY_END, true)) return ItemStack.EMPTY;
        } else if (!HandheldProgrammerItem.accepts(stack) || !moveItemStackTo(stack, DISC_SLOT, DISC_SLOT + 1, false)) {
            return ItemStack.EMPTY;
        }
        if (stack.isEmpty()) from.setByPlayer(ItemStack.EMPTY);
        else from.setChanged();
        return before;
    }

    @Override
    public boolean stillValid(Player p) {
        return p.getItemInHand(hand).is(ComputeContent.PROGRAMMER.get());
    }
}
