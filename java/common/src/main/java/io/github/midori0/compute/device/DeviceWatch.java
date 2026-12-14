package io.github.midori0.compute.device;

import io.github.midori0.compute.Compute;
import io.github.midori0.compute.cable.CableNetworks;
import io.github.midori0.compute.cable.Connector;
import net.minecraft.core.BlockPos;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.crafting.CraftingInput;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.block.ChiseledBookShelfBlock;
import net.minecraft.world.level.block.CrafterBlock;
import net.minecraft.world.level.block.LightningRodBlock;
import net.minecraft.world.level.block.SculkSensorBlock;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.entity.CrafterBlockEntity;
import net.minecraft.world.level.block.entity.JukeboxBlockEntity;
import net.minecraft.world.level.block.entity.LecternBlockEntity;
import net.minecraft.world.level.block.entity.SculkSensorBlockEntity;
import net.minecraft.world.level.block.entity.SignBlockEntity;
import net.minecraft.world.level.block.entity.SignText;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.state.properties.SculkSensorPhase;

import java.util.Collections;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.Set;
import java.util.WeakHashMap;
import java.util.function.Function;

/**
 * Sends the events programs hear about their devices: a sculk sensor's
 * vibration, a song ending, lightning striking a rod, a player editing a sign or turning a
 * lectern's page, a book going into or out of a chiseled bookshelf, a crafter crafting, and
 * an inventory's contents changing.
 *
 * <p>Vanilla has no hooks for these, so at the end of each tick this compares the devices on
 * networks with a computer with how they were last tick. A device's first look only takes
 * note. Inventories are compared a share at a time ({@link #INVENTORIES_PER_TICK}), so a
 * busy server isn't slowed: on a network with many, changes are noticed a little later.
 * Server thread.
 */
public final class DeviceWatch {
    /** Inventories compared per tick, across the level. */
    private static final int INVENTORIES_PER_TICK = 64;
    /** Slots read per inventory; a larger inventory is judged by its first ones. */
    private static final int MAX_SLOTS = 2048;

    private static final Set<String> WATCHED_TYPES = Set.of(
        DeviceTypes.SCULK_SENSOR, DeviceTypes.JUKEBOX, DeviceTypes.LIGHTNING_ROD,
        DeviceTypes.SIGN, DeviceTypes.LECTERN, DeviceTypes.CHISELED_BOOKSHELF, DeviceTypes.CRAFTER);

    /**
     * Block entities programs changed this tick, partitioned by level so ticking one
     * dimension does not clear program-change suppression for another dimension.
     */
    private static final Map<Level, Set<BlockEntity>> BY_PROGRAM = new WeakHashMap<>();

    /** What a device was like when last looked at. */
    private static final class Seen {
        boolean sculkActive;
        boolean playing;
        boolean rodPowered;
        boolean crafting;
        SignText frontText;
        SignText backText;
        String[] front;
        String[] back;
        int page = -1;
        int books = -1;
        boolean crafterKnown;
        int crafterInput;
        Object crafted;
        boolean inventoryKnown;
        long inventory;
    }

    private final ServerLevel level;
    private final Map<Connector, Seen> seen = new WeakHashMap<>();
    private long ticks;
    /** How many inventories were watched last tick, which sets how often each is compared. */
    private int inventories;

    public DeviceWatch(ServerLevel level) {
        this.level = level;
    }

    /** A program changed {@code be} (a sign's text, a lectern's page), so no player event comes of it. */
    public static void changedByProgram(BlockEntity be) {
        if (be == null || be.getLevel() == null) return;
        BY_PROGRAM.computeIfAbsent(be.getLevel(), k -> Collections.newSetFromMap(new WeakHashMap<>())).add(be);
    }

    /** Clears all tracked program changes (called when the server stops). */
    public static void clear() {
        BY_PROGRAM.clear();
    }

    /** Whether any of {@code types} requires per-tick block/BE polling in {@link #look}. */
    static boolean needsLook(List<String> types) {
        for (int i = 0, n = types.size(); i < n; i++) {
            if (WATCHED_TYPES.contains(types.get(i))) return true;
        }
        return false;
    }

