package io.github.midori0.compute.parts;

import io.github.midori0.compute.computer.ComputerBlockEntity;
import io.github.midori0.compute.disc.DiscData;
import io.github.midori0.compute.disc.DiscRegistry;
import io.github.midori0.compute.disc.HeldIds;
import net.minecraft.core.GlobalPos;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.level.ServerLevel;

/**
 * The world's {@link DiscRegistry} for hard drives, under the disc rules: the
 * world issues each ID, a copy that another copy was used since becomes a new blank drive,
 * and a drive can't be used while another computer still holds it. Call on the server
 * thread.
 */
public final class DriveIds {
    private static final String NAME = "compute_drive_ids";

    private DriveIds() {
    }

    /**
     * Checks and records a use of a hard drive: going into a computer, or the computer
     * holding it being placed or loaded.
     */
    public static DiscRegistry.Claim claim(MinecraftServer server, DiscData drive, GlobalPos computer) {
        HeldIds ids = HeldIds.get(server, NAME);
        if (ids.registry().isHeldBy(drive, computer)) return new DiscRegistry.Claim(drive, false);
        DiscRegistry.Claim claim = ids.registry().claim(drive, computer, holder -> stillHolds(server, holder, drive));
        ids.setDirty();
        return claim;
    }

    /** Records that the computer at {@code computer} gave up drive {@code id}. */
    public static void release(MinecraftServer server, int id, GlobalPos computer) {
        HeldIds ids = HeldIds.get(server, NAME);
        ids.registry().release(id, computer);
        ids.setDirty();
    }

    /** Whether the computer at {@code where} still holds the drive; one in an unloaded chunk counts. */
    private static boolean stillHolds(MinecraftServer server, GlobalPos where, DiscData drive) {
        ServerLevel level = server.getLevel(where.dimension());
        if (level == null) return false;
        if (!level.isLoaded(where.pos())) return true;
        return level.getBlockEntity(where.pos()) instanceof ComputerBlockEntity be
            && drive != null && be.driveId() == drive.id();
    }
}
