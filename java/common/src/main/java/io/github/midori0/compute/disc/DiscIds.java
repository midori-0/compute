package io.github.midori0.compute.disc;

import net.minecraft.core.GlobalPos;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.level.ServerLevel;

/**
 * The world's {@link DiscRegistry} for data discs: the IDs it issued and which drives hold
 * them. Kept in the world's saved data. Call on the server thread.
 */
public final class DiscIds {
    private static final String NAME = "compute_disc_ids";

    private DiscIds() {
    }

    /**
     * Checks and records a use of a data disc (see {@link DiscRegistry#claim}).
     *
     * @param drive the drive it goes into, or null for a Handheld Programmer
     */
    public static DiscRegistry.Claim claim(MinecraftServer server, DiscData disc, GlobalPos drive) {
        HeldIds ids = HeldIds.get(server, NAME);
        if (ids.registry().isHeldBy(disc, drive)) return new DiscRegistry.Claim(disc, false);
        DiscRegistry.Claim claim = ids.registry().claim(disc, drive, holder -> stillHolds(server, holder, disc));
        ids.setDirty();
        return claim;
    }

    /** Issues the ID of a disc just burned in {@code drive}. */
    public static DiscData issue(MinecraftServer server, GlobalPos drive) {
        HeldIds ids = HeldIds.get(server, NAME);
        DiscData data = ids.registry().issue(drive);
        ids.setDirty();
        return data;
    }

    /** Records that {@code drive} gave up disc {@code id}. */
    public static void release(MinecraftServer server, int id, GlobalPos drive) {
        HeldIds ids = HeldIds.get(server, NAME);
        ids.registry().release(id, drive);
        ids.setDirty();
    }

    /** Whether the drive at {@code where} still holds the disc; a drive in an unloaded chunk counts. */
    private static boolean stillHolds(MinecraftServer server, GlobalPos where, DiscData disc) {
        ServerLevel level = server.getLevel(where.dimension());
        if (level == null) return false;
        if (!level.isLoaded(where.pos())) return true;
        return level.getBlockEntity(where.pos()) instanceof DiscHolder holder
            && disc != null && holder.discId() == disc.id();
    }
}
