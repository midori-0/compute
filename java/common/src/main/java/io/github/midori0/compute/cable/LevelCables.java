package io.github.midori0.compute.cable;

import io.github.midori0.compute.ComputeCommon;
import io.github.midori0.compute.ComputeContent;
import io.github.midori0.compute.computer.ComputerBlockEntity;
import io.github.midori0.compute.computer.ServerComputers;
import io.github.midori0.compute.config.MonitorSettings;
import io.github.midori0.compute.device.DeviceEvents;
import io.github.midori0.compute.device.DeviceTypes;
import io.github.midori0.compute.device.DeviceWatch;
import io.github.midori0.compute.drive.DiscDriveBlockEntity;
import io.github.midori0.compute.monitor.MonitorBlockEntity;
import io.github.midori0.compute.monitor.MonitorWalls;
import io.github.midori0.compute.monitor.ServerMonitors;
import io.github.midori0.compute.redstone.RedstoneInterfaceBlockEntity;
import io.github.midori0.compute.redstone.RedstoneInterfaces;
import it.unimi.dsi.fastutil.longs.Long2ObjectOpenHashMap;
import it.unimi.dsi.fastutil.longs.LongOpenHashSet;
import it.unimi.dsi.fastutil.longs.LongSet;
import net.minecraft.core.BlockPos;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.state.properties.EnumProperty;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collection;
import java.util.Collections;
import java.util.HashSet;
import java.util.IdentityHashMap;
import java.util.LinkedHashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;

/**
 * The cables of one level, joined to the world: the cable block entities register here
 * while they are loaded, and at the end of each tick this looks at what connectors face,
 * updates the plates' lights, and tells running computers what changed.
 *
 * <p>Looking at a block waits for the end of the tick: block entities register while their
 * chunk loads, when their neighbours may not be readable yet. Nothing here loads a chunk;
 * a connector whose block is in an unloaded chunk faces nothing until that chunk loads.
 * Server thread only.
 */
public final class LevelCables {
    private static final Map<ServerLevel, LevelCables> LEVELS = new IdentityHashMap<>();
    private static LevelCables[] snapshot = new LevelCables[0];

    private final ServerLevel level;
    private final CableNetworks networks = new CableNetworks();
    /**
     * Connectors to look at again at the end of the tick, in the order they came, so
     * automatic names follow the order devices were found in. (Connectors are equal only to
     * themselves.)
     */
    private final Set<Connector> toLook = new LinkedHashSet<>();
    /** Connectors by the chunk of the block they face, to look again when it loads or unloads. */
    private final Long2ObjectOpenHashMap<Set<Connector>> byChunk = new Long2ObjectOpenHashMap<>();
    /** Cached list of connectors currently attached as devices, rebuilt only on topology changes. */
    private final List<Connector> activeDevices = new ArrayList<>();
    private boolean devicesDirty = true;
    /** Sends events about the devices on networks with a computer. */
    private final DeviceWatch watch;
    /** Drives whose disc changed since computers were last told. */
    private final Set<DiscDriveBlockEntity> drives = Collections.newSetFromMap(new IdentityHashMap<>());

    private LevelCables(ServerLevel level) {
        this.level = level;
        this.watch = new DeviceWatch(level);
    }

    public static LevelCables of(ServerLevel level) {
        LevelCables existing = LEVELS.get(level);
        if (existing != null) return existing;
        LevelCables created = new LevelCables(level);
        LEVELS.put(level, created);
        snapshot = LEVELS.values().toArray(new LevelCables[0]);
        return created;
    }

    /** Forgets every level; the server is stopping. */
    public static void clear() {
        LEVELS.clear();
        snapshot = new LevelCables[0];
        DeviceWatch.clear();
    }

    /** Brings every level's networks up to date: the end of a server tick. */
    public static void tickAll() {
        for (LevelCables cables : snapshot) cables.tick();
    }

    /**
     * Refreshes {@code DEVICES} on running computers connected to any disc drive holding a
     * ROM disc (called after {@code /reload} updates extracted ROM disc directories).
     */
    public static void refreshRomDrives() {
        for (LevelCables cables : snapshot) cables.refreshRomDrivesInLevel();
    }

    private void refreshRomDrivesInLevel() {
        ServerComputers computers = ComputeCommon.computers();
        if (computers == null || byChunk.isEmpty()) return;
        LongOpenHashSet told = new LongOpenHashSet();
        for (Set<Connector> set : byChunk.values()) {
            for (Connector c : set) {
                if (!c.isDevice() || !c.types.contains(DeviceTypes.DRIVE)) continue;
                BlockPos pos = BlockPos.of(c.targetPos());
                if (!level.isLoaded(pos) || !(level.getBlockEntity(pos) instanceof DiscDriveBlockEntity drive)) continue;
                if (!drive.disc().is(ComputeContent.ROM_DISC.get())) continue;
                CableNetworks.Network n = networkOf(c);
                if (n == null || !n.hasComputer()) continue;
                for (long computer : n.computers()) {
                    if (told.add(computer)) computers.devicesChanged(level, BlockPos.of(computer));
                }
            }
        }
    }

