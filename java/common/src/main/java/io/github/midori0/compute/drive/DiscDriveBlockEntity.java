package io.github.midori0.compute.drive;

import io.github.midori0.compute.ComputeCommon;
import io.github.midori0.compute.ComputeContent;
import io.github.midori0.compute.cable.LevelCables;
import io.github.midori0.compute.disc.DataDiscItem;
import io.github.midori0.compute.disc.DiscData;
import io.github.midori0.compute.disc.DiscHolder;
import io.github.midori0.compute.disc.DiscIds;
import io.github.midori0.compute.disc.DiscRegistry;
import io.github.midori0.compute.disc.RomDiscItem;
import io.github.midori0.compute.disc.RomDiscs;
import io.github.midori0.compute.programmer.ProgrammerSessions;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.GlobalPos;
import net.minecraft.core.HolderLookup;
import net.minecraft.core.dispenser.DefaultDispenseItemBehavior;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.core.registries.Registries;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.TickTask;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.tags.TagKey;
import net.minecraft.world.Container;
import net.minecraft.world.WorldlyContainer;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.phys.Vec3;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Objects;

/**
 * A disc drive's one slot. It takes a data disc, a ROM disc, or any music disc
 * (to burn), from players and hoppers alike.
 *
 * <p>A data disc's ID is checked when the disc goes in, and again when the drive loads, so
 * a copy of a drive block can't share the disc its original holds (see
 * {@link DiscRegistry}). Computers reach the drive as a device, added with the cables, and
 * mount the disc in it at {@code /discs/<drive name>}.
 *
 * <p>Computers hear of a change of disc when {@link LevelCables} next tells them, at the end
 * of the tick or around a device call. A hopper that can't take the disc puts it straight
 * back, so a disc that comes out and goes back in before then hasn't changed for them, and
 * a burn goes on.
 */
public final class DiscDriveBlockEntity extends BlockEntity implements WorldlyContainer, DiscHolder {
    /** Items tagged as music discs, modded ones included. */
    public static final TagKey<Item> MUSIC_DISCS =
        TagKey.create(Registries.ITEM, ResourceLocation.fromNamespaceAndPath("c", "music_discs"));
    private static final int[] SLOTS = {0};
    /** Burns whose end programs may still ask about, the latest last. */
    private static final int OUTCOMES_KEPT = 4;

    private ItemStack disc = ItemStack.EMPTY;
    /** Ticks of burning left, or 0 when not burning. */
    private int burnLeft;
    /** What the disc being burned was (see {@link #key}), so taking it out is noticed. */
    private String burnKey;
    /** How many burns this drive has started: the number of the latest. */
    private int burns;
    /** How recent burns ended: true when done, false when the disc came out first. */
    private final Map<Integer, Boolean> outcomes = new LinkedHashMap<>() {
        @Override
        protected boolean removeEldestEntry(Map.Entry<Integer, Boolean> eldest) {
            return size() > OUTCOMES_KEPT;
        }
    };
    /** What computers were last told the drive holds (see {@link #key}). */
    private String announced;
    /** The disc a burn just made, which computers learn of without an event, or null. */
    private String burnedKey;

    public DiscDriveBlockEntity(BlockPos pos, BlockState state) {
        super(ComputeContent.DISC_DRIVE_BLOCK_ENTITY.get(), pos, state);
    }

    /** Whether a drive takes this item. */
    public static boolean accepts(ItemStack stack) {
        return stack.is(ComputeContent.DATA_DISC.get()) || stack.is(ComputeContent.ROM_DISC.get())
            || stack.is(MUSIC_DISCS);
    }

    /** What the drive holds (do not change it). */
    public ItemStack disc() {
        return disc;
    }

    @Override
    public int discId() {
        DiscData data = disc.is(ComputeContent.DATA_DISC.get()) ? DataDiscItem.data(disc) : null;
        return data == null ? -1 : data.id();
    }

