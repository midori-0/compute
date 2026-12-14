package io.github.midori0.compute;

import io.github.midori0.compute.cable.CableBlock;
import io.github.midori0.compute.computer.ComputerBlock;
import io.github.midori0.compute.computer.ComputerBlockEntity;
import io.github.midori0.compute.computer.ServerComputers;
import io.github.midori0.compute.monitor.MonitorBlock;
import io.github.midori0.compute.monitor.MonitorBlockEntity;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.FrontAndTop;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.state.BlockState;

import java.io.IOException;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.Executor;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicReference;

/**
 * The server smoke test's check of monitors in a real world. North of the drive
 * test's blocks it builds six monitors facing north, which must join into one 3 by 2 wall,
 * and a computer joined to the wall's bottom middle block. The program draws on the wall;
 * then the test breaks the top middle block, which splits the wall into the bottom row and
 * two single blocks, and the program hears its wall changed. Beside them, monitors on the
 * floor and the ceiling must join into walls along their pictures' own rows and columns.
 *
 * <pre>
 *   (seen from the north)   [M] [M] [M]
 *                           [M] [M] [M]    the cable behind the bottom middle one,
 *                                          the computer east of the cable
 * </pre>
 */
final class MonitorSelfTest {
    private static final String PROGRAM = """
        from devices import find, Monitor
        from events import events
        out = []

        def check(name, *values):
            out.append(name + " " + " ".join([str(v) for v in values]))
            with open("result.txt", "w") as f:
                f.write("\\n".join(out))

        try:
            mon = find(Monitor)
            check("wall", mon.name, mon.size, mon.width, mon.height, mon.viewers)
            mon.clear(0x112233)
            mon.rect(0, 0, 8, 8, 0xFF0000)
            check("drawn", hex(mon.get_pixel(0, 0)), hex(mon.get_pixel(100, 100)), mon.text(2, 20, "Hi") == mon.measure("Hi"))
            for e in events():
                if e.name == "monitor_resized":
                    check("resized", e.device.name, mon.size, mon.width, mon.height, hex(mon.get_pixel(0, 0)))
                    break
        except Exception as e:
            check("error", repr(e))
        """;
    private static final String EXPECTED = """
        wall monitor_0 (3, 2) 192 128 0
        drawn 0xff0000 0x112233 True
        resized monitor_0 (3, 1) 192 64 0x0""";

    private MonitorSelfTest() {
    }

    static CompletableFuture<Boolean> run(MinecraftServer server, ServerComputers computers) {
        CompletableFuture<Boolean> result = new CompletableFuture<>();
        AtomicReference<Path> dir = new AtomicReference<>();
        server.execute(() -> {
            try {
                dir.set(build(server, computers, result));
            } catch (RuntimeException | IOException e) {
                Compute.LOGGER.error("[compute-smoke] the monitor test failed to set up", e);
                result.complete(false);
            }
        });
        return result.completeOnTimeout(null, 60, TimeUnit.SECONDS).thenApply(ok -> {
            if (ok == null) {
                Compute.LOGGER.info("[compute-smoke] monitors: timed out, the program got as far as\n{}",
                    dir.get() == null ? "nothing" : DeviceSelfTest.result(dir.get()));
            }
            return ok != null && ok;
        });
    }

    /** Where the test builds: north of the drive test's blocks, clear of them. */
    private static BlockPos origin(ServerLevel level) {
        BlockPos spawn = level.getSharedSpawnPos();
        return new BlockPos(spawn.getX(), level.getMaxBuildHeight() - 4, spawn.getZ() - 12);
    }

    private static Path build(MinecraftServer server, ServerComputers computers, CompletableFuture<Boolean> result)
        throws IOException {
        ServerLevel level = server.overworld();
        BlockPos origin = origin(level);
        clear(level, origin);
        level.setBlockAndUpdate(origin, CableBlock.withArms(ComputeContent.CABLE.get().defaultBlockState(), level, origin));
        BlockPos computer = origin.east();
        level.setBlockAndUpdate(computer, ComputeContent.COMPUTER.get()
            .defaultBlockState().setValue(ComputerBlock.FACING, Direction.SOUTH));
        BlockState monitor = monitor(FrontAndTop.NORTH_UP);
        for (BlockPos pos : monitors(origin)) level.setBlockAndUpdate(pos, monitor);
        // A floor wall, its top to the north, and a ceiling wall, its top to the west, so
        // its two blocks east of each other are one above the other in its picture.
        for (BlockPos pos : floor(origin)) level.setBlockAndUpdate(pos, monitor(FrontAndTop.UP_NORTH));
        for (BlockPos pos : ceiling(origin)) level.setBlockAndUpdate(pos, monitor(FrontAndTop.DOWN_WEST));
        DeviceSelfTest.connect(level, computer, Direction.WEST);
        DeviceSelfTest.connect(level, origin.north(), Direction.SOUTH);

        ComputerBlockEntity be = (ComputerBlockEntity) level.getBlockEntity(computer);
        DeviceSelfTest.Started started = DeviceSelfTest.startProgram(computers, be, PROGRAM);
        // Once the program has drawn, breaks the top middle monitor.
        Executor tick = CompletableFuture.delayedExecutor(50, TimeUnit.MILLISECONDS, server);
        List<String> formed = new ArrayList<>();
        Runnable[] watch = new Runnable[1];
        watch[0] = () -> {
            if (result.isDone()) return;
            if (!DeviceSelfTest.result(started.dir()).contains("drawn")) {
                tick.execute(watch[0]);
                return;
            }
            formed.add(shapes(level, origin));
            formed.add(describe(level, floor(origin)) + " / " + describe(level, ceiling(origin)));
            level.setBlockAndUpdate(origin.north().above(), Blocks.AIR.defaultBlockState());
        };
        tick.execute(watch[0]);
        started.ended().thenAccept(ignored -> server.execute(
            () -> result.complete(check(level, origin, started.dir(), formed))));
        return started.dir();
    }