    public static void chunkLoaded(ServerLevel level, ChunkPos chunk) {
        LevelCables cables = LEVELS.get(level);
        if (cables != null) cables.lookInChunk(chunk);
    }

    public static void chunkUnloaded(ServerLevel level, ChunkPos chunk) {
        chunkLoaded(level, chunk);
    }

    public CableNetworks networks() {
        return networks;
    }

    // ---- from the cable block entities ----

    void loaded(CableBlockEntity be) {
        networks.addCable(be.getBlockPos().asLong(), be.connectors());
        for (Connector c : be.connectors()) track(c);
        devicesDirty = true;
    }

    void removed(CableBlockEntity be) {
        networks.removeCable(be.getBlockPos().asLong());
        for (Connector c : be.connectors()) untrack(c);
        devicesDirty = true;
    }

    void connectorAdded(CableBlockEntity be, Connector c) {
        networks.setConnectors(be.getBlockPos().asLong(), be.connectors());
        track(c);
        devicesDirty = true;
    }

    void connectorRemoved(CableBlockEntity be, Connector c) {
        untrack(c);
        networks.setConnectors(be.getBlockPos().asLong(), be.connectors());
        devicesDirty = true;
    }

    void lookAgain(Connector c) {
        toLook.add(c);
    }

    /**
     * An entity that a connector can attach (an item frame) appeared in or left the space
     * at {@code pos}: the connectors facing that space look again.
     */
    public void entityChanged(BlockPos pos) {
        Set<Connector> set = byChunk.get(chunkOf(pos.asLong()));
        if (set == null) return;
        for (Connector c : set) {
            if (c.targetPos() == pos.asLong()) toLook.add(c);
        }
    }

    /** A block next to the cable at {@code pos} changed. */
    void neighborChanged(BlockPos pos, BlockPos from) {
        if (!(level.getBlockEntity(pos) instanceof CableBlockEntity be)) return;
        for (Connector c : be.connectors()) {
            if (c.targetPos() == from.asLong()) toLook.add(c);
        }
    }

    private void track(Connector c) {
        byChunk.computeIfAbsent(chunkOf(c.targetPos()), k -> Collections.newSetFromMap(new IdentityHashMap<>())).add(c);
        toLook.add(c);
    }

    private void untrack(Connector c) {
        long chunk = chunkOf(c.targetPos());
        Set<Connector> set = byChunk.get(chunk);
        if (set != null) {
            set.remove(c);
            if (set.isEmpty()) byChunk.remove(chunk);
        }
        toLook.remove(c);
    }

    private void lookInChunk(ChunkPos chunk) {
        Set<Connector> set = byChunk.get(chunk.toLong());
        if (set != null) toLook.addAll(set);
    }

    private static long chunkOf(long pos) {
        return ChunkPos.asLong(BlockPos.getX(pos) >> 4, BlockPos.getZ(pos) >> 4);
    }

    // ---- the end of each tick ----

    private void tick() {
        // Before the connectors look again, so a drive broken this tick still reaches its computers.
        announceDrives();
        if (!toLook.isEmpty()) {
            List<Connector> look = new ArrayList<>(toLook);
            toLook.clear();
            for (Connector c : look) {
                if (!networks.hasCable(c.cable)) continue;
                lookAt(c);
                networks.update(c);
            }
            devicesDirty = true;
        }
        Set<Connector> changedConnectors = networks.takeChangedConnectors();
        List<CableNetworks.Network> changedNetworks = networks.takeChangedNetworks();
        if (!changedConnectors.isEmpty()) devicesDirty = true;
        Set<Connector> extraChanged = null;
        if (!changedNetworks.isEmpty()) {
            for (CableNetworks.Network n : changedNetworks) {
                if (n.lit != n.hasComputer()) {
                    n.lit = n.hasComputer();
                    if (extraChanged == null) extraChanged = new LinkedHashSet<>(changedConnectors);
                    extraChanged.addAll(networks.connectors(n));
                    // No computer is left to have set its interfaces' outputs.
                    if (!n.lit) RedstoneInterfaces.clear(level, n);
                }
            }
        }
        Set<Connector> toRefresh = extraChanged != null ? extraChanged : changedConnectors;
        if (!toRefresh.isEmpty()) {
            for (Connector c : toRefresh) refresh(c);
        }
        LongSet changedComputers = networks.takeChangedComputers();
        if (!changedComputers.isEmpty()) {
            ServerComputers computers = ComputeCommon.computers();
            if (computers != null) {
                for (long pos : changedComputers) computers.devicesChanged(level, BlockPos.of(pos));
            }
        }
        watch.tick(devices(), this::networkOf);
    }