    /** Whether a music disc in the drive is being burned. */
    public boolean burning() {
        return burnLeft > 0;
    }

    /** Puts in or takes out the drive's item, keeping the world's disc records and the light right. */
    private void change(ItemStack next) {
        ItemStack old = disc;
        disc = next;
        if (level instanceof ServerLevel serverLevel) {
            int oldId = old.is(ComputeContent.DATA_DISC.get()) && DataDiscItem.data(old) != null ? DataDiscItem.data(old).id() : -1;
            if (oldId >= 0 && oldId != discId()) DiscIds.release(serverLevel.getServer(), oldId, here());
            if (!old.isEmpty() && !disc.isEmpty() && old != disc) {
                // A Container may replace its stack in place (a hopper); treat as a new disc.
                claim(serverLevel);
            } else if (old.isEmpty() && !disc.isEmpty()) {
                claim(serverLevel);
            }
            showLight(serverLevel);
            if (serverLevel.getServer().isSameThread()) LevelCables.of(serverLevel).driveChanged(this);
        }
        setChanged();
    }

    /** Sets the light on the front from what the drive holds. */
    private void showLight(ServerLevel level) {
        DriveLight light = disc.isEmpty() ? DriveLight.OFF
            : burnLeft > 0 && Objects.equals(key(disc), burnKey) ? DriveLight.BURNING : DriveLight.DISC;
        // The block as it is now: when a drive is broken, its disc comes out after the block has gone.
        BlockState state = level.getBlockState(worldPosition);
        if (state.getBlock() instanceof DiscDriveBlock && state.getValue(DiscDriveBlock.LIGHT) != light) {
            level.setBlock(worldPosition, state.setValue(DiscDriveBlock.LIGHT, light), Block.UPDATE_ALL);
        }
    }

    /**
     * Checks the data disc's ID, giving it a new one (and a blank disc) if it isn't its to
     * keep. Returns whether the disc stack changed.
     */
    private boolean claim(ServerLevel level) {
        if (!disc.is(ComputeContent.DATA_DISC.get())) return false;
        boolean renamed = DataDiscItem.takeCustomName(disc);
        DiscData before = DataDiscItem.data(disc);
        DiscRegistry.Claim claim = DiscIds.claim(level.getServer(), before, here());
        if (claim.data().equals(before)) return renamed;
        disc.set(ComputeContent.DISC.get(), claim.data());
        return true;
    }

    private GlobalPos here() {
        return GlobalPos.of(level.dimension(), worldPosition);
    }

    /** Puts a disc in (server thread). The drive must be empty and take the item. */
    public void insert(ItemStack stack) {
        if (disc.isEmpty() && accepts(stack)) change(stack.copyWithCount(1));
    }

    /** Takes the drive's item out (server thread). */
    public ItemStack take() {
        ItemStack out = disc;
        if (!out.isEmpty()) change(ItemStack.EMPTY);
        return out;
    }

    /** Drops the drive's item out of its front, as a dropper would. Does nothing when it is empty. */
    public void eject(ServerLevel level) {
        Direction facing = getBlockState().getValue(DiscDriveBlock.FACING);
        ItemStack out = take();
        if (out.isEmpty()) return;
        DefaultDispenseItemBehavior.spawnItem(level, out, 1, facing, Vec3.atCenterOf(worldPosition).relative(facing, 0.7));
    }

    // ---- for computers ----

    /**
     * What computers tell discs apart by: a data disc's ID, a ROM disc's name, or else the
     * item. Null when empty.
     */
    private static String key(ItemStack stack) {
        if (stack.isEmpty()) return null;
        if (stack.is(ComputeContent.DATA_DISC.get())) {
            DiscData data = DataDiscItem.data(stack);
            return data == null ? "data" : "data:" + data.id();
        }
        if (stack.is(ComputeContent.ROM_DISC.get())) return "rom:" + RomDiscItem.romId(stack);
        return BuiltInRegistries.ITEM.getKey(stack.getItem()).toString();
    }

