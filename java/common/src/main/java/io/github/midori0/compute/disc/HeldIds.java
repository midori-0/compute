package io.github.midori0.compute.disc;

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
import net.minecraft.world.level.saveddata.SavedData;

import java.util.HashMap;
import java.util.Map;

/**
 * A {@link DiscRegistry} kept in the world's saved data, whose holders are blocks: the IDs
 * of data discs (held by drives) and of hard drives (held by computers). Call on the server
 * thread.
 */
public final class HeldIds extends SavedData {
    private static final Factory<HeldIds> FACTORY = new Factory<>(HeldIds::new, HeldIds::load, null);
    private final DiscRegistry<GlobalPos> registry = new DiscRegistry<>();

    public DiscRegistry<GlobalPos> registry() {
        return registry;
    }

    /** The saved IDs called {@code name}, such as {@code compute_disc_ids}. */
    public static HeldIds get(MinecraftServer server, String name) {
        return server.overworld().getDataStorage().computeIfAbsent(FACTORY, name);
    }

    private static HeldIds load(CompoundTag tag, HolderLookup.Provider registries) {
        HeldIds ids = new HeldIds();
        Map<Integer, DiscRegistry.Entry<GlobalPos>> entries = new HashMap<>();
        for (Tag t : tag.getList("Discs", Tag.TAG_COMPOUND)) {
            CompoundTag e = (CompoundTag) t;
            GlobalPos holder = null;
            ResourceLocation dimension = ResourceLocation.tryParse(e.getString("Dimension"));
            if (e.contains("Pos") && dimension != null) {
                holder = GlobalPos.of(ResourceKey.create(Registries.DIMENSION, dimension), BlockPos.of(e.getLong("Pos")));
            }
            entries.put(e.getInt("Id"), new DiscRegistry.Entry<>(e.getLong("Stamp"), holder));
        }
        ids.registry.restore(tag.getInt("Next"), entries);
        return ids;
    }

    @Override
    public CompoundTag save(CompoundTag tag, HolderLookup.Provider registries) {
        tag.putInt("Next", registry.next());
        ListTag list = new ListTag();
        registry.entries().forEach((id, entry) -> {
            CompoundTag e = new CompoundTag();
            e.putInt("Id", id);
            e.putLong("Stamp", entry.stamp());
            if (entry.holder() != null) {
                e.putString("Dimension", entry.holder().dimension().location().toString());
                e.putLong("Pos", entry.holder().pos().asLong());
            }
            list.add(e);
        });
        // "Discs" for both kinds: the name data discs had before hard drives existed.
        tag.put("Discs", list);
        return tag;
    }
}
