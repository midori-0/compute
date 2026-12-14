package io.github.midori0.compute.cable;

import io.github.midori0.compute.network.OpenRenamePayload;
import io.github.midori0.compute.network.RenameDevicePayload;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.network.chat.Component;
import net.minecraft.network.protocol.common.ClientboundCustomPayloadPacket;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.server.level.ServerPlayer;

/**
 * Players renaming devices: shift-right-clicking a connector with an empty hand opens a box
 * on the client, and the name typed comes back here.
 */
public final class Renaming {
    /** The longest device name. */
    public static final int MAX_LENGTH = 32;

    private Renaming() {
    }

    static void open(ServerPlayer player, CableBlockEntity be, Connector c) {
        if (c.target != Connector.Target.DEVICE || c.name == null) {
            player.displayClientMessage(Component.translatable("message.compute.rename.no_device"), true);
            return;
        }
        OpenRenamePayload payload = new OpenRenamePayload(be.getBlockPos(), c.face.get3DDataValue(), c.name);
        player.connection.send(new ClientboundCustomPayloadPacket(payload));
    }

    /** A name a player typed. Server thread. */
    public static void rename(RenameDevicePayload payload, ServerPlayer player) {
        ServerLevel level = player.serverLevel();
        BlockPos pos = payload.pos();
        if (payload.face() < 0 || payload.face() >= 6 || !level.isLoaded(pos)
            || !player.canInteractWithBlock(pos, 1.0) || !(level.getBlockEntity(pos) instanceof CableBlockEntity be)) {
            return;
        }
        Connector c = be.connector(Direction.from3DDataValue(payload.face()));
        if (c == null || c.target != Connector.Target.DEVICE) return;
        String name = payload.name().strip();
        if (name.length() > MAX_LENGTH || name.chars().anyMatch(Character::isISOControl)) {
            player.displayClientMessage(Component.translatable("message.compute.rename.invalid", MAX_LENGTH), true);
            return;
        }
        if (!LevelCables.of(level).networks().rename(c, name)) {
            player.displayClientMessage(Component.translatable("message.compute.rename.taken", name), true);
            return;
        }
        be.setChanged();
        player.displayClientMessage(Component.translatable("message.compute.rename.done", c.name), true);
    }
}
