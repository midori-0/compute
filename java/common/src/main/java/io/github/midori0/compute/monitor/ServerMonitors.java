package io.github.midori0.compute.monitor;

import io.github.midori0.compute.ComputeCommon;
import io.github.midori0.compute.bridge.Messages;
import io.github.midori0.compute.bridge.ScreenOps;
import io.github.midori0.compute.bridge.Values;
import io.github.midori0.compute.network.MonitorUpdatePayload;
import io.github.midori0.compute.network.MonitorViewPayload;
import io.github.midori0.compute.vm.VmManager;
import net.minecraft.core.BlockPos;
import net.minecraft.network.protocol.common.ClientboundCustomPayloadPacket;
import net.minecraft.resources.ResourceKey;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.world.level.Level;
import net.minecraft.world.phys.AABB;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;

/**
 * The monitor walls of one server, by the ID that names each one's picture in the VM, and
 * the players looking at them.
 *
 * <p>A wall's ID is given when something first needs it, and kept until the wall changes
 * shape or is broken, even while its chunk is unloaded, so its picture waits in the VM for
 * players to come back. IDs are never given twice while the server runs.
 *
 * <p>Players' games say which walls they have in view; the server checks each is near
 * enough, and tells the VM how many look at each wall, so it sends pictures only for those.
 * A player who starts looking gets nothing until the whole picture comes, which the VM
 * sends at once. Pictures are forwarded from the bridge thread, unchanged; everything else
 * runs on the server thread.
 */
public final class ServerMonitors {
    /** The most walls one player may say they look at. */
    public static final int MAX_VIEWED = MonitorViewPayload.MAX_WALLS;
    /** How much further than the view distance a player may be, as they move between reports. */
    private static final double SLACK = 8;
    /** Ticks between checks that viewers are still near enough. */
    private static final int CHECK_TICKS = 20;

    /** One wall. */
    public static final class Wall {
        private final int id;
        final ResourceKey<Level> dimension;
        final MonitorWalls.Wall shape;
        /** Players looking at it. */
        final Set<ServerPlayer> viewers = ConcurrentHashMap.newKeySet();
        /** Of those, the ones that haven't had a whole picture yet. */
        final Set<ServerPlayer> waiting = ConcurrentHashMap.newKeySet();

        Wall(int id, ResourceKey<Level> dimension, MonitorWalls.Wall shape) {
            this.id = id;
            this.dimension = dimension;
            this.shape = shape;
        }

        public int id() {
            return id;
        }
    }

    private record Key(ResourceKey<Level> dimension, MonitorWalls.Wall shape) {
    }

    private final MinecraftServer server;
    private final VmManager vm;
    private int nextId = 1;
    private final Map<Key, Wall> byKey = new HashMap<>();
    /** Read from the bridge thread too. */
    private final Map<Integer, Wall> byId = new ConcurrentHashMap<>();
    /** The walls each player looks at. */
    private final Map<ServerPlayer, Set<Wall>> watching = new HashMap<>();
    private int ticks;

    public ServerMonitors(MinecraftServer server, VmManager vm) {
        this.server = server;
        this.vm = vm;
    }

    /** The wall {@code be} is part of, given an ID if it has none. */
    public Wall wall(ServerLevel level, MonitorBlockEntity be) {
        Key key = new Key(level.dimension(), MonitorWalls.Wall.of(be));
        Wall wall = byKey.get(key);
        if (wall == null) {
            wall = new Wall(nextId++, key.dimension(), key.shape());
            byKey.put(key, wall);
            byId.put(wall.id, wall);
        }
        return wall;
    }

    /** {@code shape} in {@code level} changed or was broken: its picture goes, and its viewers stop. */
    void gone(ServerLevel level, MonitorWalls.Wall shape) {
        Wall wall = byKey.remove(new Key(level.dimension(), shape));
        if (wall == null) return;
        byId.remove(wall.id);
        for (ServerPlayer player : wall.viewers) {
            Set<Wall> walls = watching.get(player);
            if (walls != null) walls.remove(wall);
        }
        wall.viewers.clear();
        wall.waiting.clear();
        vm.send(Messages.MONITOR_GONE, wall.id, 0, new byte[0]);
    }