    /** Every connector attached as a device now. */
    private List<Connector> devices() {
        if (devicesDirty) {
            activeDevices.clear();
            for (Set<Connector> set : byChunk.values()) {
                for (Connector c : set) {
                    if (c.isDevice()) activeDevices.add(c);
                }
            }
            devicesDirty = false;
        }
        return activeDevices;
    }

    /** Works out what {@code c} faces. */
    private void lookAt(Connector c) {
        c.target = Connector.Target.NOTHING;
        c.types = List.of();
        BlockPos pos = BlockPos.of(c.targetPos());
        if (!level.isLoaded(pos)) return;
        BlockState state = level.getBlockState(pos);
        if (state.getBlock() instanceof CableBlock) return;
        ResourceLocation id = BuiltInRegistries.BLOCK.getKey(state.getBlock());
        // Named after its plain form, so a cauldron that fills keeps its name.
        c.blockPath = BuiltInRegistries.BLOCK.getKey(DeviceTypes.baseForm(state.getBlock())).getPath();
        c.block = id.toString();
        BlockEntity be = level.getBlockEntity(pos);
        if (be instanceof ComputerBlockEntity) {
            c.target = Connector.Target.COMPUTER;
            return;
        }
        List<String> types = DeviceTypes.of(level, pos, c.face.getOpposite(), be);
        if (types.isEmpty() && state.canBeReplaced()) {
            // Nothing solid there: perhaps an item frame hangs in the space.
            types = DeviceTypes.ofFrame(level, pos, c.face.getOpposite());
            if (!types.isEmpty()) {
                c.block = DeviceTypes.frameId(level, pos, c.face.getOpposite());
                c.blockPath = ResourceLocation.parse(c.block).getPath();
            }
        }
        if (!types.isEmpty()) {
            c.target = Connector.Target.DEVICE;
            c.types = types;
        }
        if (be instanceof RedstoneInterfaceBlockEntity ri) ri.primeInputs(level);
    }

    /** Saves {@code c}'s name and shows its light. */
    private void refresh(Connector c) {
        BlockPos pos = BlockPos.of(c.cable);
        if (!level.isLoaded(pos) || !(level.getBlockEntity(pos) instanceof CableBlockEntity be)
            || be.connector(c.face) != c) {
            return;
        }
        be.setChanged();
        CableNetworks.Network n = networks.networkAt(c.cable);
        boolean lit = c.enabled && n != null && n.hasComputer();
        BlockState state = level.getBlockState(pos);
        EnumProperty<CableSide> side = CableBlock.SIDES.get(c.face);
        CableSide want = lit ? CableSide.CONNECTOR_LIT : CableSide.CONNECTOR;
        if (state.getBlock() instanceof CableBlock && state.getValue(side).isConnector() && state.getValue(side) != want) {
            level.setBlock(pos, state.setValue(side, want), Block.UPDATE_CLIENTS);
        }
    }

    // ---- for computers ----

    /**
     * The devices the computer at {@code pos} can reach, as a DEVICES payload:
     * {@code [count, [[name, types, block], ...]]}, with an empty list when there are more
     * than {@code limit}. A drive holding a data or ROM disc has the disc after its block
     * (see {@link DiscDriveBlockEntity#mount}); a monitor has None there, then its wall.
     */
    public List<Object> devicesPayload(BlockPos pos, int limit) {
        CableNetworks.Network n = networks.networkAt(pos.asLong());
        List<Object> list = new ArrayList<>();
        int count = n == null ? 0 : n.devices.size();
        if (n != null && count <= limit) {
            for (Connector c : n.devices()) {
                List<Object> disc = disc(c);
                List<Object> wall = wall(c);
                if (wall != null) list.add(Arrays.asList(c.name, c.types, c.block, disc, wall));
                else list.add(disc == null ? List.of(c.name, c.types, c.block) : List.of(c.name, c.types, c.block, disc));
            }
        }
        return List.of(count, list);
    }