    /**
     * The disc for computers to mount, as a DEVICES payload's {@code [root, capacity,
     * read_only]}, or null when the drive holds no data or ROM disc.
     */
    public List<Object> mount() {
        if (disc.is(ComputeContent.DATA_DISC.get())) {
            DiscData data = DataDiscItem.data(disc);
            ProgrammerSessions discs = ComputeCommon.programmers();
            if (data == null || discs == null) return null;
            return List.of(discs.discDir(data.id()).toString(), DataDiscItem.serverCapacity(disc), false);
        }
        RomDiscs.RomDisc rom = rom();
        return rom == null ? null : List.of(rom.dir().toAbsolutePath().normalize().toString(), rom.size(), true);
    }

    /** The ROM disc in the drive, or null if it holds none or its data pack is gone. */
    public RomDiscs.RomDisc rom() {
        return disc.is(ComputeContent.ROM_DISC.get()) ? ComputeCommon.romDisc(RomDiscItem.romId(disc)) : null;
    }

    /** {@code [id, label]} of the disc in the drive, the ID None for a ROM disc, or null for no such disc. */
    public List<Object> describeDisc() {
        if (disc.is(ComputeContent.DATA_DISC.get())) {
            DiscData data = DataDiscItem.data(disc);
            return data == null ? null : Arrays.asList((long) data.id(), DataDiscItem.label(disc));
        }
        RomDiscs.RomDisc rom = rom();
        return rom == null ? null : Arrays.asList(null, rom.info().label());
    }

    /** Sets the data disc's label, or removes it for null. */
    public void setLabel(String label) {
        if (label == null) disc.remove(ComputeContent.DISC_LABEL.get());
        else disc.set(ComputeContent.DISC_LABEL.get(), label);
        setChanged();
    }

    /** Starts burning the music disc in the drive and returns the burn's number. The caller checks that it may. */
    public int startBurn(ServerLevel level) {
        burnLeft = Math.max(1, (int) Math.ceil(ComputeCommon.config().disc().burnSeconds() * 20));
        burnKey = key(disc);
        burns++;
        BurningDrives.add(this);
        showLight(level);
        setChanged();
        return burns;
    }

    /** Seconds left of burn {@code number}, 0 once it is done, or null if its disc came out or it is forgotten. */
    public Double burnSecondsLeft(int number) {
        if (number == burns && burnLeft > 0) return burnLeft / 20.0;
        return Boolean.TRUE.equals(outcomes.get(number)) ? 0.0 : null;
    }

    /** Burns for one tick (see {@link BurningDrives}), and says whether the drive still burns. */
    boolean tickBurn() {
        if (isRemoved() || burnLeft <= 0 || !(level instanceof ServerLevel serverLevel)) return false;
        // A burn whose disc came out waits for computers to be told, which ends it.
        if (!Objects.equals(key(disc), burnKey)) return true;
        if (--burnLeft > 0) return true;
        finishBurn(serverLevel);
        return false;
    }

    /** Turns the music disc into a blank data disc with an ID of its own. */
    private void finishBurn(ServerLevel level) {
        ItemStack burned = new ItemStack(ComputeContent.DATA_DISC.get());
        burned.set(ComputeContent.BURNED_FROM.get(), BuiltInRegistries.ITEM.getKey(disc.getItem()));
        burned.set(ComputeContent.DISC.get(), DiscIds.issue(level.getServer(), here()));
        disc = burned;
        burnKey = null;
        burnedKey = key(burned);
        outcomes.put(burns, true);
        showLight(level);
        LevelCables.of(level).driveChanged(this);
        setChanged();
    }

