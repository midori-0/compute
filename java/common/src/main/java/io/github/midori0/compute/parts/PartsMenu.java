package io.github.midori0.compute.parts;

import com.mojang.datafixers.util.Pair;
import io.github.midori0.compute.Compute;
import io.github.midori0.compute.ComputeCommon;
import io.github.midori0.compute.ComputeContent;
import io.github.midori0.compute.computer.ComputerBlockEntity;
import net.minecraft.core.BlockPos;
import net.minecraft.network.RegistryFriendlyByteBuf;
import net.minecraft.network.chat.Component;
import net.minecraft.network.codec.StreamCodec;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.world.Container;
import net.minecraft.world.MenuProvider;
import net.minecraft.world.SimpleContainer;
import net.minecraft.world.entity.player.Inventory;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.inventory.AbstractContainerMenu;
import net.minecraft.world.inventory.InventoryMenu;
import net.minecraft.world.inventory.Slot;
import net.minecraft.world.item.ItemStack;

/**
 * A computer's parts screen: its hard drive, memory and graphics card slots,
 * and the player's inventory. A Screwdriver opens it while the computer is off, and it
 * closes if the computer turns on, so parts never change under a running program.
 */
public final class PartsMenu extends AbstractContainerMenu {
    /** Which computer's parts are open. */
    public record OpenData(BlockPos pos) {
        public static final StreamCodec<RegistryFriendlyByteBuf, OpenData> CODEC =
            BlockPos.STREAM_CODEC.map(OpenData::new, OpenData::pos).cast();
    }

    /** How far a player may be from the computer and keep its parts open. */
    private static final double MAX_DISTANCE_SQ = 8 * 8;
    /** Where the part slots are on the screen, by slot; the inventory is where vanilla has it. */
    public static final int[] SLOT_X = {44, 80, 116};
    public static final int SLOT_Y = 35;
    public static final int IMAGE_HEIGHT = 166;
    /** The faint outline each part slot shows while empty, by slot. */
    private static final ResourceLocation[] GHOSTS = {
        ResourceLocation.fromNamespaceAndPath(Compute.MOD_ID, "item/empty_slot_hard_drive"),
        ResourceLocation.fromNamespaceAndPath(Compute.MOD_ID, "item/empty_slot_memory"),
        ResourceLocation.fromNamespaceAndPath(Compute.MOD_ID, "item/empty_slot_graphics_card")};
    private static final int INVENTORY_START = Parts.SLOTS;
    private static final int INVENTORY_END = INVENTORY_START + 36;

    private final BlockPos pos;

    /** The client's side: the slots fill in from the server. */
    public PartsMenu(int containerId, Inventory inventory, OpenData data) {
        this(containerId, inventory, new SimpleContainer(Parts.SLOTS), data.pos());
    }

    private PartsMenu(int containerId, Inventory inventory, Container parts, BlockPos pos) {
        super(ComputeContent.PARTS_MENU.get(), containerId);
        this.pos = pos;
        for (int i = 0; i < Parts.SLOTS; i++) {
            int slot = i;
            addSlot(new Slot(parts, slot, SLOT_X[slot], SLOT_Y) {
                @Override
                public boolean mayPlace(ItemStack stack) {
                    return PartSlots.accepts(slot, stack);
                }

                @Override
                public int getMaxStackSize() {
                    return 1;
                }

                @Override
                public Pair<ResourceLocation, ResourceLocation> getNoItemIcon() {
                    return Pair.of(InventoryMenu.BLOCK_ATLAS, GHOSTS[slot]);
                }
            });
        }
        int top = IMAGE_HEIGHT - 82;
        for (int row = 0; row < 3; row++) {
            for (int col = 0; col < 9; col++) addSlot(new Slot(inventory, col + row * 9 + 9, 8 + col * 18, top + row * 18));
        }
        for (int col = 0; col < 9; col++) addSlot(new Slot(inventory, col, 8 + col * 18, top + 58));
    }

    /** Opens a computer's parts for a player. The computer must be off. */
    public static void open(ServerPlayer player, ComputerBlockEntity computer) {
        OpenData data = new OpenData(computer.getBlockPos());
        MenuProvider provider = new MenuProvider() {
            @Override
            public Component getDisplayName() {
                return computer.getBlockState().getBlock().getName();
            }

            @Override
            public AbstractContainerMenu createMenu(int id, Inventory inventory, Player p) {
                return new PartsMenu(id, inventory, computer.parts(), computer.getBlockPos());
            }
        };
        ComputeCommon.platform().openMenu(player, provider, data, OpenData.CODEC);
    }

    @Override
    public ItemStack quickMoveStack(Player player, int index) {
        Slot from = slots.get(index);
        if (!from.hasItem()) return ItemStack.EMPTY;
        ItemStack stack = from.getItem();
        ItemStack before = stack.copy();
        if (index < INVENTORY_START) {
            if (!moveItemStackTo(stack, INVENTORY_START, INVENTORY_END, true)) return ItemStack.EMPTY;
        } else {
            int target = -1;
            for (int i = 0; i < Parts.SLOTS; i++) {
                if (PartSlots.accepts(i, stack) && !slots.get(i).hasItem()) target = i;
            }
            if (target < 0 || !moveItemStackTo(stack, target, target + 1, false)) return ItemStack.EMPTY;
        }
        if (stack.isEmpty()) from.setByPlayer(ItemStack.EMPTY);
        else from.setChanged();
        return before;
    }

    @Override
    public boolean stillValid(Player player) {
        if (player.level().isClientSide) return true;
        return player.level().getBlockEntity(pos) instanceof ComputerBlockEntity be
            && !be.isOn() && player.distanceToSqr(pos.getCenter()) <= MAX_DISTANCE_SQ;
    }
}