    /** The six monitors: three wide, two high, behind the cable's north side. */
    private static List<BlockPos> monitors(BlockPos origin) {
        List<BlockPos> out = new ArrayList<>();
        for (int y = 0; y <= 1; y++) {
            for (int x = -1; x <= 1; x++) out.add(origin.north().offset(x, y, 0));
        }
        return out;
    }

    private static BlockState monitor(FrontAndTop orientation) {
        return ComputeContent.MONITOR.get().defaultBlockState().setValue(MonitorBlock.ORIENTATION, orientation);
    }

    /** The floor wall's four monitors, east of the computer: north west first, then north east, south west, south east. */
    private static List<BlockPos> floor(BlockPos origin) {
        BlockPos nw = origin.east(3);
        return List.of(nw, nw.east(), nw.south(), nw.south().east());
    }

    /** The ceiling wall's two monitors, above the floor wall's north row: west, then east. */
    private static List<BlockPos> ceiling(BlockPos origin) {
        BlockPos west = origin.east(3).above(2);
        return List.of(west, west.east());
    }

    /**
     * Each monitor's place in its wall, top left first as seen from the north (east to
     * west), as {@link #describe}.
     */
    private static String shapes(ServerLevel level, BlockPos origin) {
        List<BlockPos> blocks = new ArrayList<>();
        for (int y = 1; y >= 0; y--) {
            for (int x = 1; x >= -1; x--) blocks.add(origin.north().offset(x, y, 0));
        }
        return describe(level, blocks);
    }

    /** Each monitor's place in its wall as "col,row of width x height edges", where edges are the bezel's sides. */
    private static String describe(ServerLevel level, List<BlockPos> blocks) {
        List<String> out = new ArrayList<>();
        for (BlockPos pos : blocks) {
            if (!(level.getBlockEntity(pos) instanceof MonitorBlockEntity m)) {
                out.add("none");
                continue;
            }
            BlockState s = level.getBlockState(pos);
            String edges = (s.getValue(MonitorBlock.TOP) ? "t" : "") + (s.getValue(MonitorBlock.BOTTOM) ? "b" : "")
                + (s.getValue(MonitorBlock.LEFT) ? "l" : "") + (s.getValue(MonitorBlock.RIGHT) ? "r" : "");
            out.add(m.col() + "," + m.row() + " of " + m.width() + "x" + m.height() + " " + edges);
        }
        return String.join(" | ", out);
    }

    private static boolean check(ServerLevel level, BlockPos origin, Path dir, List<String> formed) {
        String got = DeviceSelfTest.result(dir);
        String wall = formed.isEmpty() ? "never drawn" : formed.getFirst();
        String flat = formed.size() < 2 ? "never drawn" : formed.get(1);
        String split = shapes(level, origin);
        String wantWall = "0,0 of 3x2 tl | 1,0 of 3x2 t | 2,0 of 3x2 tr | 0,1 of 3x2 bl | 1,1 of 3x2 b | 2,1 of 3x2 br";
        String wantFlat = "0,0 of 2x2 tl | 1,0 of 2x2 tr | 0,1 of 2x2 bl | 1,1 of 2x2 br / 0,0 of 1x2 tlr | 0,1 of 1x2 blr";
        String wantSplit = "0,0 of 1x1 tblr | none | 0,0 of 1x1 tblr | 0,0 of 3x1 tbl | 1,0 of 3x1 tb | 2,0 of 3x1 tbr";
        boolean ok = EXPECTED.equals(got) && wantWall.equals(wall) && wantFlat.equals(flat) && wantSplit.equals(split);
        Compute.LOGGER.info("[compute-smoke] monitors: program wrote\n{}\nexpected\n{}\nthe wall formed as {}\n"
            + "expected {}\nthe floor and ceiling walls as {}\nexpected {}\nafter the break {}\nexpected {}", got,
            EXPECTED, wall, wantWall, flat, wantFlat, split, wantSplit);
        clear(level, origin);
        return ok;
    }

    private static void clear(ServerLevel level, BlockPos origin) {
        for (BlockPos pos : BlockPos.betweenClosed(origin.offset(-2, -1, -2), origin.offset(5, 3, 2))) {
            level.setBlockAndUpdate(pos, Blocks.AIR.defaultBlockState());
        }
    }
}
