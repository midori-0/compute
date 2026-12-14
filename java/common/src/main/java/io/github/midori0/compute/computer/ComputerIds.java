package io.github.midori0.compute.computer;

import net.minecraft.core.BlockPos;
import net.minecraft.core.GlobalPos;
import net.minecraft.core.HolderLookup;
import net.minecraft.core.registries.Registries;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.nbt.ListTag;
import net.minecraft.nbt.Tag;
import net.minecraft.resources.ResourceKey;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.level.saveddata.SavedData;

import java.util.HashMap;
import java.util.Map;

/**
 * Hands out computer IDs, unique per world, and records where each placed computer is, so
 * that an ID can't be forged or copied onto a second computer. Kept in the world's saved
 * data. Call on the server thread.
 */
public final class ComputerIds extends SavedData {
    private static final String NAME = "compute_computer_ids";
    private static final Factory<ComputerIds> FACTORY = new Factory<>(ComputerIds::new, ComputerIds::load, null);

    private int next;
    private final Map<Integer, GlobalPos> placed = new HashMap<>();

    private static ComputerIds load(CompoundTag tag, HolderLookup.Provider registries) {
        ComputerIds ids = new ComputerIds();
        ids.next = tag.getInt("Next");
        for (Tag t : tag.getList("Placed", Tag.TAG_COMPOUND)) {
            CompoundTag entry = (CompoundTag) t;
            ResourceLocation dimension = ResourceLocation.tryParse(entry.getString("Dimension"));
            if (dimension == null) continue;
            ids.placed.put(entry.getInt("Id"), GlobalPos.of(ResourceKey.create(Registries.DIMENSION, dimension),
                BlockPos.of(entry.getLong("Pos"))));
        }
        return ids;
    }

    @Override
    public CompoundTag save(CompoundTag tag, HolderLookup.Provider registries) {
        tag.putInt("Next", next);
        ListTag list = new ListTag();
        placed.forEach((id, where) -> {
            CompoundTag entry = new CompoundTag();
            entry.putInt("Id", id);
            entry.putString("Dimension", where.dimension().location().toString());
            entry.putLong("Pos", where.pos().asLong());
            list.add(entry);
        });
        tag.put("Placed", list);
        return tag;
    }

    private static ComputerIds get(MinecraftServer server) {
        return server.overworld().getDataStorage().computeIfAbsent(FACTORY, NAME);
    }

    /** A new ID for the computer at {@code pos}. */
    public static int issue(ServerLevel level, BlockPos pos) {
        ComputerIds ids = get(level.getServer());
        int id = ids.next++;
        ids.placed.put(id, GlobalPos.of(level.dimension(), pos));
        ids.setDirty();
        return id;
    }

    /**
     * Records that the computer at {@code pos} has ID {@code id}, if it may: this world
     * issued the ID, and no other computer that still exists has it. A computer in an
     * unloaded chunk counts as existing.
     *
     * @return {@code false} if the computer must get a new ID instead
     */
    public static boolean claim(ServerLevel level, BlockPos pos, int id) {
        ComputerIds ids = get(level.getServer());
        if (id < 0 || id >= ids.next) return false;
        GlobalPos here = GlobalPos.of(level.dimension(), pos);
        GlobalPos there = ids.placed.get(id);
        if (there != null && !there.equals(here)) {
            ServerLevel other = level.getServer().getLevel(there.dimension());
            if (other != null && (!other.isLoaded(there.pos())
                || other.getBlockEntity(there.pos()) instanceof ComputerBlockEntity be && be.computerId() == id)) {
                return false;
            }
        }
        if (!here.equals(there)) {
            ids.placed.put(id, here);
            ids.setDirty();
        }
        return true;
    }

    /** Where the computer with ID {@code id} is placed, or null if it isn't (it is an item, or gone). */
    public static GlobalPos placed(MinecraftServer server, int id) {
        return get(server).placed.get(id);
    }

    /** Forgets the computer with ID {@code id} at {@code pos}, which was broken. */
    public static void release(ServerLevel level, BlockPos pos, int id) {
        ComputerIds ids = get(level.getServer());
        if (ids.placed.remove(id, GlobalPos.of(level.dimension(), pos))) ids.setDirty();
    }
}