    /**
     * Tells the computers that reach the drive what changed in it since they were last
     * told: their device lists again, so they mount or unmount the disc, then
     * {@code disc_removed} and {@code disc_inserted}. A burn whose disc came out ends here.
     * Server thread.
     */
    public void announce(ServerLevel level) {
        String now = key(disc);
        if (burnLeft > 0 && !Objects.equals(now, burnKey)) {
            burnLeft = 0;
            burnKey = null;
            outcomes.put(burns, false);
            if (!isRemoved()) showLight(level);
            setChanged();
        }
        // A burn changes what the disc is, not which disc it is: no event comes of it.
        String before = burnedKey != null ? burnedKey : announced;
        burnedKey = null;
        if (Objects.equals(now, announced)) return;
        announced = now;
        List<String> events = new ArrayList<>(2);
        if (!Objects.equals(now, before)) {
            if (before != null) events.add("disc_removed");
            if (now != null) events.add("disc_inserted");
        }
        LevelCables.of(level).deviceChanged(worldPosition, events);
    }

    @Override
    public void clearRemoved() {
        super.clearRemoved();
        // Computers find the drive as it is now when the connectors next look at it.
        announced = key(disc);
        // Loaded or placed with a disc in it: check it as if it had just gone in. That waits
        // for a task, as the chunk may still be loading, and marking it changed would wait
        // for the chunk, which waits for this.
        if (level instanceof ServerLevel serverLevel && !disc.isEmpty()) {
            MinecraftServer server = serverLevel.getServer();
            server.tell(new TickTask(server.getTickCount(), () -> {
                if (isRemoved() || disc.isEmpty()) return;
                if (claim(serverLevel)) {
                    LevelCables.of(serverLevel).driveChanged(this);
                    setChanged();
                }
                if (burnLeft > 0) BurningDrives.add(this);
            }));
        }
    }

    @Override
    protected void loadAdditional(CompoundTag tag, HolderLookup.Provider registries) {
        super.loadAdditional(tag, registries);
        disc = tag.contains("Disc") ? ItemStack.parseOptional(registries, tag.getCompound("Disc")) : ItemStack.EMPTY;
        burnLeft = tag.getInt("BurnLeft");
        burnKey = burnLeft > 0 ? key(disc) : null;
        burns = tag.getInt("Burns");
    }

    @Override
    protected void saveAdditional(CompoundTag tag, HolderLookup.Provider registries) {
        super.saveAdditional(tag, registries);
        if (!disc.isEmpty()) tag.put("Disc", disc.save(registries));
        if (burnLeft > 0) tag.putInt("BurnLeft", burnLeft);
        if (burns > 0) tag.putInt("Burns", burns);
    }

    // ---- Container, for hoppers ----

    @Override
    public int getContainerSize() {
        return 1;
    }

    @Override
    public boolean isEmpty() {
        return disc.isEmpty();
    }

    @Override
    public ItemStack getItem(int slot) {
        return slot == 0 ? disc : ItemStack.EMPTY;
    }

    @Override
    public ItemStack removeItem(int slot, int amount) {
        return slot == 0 && amount > 0 ? take() : ItemStack.EMPTY;
    }

    @Override
    public ItemStack removeItemNoUpdate(int slot) {
        return removeItem(slot, 1);
    }

    @Override
    public void setItem(int slot, ItemStack stack) {
        if (slot != 0) return;
        change(stack.isEmpty() ? ItemStack.EMPTY : stack.copyWithCount(1));
    }

    @Override
    public int getMaxStackSize() {
        return 1;
    }

    @Override
    public boolean canPlaceItem(int slot, ItemStack stack) {
        return slot == 0 && disc.isEmpty() && accepts(stack);
    }

    @Override
    public boolean stillValid(Player player) {
        return Container.stillValidBlockEntity(this, player);
    }

    @Override
    public void clearContent() {
        take();
    }

    @Override
    public int[] getSlotsForFace(Direction side) {
        return SLOTS;
    }

    @Override
    public boolean canPlaceItemThroughFace(int slot, ItemStack stack, Direction side) {
        return canPlaceItem(slot, stack);
    }

    @Override
    public boolean canTakeItemThroughFace(int slot, ItemStack stack, Direction side) {
        return slot == 0;
    }
}
