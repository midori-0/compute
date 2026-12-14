package io.github.midori0.compute.link;

import io.github.midori0.compute.disc.DiscData;
import io.github.midori0.compute.disc.DiscRegistry;
import io.github.midori0.compute.parts.DriveSize;
import io.github.midori0.compute.parts.HardDriveItem;
import net.minecraft.core.HolderLookup;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.nbt.IntArrayTag;
import net.minecraft.nbt.ListTag;
import net.minecraft.nbt.Tag;
import net.minecraft.server.MinecraftServer;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.level.saveddata.SavedData;

import java.util.HashMap;
import java.util.Map;

/** The world's {@link LinkTable}, kept in its saved data. Call on the server thread. */
public final class LinkCards extends SavedData {
    private static final String NAME = "compute_link_cards";
    private static final Factory<LinkCards> FACTORY = new Factory<>(LinkCards::new, LinkCards::load, null);

    private final LinkTable table = new LinkTable();

    private static LinkCards load(CompoundTag tag, HolderLookup.Provider registries) {
        LinkCards cards = new LinkCards();
        LinkTable t = cards.table;
        Map<Integer, DiscRegistry.Entry<Void>> entries = new HashMap<>();
        for (Tag e : tag.getList("Cards", Tag.TAG_COMPOUND)) {
            CompoundTag c = (CompoundTag) e;
            entries.put(c.getInt("Id"), new DiscRegistry.Entry<>(c.getLong("Stamp"), null));
        }
        t.ids().restore(tag.getInt("Next"), entries);
        for (Tag e : tag.getList("Links", Tag.TAG_COMPOUND)) {
            CompoundTag l = (CompoundTag) e;
            if (t.ids().entries().containsKey(l.getInt("Card"))) t.link(l.getInt("Card"), l.getInt("Computer"));
        }
        for (int computer : tag.getIntArray("LinkingOn")) t.linkingOn().add(computer);
        for (Tag e : tag.getList("Drives", Tag.TAG_COMPOUND)) {
            CompoundTag c = (CompoundTag) e;
            t.drives().put(c.getInt("Computer"),
                new LinkTable.Drive(c.getInt("Drive"), new DriveSize(c.getInt("Discs"), c.getInt("Upgrades"))));
        }
        return cards;
    }

    @Override
    public CompoundTag save(CompoundTag tag, HolderLookup.Provider registries) {
        tag.putInt("Next", table.ids().next());
        ListTag cards = new ListTag();
        table.ids().entries().forEach((id, entry) -> {
            CompoundTag c = new CompoundTag();
            c.putInt("Id", id);
            c.putLong("Stamp", entry.stamp());
            cards.add(c);
        });
        tag.put("Cards", cards);
        ListTag links = new ListTag();
        table.links().forEach((card, computer) -> {
            CompoundTag l = new CompoundTag();
            l.putInt("Card", card);
            l.putInt("Computer", computer);
            links.add(l);
        });
        tag.put("Links", links);
        tag.put("LinkingOn", new IntArrayTag(table.linkingOn().stream().mapToInt(Integer::intValue).sorted().toArray()));
        ListTag drives = new ListTag();
        table.drives().forEach((computer, drive) -> {
            CompoundTag c = new CompoundTag();
            c.putInt("Computer", computer);
            c.putInt("Drive", drive.id());
            c.putInt("Discs", drive.size().discs());
            c.putInt("Upgrades", drive.size().upgrades());
            drives.add(c);
        });
        tag.put("Drives", drives);
        return tag;
    }

    /** The world's table. Mark it changed with {@link #changed} after changing it. */
    public static LinkTable get(MinecraftServer server) {
        return data(server).table;
    }

    public static void changed(MinecraftServer server) {
        data(server).setDirty();
    }

    /**
     * Records the hard drive computer {@code computer} has now ({@code drive}, or an empty
     * stack for none), if it uses linking, so Link Cards reach its files while it isn't
     * loaded.
     */
    public static void driveChanged(MinecraftServer server, int computer, ItemStack drive) {
        DiscData data = drive.getItem() instanceof HardDriveItem ? HardDriveItem.data(drive) : null;
        LinkTable.Drive now = data == null ? null : new LinkTable.Drive(data.id(), HardDriveItem.size(drive));
        if (get(server).recordDrive(computer, now)) changed(server);
    }

    private static LinkCards data(MinecraftServer server) {
        return server.overworld().getDataStorage().computeIfAbsent(FACTORY, NAME);
    }
}
