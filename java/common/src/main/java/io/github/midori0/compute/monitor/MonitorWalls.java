package io.github.midori0.compute.monitor;

import io.github.midori0.compute.ComputeCommon;
import io.github.midori0.compute.cable.LevelCables;
import io.github.midori0.compute.config.MonitorSettings;
import io.github.midori0.compute.monitor.WallTiling.Cell;
import io.github.midori0.compute.monitor.WallTiling.Rect;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.FrontAndTop;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockState;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.HashSet;
import java.util.IdentityHashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;

/**
 * The monitor walls of one level. Monitors placed side by side with the same
 * orientation, on a wall, the floor or the ceiling, join into walls by themselves, at most as
 * large as the server allows; breaking one splits its wall into the largest rectangles left.
 *
 * <p>Monitors placed and broken during a tick are dealt with at its end, when every block
 * entity is in place: a placed monitor joins the walls beside it, and those blocks are cut
 * into walls again. A wall that comes out the same as before stays as it was. Any other is
 * new: its picture starts empty, under a new ID, and the computers using it are told
 * ({@code monitor_resized}). Server thread only.
 */
public final class MonitorWalls {
    private static final Map<ServerLevel, MonitorWalls> LEVELS = new IdentityHashMap<>();

    private final ServerLevel level;
    /** Monitors placed this tick. */
    private final Set<BlockPos> placed = new LinkedHashSet<>();
    /** Walls a monitor was broken out of this tick. */
    private final Set<Wall> broken = new LinkedHashSet<>();

    /** A wall: its top left block, its orientation (see {@link MonitorBlock}), and its size in blocks. */
    public record Wall(BlockPos origin, FrontAndTop orientation, int width, int height) {
        public static Wall of(MonitorBlockEntity be) {
            return new Wall(be.origin(), be.orientation(), be.width(), be.height());
        }

        /** Its block at column {@code col} and row {@code row}. */
        public BlockPos at(int col, int row) {
            return MonitorBlock.offset(origin, orientation, col, row);
        }

        public List<BlockPos> blocks() {
            List<BlockPos> out = new ArrayList<>(width * height);
            for (int row = 0; row < height; row++) {
                for (int col = 0; col < width; col++) out.add(at(col, row));
            }
            return out;
        }
    }

    private MonitorWalls(ServerLevel level) {
        this.level = level;
    }

    public static MonitorWalls of(ServerLevel level) {
        return LEVELS.computeIfAbsent(level, MonitorWalls::new);
    }

    /** Forgets every level; the server is stopping. */
    public static void clear() {
        LEVELS.clear();
    }

    /** Forms the walls changed this tick, in every level: the end of a server tick, before cables look at them. */
    public static void tickAll() {
        if (LEVELS.isEmpty()) return;
        List<MonitorWalls> dirty = null;
        for (MonitorWalls walls : LEVELS.values()) {
            if (!walls.placed.isEmpty() || !walls.broken.isEmpty()) {
                if (dirty == null) dirty = new ArrayList<>(1);
                dirty.add(walls);
            }
        }
        if (dirty != null) {
            for (MonitorWalls walls : dirty) walls.tick();
        }
    }

    void placed(BlockPos pos) {
        placed.add(pos.immutable());
    }

    void broken(MonitorBlockEntity be) {
        broken.add(Wall.of(be));
        placed.remove(be.getBlockPos());
    }

    private void tick() {
        if (placed.isEmpty() && broken.isEmpty()) return;
        MonitorSettings settings = ComputeCommon.config().monitor();
        Set<Wall> formed = new LinkedHashSet<>();
        for (Wall wall : List.copyOf(broken)) {
            // Its blocks still standing and still part of it: another may have gone this tick too.
            List<BlockPos> left = new ArrayList<>();
            for (BlockPos pos : wall.blocks()) {
                MonitorBlockEntity be = monitor(pos, wall.orientation());
                if (be != null && Wall.of(be).equals(wall)) left.add(pos);
            }
            gone(wall);
            reform(wall.orientation(), left, Set.of(), settings, formed);
        }
        broken.clear();
        for (BlockPos pos : List.copyOf(placed)) {
            MonitorBlockEntity be = monitor(pos, null);
            if (be == null) continue;
            FrontAndTop orientation = be.orientation();
            // The new monitor, and every wall beside it.
            Set<Wall> joining = new LinkedHashSet<>();
            joining.add(Wall.of(be));
            Direction right = MonitorBlock.right(orientation), down = MonitorBlock.down(orientation);
            for (Direction side : new Direction[]{down.getOpposite(), down, right, right.getOpposite()}) {
                MonitorBlockEntity next = monitor(pos.relative(side), orientation);
                if (next != null) joining.add(Wall.of(next));
            }
            List<BlockPos> blocks = new ArrayList<>();
            for (Wall w : joining) {
                for (BlockPos p : w.blocks()) {
                    MonitorBlockEntity m = monitor(p, orientation);
                    if (m != null && (Wall.of(m).equals(w) || p.equals(pos))) blocks.add(p);
                }
            }
            reform(orientation, blocks, joining, settings, formed);
        }
        placed.clear();
        // The new walls' devices, but for walls merged into others later in the tick: their
        // computers get the new walls, then the event.
        Set<BlockPos> resized = new HashSet<>();
        for (Wall wall : formed) {
            if (isWhole(wall)) resized.addAll(wall.blocks());
        }
        if (!resized.isEmpty()) LevelCables.of(level).devicesChanged(resized, "monitor_resized");
    }