    /**
     * The wall of the monitor {@code c} faces, for the computer to draw on, or null:
     * {@code [id, width, height, blocks_wide, blocks_high, line_height]}, its size in pixels
     * and in blocks.
     */
    private List<Object> wall(Connector c) {
        BlockPos pos = BlockPos.of(c.targetPos());
        ServerMonitors monitors = ComputeCommon.monitors();
        if (monitors == null || !c.types.contains(DeviceTypes.MONITOR) || !level.isLoaded(pos)
            || !(level.getBlockEntity(pos) instanceof MonitorBlockEntity be)) {
            return null;
        }
        MonitorWalls.Wall wall = MonitorWalls.Wall.of(be);
        int ppb = ComputeCommon.config().monitor().pixelsPerBlock();
        return List.of((long) monitors.wall(level, be).id(), (long) wall.width() * ppb, (long) wall.height() * ppb,
            (long) wall.width(), (long) wall.height(), (long) MonitorSettings.LINE_HEIGHT);
    }

    /** The disc in the drive {@code c} faces, for the computer to mount, or null. */
    private List<Object> disc(Connector c) {
        BlockPos pos = BlockPos.of(c.targetPos());
        // Reading a block entity in an unloaded chunk would load it.
        if (!c.types.contains(DeviceTypes.DRIVE) || !level.isLoaded(pos)) return null;
        return level.getBlockEntity(pos) instanceof DiscDriveBlockEntity drive ? drive.mount() : null;
    }

    /** The disc in {@code drive} changed: its computers are told at the end of the tick, or around the next device call. */
    public void driveChanged(DiscDriveBlockEntity drive) {
        drives.add(drive);
    }

    /**
     * Tells computers about the drives whose disc changed. Server thread. This runs before
     * and after each device call as well, so a program never hears of a disc from a call
     * before its computer has it mounted.
     */
    public void announceDrives() {
        if (drives.isEmpty()) return;
        List<DiscDriveBlockEntity> changed = new ArrayList<>(drives);
        drives.clear();
        for (DiscDriveBlockEntity drive : changed) drive.announce(level);
    }

    /**
     * The device at {@code pos} changed in a way its computers' device lists show: sends each
     * running computer on its networks the list again, then the {@code events} about it.
     */
    public void deviceChanged(BlockPos pos, List<String> events) {
        ServerComputers computers = ComputeCommon.computers();
        for (Connector c : devicesAt(pos)) {
            CableNetworks.Network n = networkOf(c);
            if (n == null || !n.hasComputer()) continue;
            if (computers != null) {
                for (long computer : n.computers()) computers.devicesChanged(level, BlockPos.of(computer));
            }
            for (String event : events) DeviceEvents.send(level, n, c, event);
        }
    }

    /**
     * The devices at {@code positions} changed in a way their computers' device lists show:
     * sends each running computer on their networks the list again, once, then
     * {@code event} about each of them.
     */
    public void devicesChanged(Collection<BlockPos> positions, String event) {
        ServerComputers computers = ComputeCommon.computers();
        Map<Connector, CableNetworks.Network> devices = attached(positions);
        Set<Long> told = new HashSet<>();
        for (CableNetworks.Network n : devices.values()) {
            if (computers == null) break;
            for (long computer : n.computers()) {
                if (told.add(computer)) computers.devicesChanged(level, BlockPos.of(computer));
            }
        }
        devices.forEach((c, n) -> DeviceEvents.send(level, n, c, event));
    }

    /** Sends event {@code name} with {@code extra} about each device at {@code positions}. */
    public void deviceEvent(Collection<BlockPos> positions, String name, Object... extra) {
        attached(positions).forEach((c, n) -> DeviceEvents.send(level, n, c, name, extra));
    }

    /** The connectors attached as devices to the blocks at {@code positions}, on networks with a computer. */
    private Map<Connector, CableNetworks.Network> attached(Collection<BlockPos> positions) {
        Map<Connector, CableNetworks.Network> out = new LinkedHashMap<>();
        for (BlockPos pos : positions) {
            for (Connector c : devicesAt(pos)) {
                CableNetworks.Network n = networkOf(c);
                if (n != null && n.hasComputer()) out.put(c, n);
            }
        }
        return out;
    }

    /** The connectors attached as devices to the block at {@code pos}. */
    public List<Connector> devicesAt(BlockPos pos) {
        Set<Connector> set = byChunk.get(chunkOf(pos.asLong()));
        if (set == null) return List.of();
        List<Connector> out = new ArrayList<>(1);
        for (Connector c : set) {
            if (c.targetPos() == pos.asLong() && c.isDevice()) out.add(c);
        }
        return out;
    }

    /** The network {@code c}'s cable is on, or null. */
    public CableNetworks.Network networkOf(Connector c) {
        return networks.networkAt(c.cable);
    }

    /** The network of the computer at {@code pos}, or null if it has none. */
    public CableNetworks.Network networkOf(BlockPos computer) {
        return networks.networkAt(computer.asLong());
    }
}
