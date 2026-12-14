package io.github.midori0.compute.computer;

import io.github.midori0.compute.ComputeCommon;
import io.github.midori0.compute.ComputeContent;
import io.github.midori0.compute.bridge.ScreenOps;
import io.github.midori0.compute.parts.ComputerSpecs;
import net.minecraft.core.BlockPos;
import net.minecraft.network.RegistryFriendlyByteBuf;
import net.minecraft.network.codec.ByteBufCodecs;
import net.minecraft.network.codec.StreamCodec;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.world.entity.player.Inventory;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.inventory.AbstractContainerMenu;
import net.minecraft.world.item.ItemStack;

import java.util.Set;

/**
 * The menu behind a computer's screen. It has no slots; it exists so the server knows who is
 * looking at which computer, and closes the screen when the player walks away.
 */
public final class ComputerMenu extends AbstractContainerMenu {
    /** How far a player may be from the computer and keep its screen open. */
    private static final double MAX_DISTANCE_SQ = 8 * 8;

    /**
     * What the client needs to show the screen: its size, from the graphics card, and the
     * parts the computer is missing (as {@link ComputerSpecs#mask} bits), whose message the
     * screen shows instead of a program when it couldn't turn on.
     */
    public record OpenData(int computer, int width, int height, BlockPos pos, int state, int missing) {
        public static final StreamCodec<RegistryFriendlyByteBuf, OpenData> CODEC = StreamCodec.composite(
            ByteBufCodecs.VAR_INT, OpenData::computer,
            ByteBufCodecs.VAR_INT, OpenData::width,
            ByteBufCodecs.VAR_INT, OpenData::height,
            BlockPos.STREAM_CODEC, OpenData::pos,
            ByteBufCodecs.VAR_INT, OpenData::state,
            ByteBufCodecs.VAR_INT, OpenData::missing,
            OpenData::new);
    }

    private final OpenData data;

    public ComputerMenu(int containerId, Inventory inventory, OpenData data) {
        super(ComputeContent.COMPUTER_MENU.get(), containerId);
        this.data = data;
    }

    public int computer() {
        return data.computer();
    }

    /** The screen's size in pixels, kept within what a screen can be. */
    public int width() {
        return Math.max(1, Math.min(ScreenOps.MAX_SIZE, data.width()));
    }

    public int height() {
        return Math.max(1, Math.min(ScreenOps.MAX_SIZE, data.height()));
    }

    /** The parts the computer is missing; empty when it is on. */
    public Set<ComputerSpecs.Part> missing() {
        return ComputerSpecs.unmask(data.missing());
    }

    /** The computer's state when the screen opened ({@code Messages.STATE_*}). */
    public int initialState() {
        return data.state();
    }

    @Override
    public ItemStack quickMoveStack(Player player, int slot) {
        return ItemStack.EMPTY;
    }

    @Override
    public boolean stillValid(Player player) {
        if (player.level().isClientSide) return true;
        return player.level().getBlockEntity(data.pos()) instanceof ComputerBlockEntity be
            && be.computerId() == data.computer() && (data.missing() == 0 || !be.isOn())
            && player.distanceToSqr(data.pos().getCenter()) <= MAX_DISTANCE_SQ;
    }

    @Override
    public void removed(Player player) {
        super.removed(player);
        if (player instanceof ServerPlayer serverPlayer) {
            ServerComputers computers = ComputeCommon.computers();
            if (computers != null) computers.removeViewer(data.computer(), serverPlayer);
        }
    }
}