    /**
     * The settings changed: every wall's picture is a new size, so each wall is new, and the
     * computers using a loaded one are told.
     */
    public void settingsChanged() {
        List<Wall> walls = new ArrayList<>(byKey.values());
        for (Wall wall : walls) {
            ServerLevel level = server.getLevel(wall.dimension);
            if (level == null) continue;
            gone(level, wall.shape);
            BlockPos origin = wall.shape.origin();
            if (!level.isLoaded(origin) || !(level.getBlockEntity(origin) instanceof MonitorBlockEntity be)) continue;
            // Players get the wall's new ID, and computers its new size.
            level.sendBlockUpdated(origin, be.getBlockState(), be.getBlockState(), 3);
            MonitorWalls.of(level).resized(wall.shape);
        }
    }

    // ---- viewers ----

    /** A player's game says which walls it has in view. */
    public void onView(MonitorViewPayload payload, ServerPlayer player) {
        Set<Wall> now = new HashSet<>();
        for (int id : payload.walls()) {
            Wall wall = byId.get(id);
            if (wall != null && now.size() < MAX_VIEWED && inRange(player, wall, SLACK)) now.add(wall);
        }
        Set<Wall> before = watching.getOrDefault(player, Set.of());
        for (Wall wall : before) {
            if (!now.contains(wall)) stopViewing(wall, player);
        }
        for (Wall wall : now) {
            if (!before.contains(wall)) {
                // Waiting first, so the bridge thread never sends it a change without the picture before it.
                wall.waiting.add(player);
                wall.viewers.add(player);
                sendViewers(wall, true);
            }
        }
        if (now.isEmpty()) watching.remove(player);
        else watching.put(player, now);
    }

    private void stopViewing(Wall wall, ServerPlayer player) {
        wall.viewers.remove(player);
        wall.waiting.remove(player);
        sendViewers(wall, false);
    }

    private void sendViewers(Wall wall, boolean keyframe) {
        vm.send(Messages.MONITOR_VIEW, wall.id, 0, Values.encode(List.of((long) wall.viewers.size(), keyframe)));
    }

    /** Whether {@code player} is in {@code wall}'s level, near enough to see it. */
    private boolean inRange(ServerPlayer player, Wall wall, double slack) {
        if (player.hasDisconnected() || !player.level().dimension().equals(wall.dimension)) return false;
        double range = ComputeCommon.config().monitor().viewDistance() + slack;
        return box(wall.shape).distanceToSqr(player.getEyePosition()) <= range * range;
    }

    /** The space a wall's blocks fill. */
    static AABB box(MonitorWalls.Wall shape) {
        BlockPos far = shape.at(shape.width() - 1, shape.height() - 1);
        return new AABB(shape.origin()).minmax(new AABB(far));
    }

    /** Stops players who left, or went too far, from being sent pictures. Server thread, every tick. */
    public void tick() {
        if (++ticks % CHECK_TICKS != 0) return;
        for (var it = watching.entrySet().iterator(); it.hasNext(); ) {
            var entry = it.next();
            ServerPlayer player = entry.getKey();
            for (var walls = entry.getValue().iterator(); walls.hasNext(); ) {
                Wall wall = walls.next();
                if (!inRange(player, wall, 2 * SLACK)) {
                    walls.remove();
                    stopViewing(wall, player);
                }
            }
            if (entry.getValue().isEmpty()) it.remove();
        }
    }

    /**
     * The VM started again, with no pictures: it is told who looks at each wall, so it sends
     * what programs draw next, and every viewer waits for a whole picture.
     */
    public void vmRestarted() {
        for (Wall wall : byKey.values()) {
            if (wall.viewers.isEmpty()) continue;
            wall.waiting.addAll(wall.viewers);
            sendViewers(wall, true);
        }
    }

    // ---- pictures (bridge thread) ----

    /** Sends a change to wall {@code id}'s picture, as the VM encoded it, to the players looking. */
    public void forward(int id, byte[] payload) {
        Wall wall = byId.get(id);
        if (wall == null || wall.viewers.isEmpty()) return;
        // An update that starts afresh brings anyone up to date; one that doesn't is only
        // for those who have had the picture before it.
        boolean whole = payload.length > 4 && (payload[4] & 0xFF) == ScreenOps.RESET;
        ClientboundCustomPayloadPacket packet = new ClientboundCustomPayloadPacket(new MonitorUpdatePayload(id, payload));
        for (ServerPlayer player : wall.viewers) {
            if (player.hasDisconnected()) continue;
            if (!whole && wall.waiting.contains(player)) continue;
            wall.waiting.remove(player);
            player.connection.send(packet);
        }
    }
}