    /** Looks at {@code devices}, the connectors attached as devices, each on the network {@code networkOf} gives. */
    public void tick(Iterable<Connector> devices, Function<Connector, CableNetworks.Network> networkOf) {
        ticks++;
        Set<BlockEntity> byProgram = BY_PROGRAM.remove(level);
        long period = Math.max(1, (inventories + INVENTORIES_PER_TICK - 1) / INVENTORIES_PER_TICK);
        int watchedInventories = 0;
        for (Connector c : devices) {
            CableNetworks.Network network = networkOf.apply(c);
            if (network == null || !network.hasComputer()) continue;
            List<String> types = c.types();
            boolean watchBlock = needsLook(types);
            boolean watchItems = types.contains(DeviceTypes.INVENTORY);
            if (!watchBlock && !watchItems) continue;
            BlockPos pos = BlockPos.of(c.targetPos());
            if (!level.isLoaded(pos)) continue;
            Seen s = seen.computeIfAbsent(c, k -> new Seen());
            try {
                if (watchBlock) look(c, network, pos, s, byProgram);
                if (watchItems) {
                    watchedInventories++;
                    if ((ticks + (System.identityHashCode(c) & 0x7fffffff)) % period == 0) lookAtItems(c, network, pos, s);
                }
            } catch (RuntimeException e) {
                // Another mod's block misbehaving shouldn't stop the others' events.
                Compute.LOGGER.debug("Watching device {} failed", c.name(), e);
            }
        }
        inventories = watchedInventories;
    }

    private void look(Connector c, CableNetworks.Network network, BlockPos pos, Seen s, Set<BlockEntity> byProgram) {
        List<String> types = c.types();
        BlockState state = null;
        BlockEntity be = null;
        boolean beLoaded = false;
        if (types.contains(DeviceTypes.SCULK_SENSOR)) {
            state = level.getBlockState(pos);
            if (state.hasProperty(SculkSensorBlock.PHASE)) {
                boolean active = state.getValue(SculkSensorBlock.PHASE) == SculkSensorPhase.ACTIVE;
                if (active && !s.sculkActive) {
                    be = level.getBlockEntity(pos);
                    beLoaded = true;
                    if (be instanceof SculkSensorBlockEntity sensor) {
                        DeviceEvents.send(level, network, c, "vibration", (long) sensor.getLastVibrationFrequency());
                    }
                }
                s.sculkActive = active;
            }
        }
        if (types.contains(DeviceTypes.JUKEBOX)) {
            if (!beLoaded) {
                be = level.getBlockEntity(pos);
                beLoaded = true;
            }
            if (be instanceof JukeboxBlockEntity jukebox) {
                boolean playing = jukebox.getSongPlayer().isPlaying();
                // A song that stops with its disc still in has ended; taking the disc out isn't an end.
                if (s.playing && !playing && !jukebox.getTheItem().isEmpty()) {
                    DeviceEvents.send(level, network, c, "jukebox_finished");
                }
                s.playing = playing;
            }
        }
        if (types.contains(DeviceTypes.LIGHTNING_ROD)) {
            if (state == null) state = level.getBlockState(pos);
            if (state.hasProperty(LightningRodBlock.POWERED)) {
                boolean powered = state.getValue(LightningRodBlock.POWERED);
                if (powered && !s.rodPowered) DeviceEvents.send(level, network, c, "lightning");
                s.rodPowered = powered;
            }
        }
        if (types.contains(DeviceTypes.SIGN)) {
            if (!beLoaded) {
                be = level.getBlockEntity(pos);
                beLoaded = true;
            }
            if (be instanceof SignBlockEntity sign) {
                SignText frontText = sign.getFrontText();
                SignText backText = sign.getBackText();
                boolean ours = byProgram != null && byProgram.contains(sign);
                if (s.front == null) {
                    s.front = new String[SignText.LINES];
                    s.back = new String[SignText.LINES];
                    copyLines(frontText, s.front);
                    copyLines(backText, s.back);
                    s.frontText = frontText;
                    s.backText = backText;
                } else {
                    if (frontText != s.frontText) {
                        boolean changed = updateLines(frontText, s.front);
                        s.frontText = frontText;
                        if (changed && !ours) DeviceEvents.send(level, network, c, "sign_edited", "front");
                    }
                    if (backText != s.backText) {
                        boolean changed = updateLines(backText, s.back);
                        s.backText = backText;
                        if (changed && !ours) DeviceEvents.send(level, network, c, "sign_edited", "back");
                    }
                }
            }
        }
        if (types.contains(DeviceTypes.LECTERN)) {
            if (!beLoaded) {
                be = level.getBlockEntity(pos);
                beLoaded = true;
            }
            if (be instanceof LecternBlockEntity lectern) {
                int page = lectern.hasBook() ? lectern.getPage() : -1;
                boolean ours = byProgram != null && byProgram.contains(lectern);
                if (page >= 0 && s.page >= 0 && page != s.page && !ours) {
                    DeviceEvents.send(level, network, c, "page_turned", (long) page);
                }
                s.page = page;
            }
        }
        if (types.contains(DeviceTypes.CHISELED_BOOKSHELF)) {
            if (state == null) state = level.getBlockState(pos);
            if (state.getBlock() instanceof ChiseledBookShelfBlock) {
                int books = 0;
                var slots = ChiseledBookShelfBlock.SLOT_OCCUPIED_PROPERTIES;
                for (int i = 0; i < slots.size(); i++) {
                    if (state.getValue(slots.get(i))) books |= 1 << i;
                }
                if (s.books >= 0) {
                    for (int i = 0; i < slots.size(); i++) {
                        if (((books ^ s.books) >> i & 1) != 0) DeviceEvents.send(level, network, c, "book_changed", (long) i);
                    }
                }
                s.books = books;
            }
        }
        if (types.contains(DeviceTypes.CRAFTER)) {
            if (state == null) state = level.getBlockState(pos);
            if (!beLoaded) {
                be = level.getBlockEntity(pos);
                beLoaded = true;
            }
            if (be instanceof CrafterBlockEntity crafter && state.hasProperty(CrafterBlock.CRAFTING)) {
                boolean crafting = state.getValue(CrafterBlock.CRAFTING);
                if (crafting && !s.crafting) {
                    DeviceEvents.send(level, network, c, "crafted", s.crafted);
                } else if (!crafting) {
                    // What it would craft, worked out again only when its grid changes, so the
                    // event can say what it made once the ingredients are gone.
                    int input = crafterInput(crafter);
                    if (!s.crafterKnown || input != s.crafterInput) {
                        s.crafterKnown = true;
                        s.crafterInput = input;
                        CraftingInput grid = crafter.asCraftInput();
                        ItemStack result = CrafterBlock.getPotentialResults(level, grid)
                            .map(r -> r.value().assemble(grid, level.registryAccess())).orElse(ItemStack.EMPTY);
                        s.crafted = result.isEmpty() ? null
                            : List.of(InventoryMethods.describe(result), InventoryMethods.tags(result.getItem()));
                    }
                }
                s.crafting = crafting;
            }
        }
    }