    /**
     * {@code wall} is no more: its picture goes. Told at once, so a wall formed later in the
     * tick with the same blocks is a new one, with a new ID.
     */
    private void gone(Wall wall) {
        ServerMonitors monitors = ComputeCommon.monitors();
        if (monitors != null) monitors.gone(level, wall);
    }

    /**
     * Cuts {@code blocks}, monitors of orientation {@code orientation} in one plane, into walls. Of the
     * walls {@code before} they were, those that come out the same stay, and the rest are
     * gone. The walls made are added to {@code formed}.
     */
    private void reform(FrontAndTop orientation, List<BlockPos> blocks, Set<Wall> before, MonitorSettings settings,
                        Set<Wall> formed) {
        if (blocks.isEmpty()) return;
        BlockPos ref = blocks.getFirst();
        Direction right = MonitorBlock.right(orientation), down = MonitorBlock.down(orientation);
        Map<Cell, BlockPos> cells = new HashMap<>();
        for (BlockPos pos : blocks) cells.put(new Cell(along(ref, pos, right), along(ref, pos, down)), pos);
        Set<Wall> kept = new HashSet<>();
        for (Rect rect : WallTiling.tile(cells.keySet(), settings.maxWidth(), settings.maxHeight())) {
            Wall wall = new Wall(cells.get(new Cell(rect.col(), rect.row())), orientation, rect.width(), rect.height());
            if (before.contains(wall) && isWhole(wall)) {
                kept.add(wall);
                continue;
            }
            form(wall);
            formed.add(wall);
        }
        for (Wall w : before) {
            if (!kept.contains(w)) gone(w);
        }
    }

    /** How many blocks along {@code d} {@code to} is from {@code from}. */
    private static int along(BlockPos from, BlockPos to, Direction d) {
        return (to.getX() - from.getX()) * d.getStepX() + (to.getY() - from.getY()) * d.getStepY()
            + (to.getZ() - from.getZ()) * d.getStepZ();
    }

    /** Whether every block of {@code wall} is a monitor that knows it is part of it. */
    private boolean isWhole(Wall wall) {
        for (BlockPos pos : wall.blocks()) {
            MonitorBlockEntity be = monitor(pos, wall.orientation());
            if (be == null || !Wall.of(be).equals(wall)) return false;
        }
        return true;
    }

    /** Makes {@code wall}'s blocks one wall, with the bezel round its outside. */
    private void form(Wall wall) {
        for (int row = 0; row < wall.height(); row++) {
            for (int col = 0; col < wall.width(); col++) {
                BlockPos pos = wall.at(col, row);
                MonitorBlockEntity be = monitor(pos, wall.orientation());
                if (be == null) continue;
                BlockState state = level.getBlockState(pos);
                BlockState edged = state.setValue(MonitorBlock.TOP, row == 0)
                    .setValue(MonitorBlock.BOTTOM, row == wall.height() - 1)
                    .setValue(MonitorBlock.LEFT, col == 0)
                    .setValue(MonitorBlock.RIGHT, col == wall.width() - 1);
                if (edged != state) level.setBlock(pos, edged, Block.UPDATE_CLIENTS);
                be.setWall(col, row, wall.width(), wall.height());
            }
        }
    }

    /**
     * The monitor at {@code pos}, if it is loaded and has orientation {@code orientation}
     * (any if null). Reading a block in an unloaded chunk would load it.
     */
    private MonitorBlockEntity monitor(BlockPos pos, FrontAndTop orientation) {
        if (!level.isLoaded(pos) || !(level.getBlockEntity(pos) instanceof MonitorBlockEntity be)) return null;
        return orientation == null || be.orientation() == orientation ? be : null;
    }

    /** {@code wall} has a new ID and size in pixels: the computers using it get them, then the event. */
    void resized(Wall wall) {
        LevelCables.of(level).devicesChanged(wall.blocks(), "monitor_resized");
    }

    // ---- touch ----

    /**
     * {@code player} touched {@code be}'s wall at {@code u}, {@code v}, in blocks from its top
     * left: the computers using the wall get {@code monitor_touched} with the pixel touched.
     * A touch on the bezel touches nothing.
     */
    void touched(MonitorBlockEntity be, double u, double v, ServerPlayer player) {
        Wall wall = Wall.of(be);
        int ppb = ComputeCommon.config().monitor().pixelsPerBlock();
        double inner = MonitorBlock.BEZEL;
        int x = (int) Math.floor((u - inner) / (wall.width() - 2 * inner) * wall.width() * ppb);
        int y = (int) Math.floor((v - inner) / (wall.height() - 2 * inner) * wall.height() * ppb);
        if (x < 0 || y < 0 || x >= wall.width() * ppb || y >= wall.height() * ppb) return;
        LevelCables.of(level).deviceEvent(wall.blocks(), "monitor_touched", (long) x, (long) y,
            player.getGameProfile().getName());
    }
}