    /** Compares an inventory's contents with when it was last compared. */
    private void lookAtItems(Connector c, CableNetworks.Network network, BlockPos pos, Seen s) {
        ItemAccess items = Inventories.open(level, pos, c.face().getOpposite());
        if (items == null) return;
        long hash = items.size();
        int n = Math.min(items.size(), MAX_SLOTS);
        for (int i = 0; i < n; i++) {
            ItemStack stack = items.get(i);
            hash = hash * 31 + (stack.isEmpty() ? 0 : ItemStack.hashItemAndComponents(stack) * 31L + stack.getCount());
        }
        if (s.inventoryKnown && hash != s.inventory) DeviceEvents.send(level, network, c, "inventory_changed");
        s.inventory = hash;
        s.inventoryKnown = true;
    }

    private static int crafterInput(CrafterBlockEntity crafter) {
        int hash = 0;
        for (int i = 0; i < crafter.getContainerSize(); i++) {
            ItemStack stack = crafter.getItem(i);
            hash = hash * 31 + (stack.isEmpty() ? 0 : ItemStack.hashItemAndComponents(stack));
            hash = hash * 2 + (crafter.isSlotDisabled(i) ? 1 : 0);
        }
        return hash;
    }

    private static void copyLines(SignText text, String[] dst) {
        for (int i = 0; i < dst.length; i++) dst[i] = text.getMessage(i, false).getString();
    }

    private static boolean updateLines(SignText text, String[] dst) {
        boolean changed = false;
        for (int i = 0; i < dst.length; i++) {
            String line = text.getMessage(i, false).getString();
            if (!Objects.equals(dst[i], line)) {
                dst[i] = line;
                changed = true;
            }
        }
        return changed;
    }
}
