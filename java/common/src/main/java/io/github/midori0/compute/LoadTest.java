package io.github.midori0.compute;

import io.github.midori0.compute.computer.ComputerBlock;
import io.github.midori0.compute.computer.ComputerBlockEntity;
import io.github.midori0.compute.computer.ServerComputers;
import io.github.midori0.compute.parts.DriveSize;
import io.github.midori0.compute.parts.PartLevel;
import io.github.midori0.compute.parts.Parts;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.level.block.Blocks;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.Duration;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Comparator;
import java.util.List;
import java.util.Locale;
import java.util.Optional;
import java.util.concurrent.CompletableFuture;
import java.util.function.BooleanSupplier;
import java.util.stream.Stream;

/**
 * A load test of many computers on one server, run in place of the smoke test when
 * {@code COMPUTE_LOAD_TEST} is set to a scenario and a count, such as {@code idle:1000}.
 * It measures the server with no computers, places and starts that many in chunks it keeps
 * loaded, waits until they all run, and measures again. Then it logs both, removes the
 * computers and their drives' files, and stops the server. Nothing here runs unless the
 * variable is set.
 *
 * <p>Scenarios, each computer with a drive, 4 MiB and a 192 by 108 graphics card, and no
 * player watching any screen:
 * <ul>
 * <li>{@code idle}, the terminal waiting at its prompt;
 * <li>{@code busy}, a program that only computes;
 * <li>{@code active}, a program that reads one redstone side and sets another (two calls
 * the server thread answers), prints, and sleeps half a second, over and over;
 * <li>{@code reads}, the same reading two sides, so it changes nothing in the world.
 * </ul>
 */
final class LoadTest {
    static final String ENV = "COMPUTE_LOAD_TEST";
    /** Long enough after start for the JIT to settle, so the baseline is the server's usual. */
    private static final int WARMUP_SECONDS = 30;
    private static final int BASELINE_SECONDS = 30;
    private static final int SETTLE_SECONDS = 5;
    private static final int WINDOW_SECONDS = 60;
    /** Computers per row and per column of a layer, two blocks apart so none touch. */
    private static final int SIDE = 32;
    private static final int SPACING = 2;
    /** How many computers are asked for their memory, spread over all of them. */
    private static final int STATS_SAMPLE = 200;
    private static final Duration START_TIMEOUT = Duration.ofMinutes(5);

    /** Counts units of 10,000 loop iterations, and every 2 s writes the time and the count. */
    private static final String BUSY = """
        import time
        n = 0
        last = time.monotonic()
        while True:
            for _ in range(10000):
                pass
            n += 1
            now = time.monotonic()
            if now - last >= 2:
                with open("result.txt", "w") as f:
                    f.write(f"{now} {n}")
                last = now
        """;
    /** Every 2 s writes the time, the loops so far, their calls' total time and the slowest call since. */
    private static final String ACTIVE = """
        import redstone
        import time
        n = 0
        calls = 0.0
        worst = 0.0
        last = time.monotonic()
        while True:
            t = time.monotonic()
            level = redstone.back.input
            SECOND_CALL
            took = time.monotonic() - t
            calls += took
            worst = max(worst, took)
            n += 1
            print(n, level)
            if t - last >= 2:
                with open("result.txt", "w") as f:
                    f.write(f"{t} {n} {calls} {worst}")
                last = t
                worst = 0.0
            time.sleep(0.5)
        """;

    private record Placed(int id, BlockPos pos, Path drive) {
    }

    /**
     * One measurement over {@code seconds}: tick times, the calls programs made that ran on
     * the server thread and the time they took, the VM's CPU, and memory at its start.
     */
    private record Window(double seconds, long[] ticks, long calls, long callNanos, long vmCpu, long vmRssKb,
                          long heap) {
        double tickMs(double quantile) {
            if (ticks.length == 0) return 0;
            long[] sorted = ticks.clone();
            Arrays.sort(sorted);
            return sorted[Math.min(sorted.length - 1, (int) (quantile * sorted.length))] / 1e6;
        }

        double meanTickMs() {
            return Arrays.stream(ticks).average().orElse(0) / 1e6;
        }

        String describe() {
            double perTick = Math.max(1, ticks.length);
            return String.format(Locale.ROOT,
                "tick ms mean %.2f, median %.2f, p99 %.2f, max %.2f over %d ticks, calls on the server thread %.1f a "
                    + "tick taking %.3f ms a tick, VM %.1f%% of a core, VM RSS %d MiB, JVM heap %d MiB",
                meanTickMs(), tickMs(0.5), tickMs(0.99), tickMs(1), ticks.length, calls / perTick,
                callNanos / perTick / 1e6, 100.0 * vmCpu / (seconds * 1e9), vmRssKb / 1024, heap >> 20);
        }
    }

    private LoadTest() {
    }

    static boolean requested() {
        return System.getenv(ENV) != null;
    }

    static void run(MinecraftServer server, ServerComputers computers) {
        Thread t = new Thread(() -> {
            boolean ok;
            try {
                ok = measure(server, computers, System.getenv(ENV));
            } catch (RuntimeException | IOException | InterruptedException e) {
                Compute.LOGGER.error("[compute-load] failed", e);
                ok = false;
            }
            Compute.LOGGER.info("[compute-load] {}", ok ? "DONE" : "FAIL");
            server.execute(() -> server.halt(false));
        }, "compute-load-test");
        t.setDaemon(true);
        t.start();
    }

    private static boolean measure(MinecraftServer server, ServerComputers computers, String spec)
        throws IOException, InterruptedException {
        String[] parts = spec.split(":");
        String scenario = parts[0];
        int count = Integer.parseInt(parts[1]);
        String program = switch (scenario) {
            case "idle" -> null;
            case "busy" -> BUSY;
            case "active" -> ACTIVE.replace("SECOND_CALL", "redstone.top.output = n % 2 * 15");
            case "reads" -> ACTIVE.replace("SECOND_CALL", "level += redstone.front.input");
            default -> throw new IllegalArgumentException("no scenario " + scenario);
        };
        Optional<ProcessHandle> vm = ProcessHandle.current().descendants()
            .filter(p -> p.info().command().map(c -> c.endsWith("compute-vm")).orElse(false))
            .findFirst();
        if (vm.isEmpty()) {
            Compute.LOGGER.error("[compute-load] can't find the VM's process");
            return false;
        }
        Compute.LOGGER.info("[compute-load] {} with {} computers on {}, {} cores", scenario, count,
            ComputeCommon.platform().loaderName(), Runtime.getRuntime().availableProcessors());
        // Loaded first, so the measurements differ by the computers alone.
        server.submit(() -> forceChunks(server.overworld(), true)).join();
        Thread.sleep(WARMUP_SECONDS * 1000L);
        Window base = window(server, computers, vm.get(), BASELINE_SECONDS, () -> { });
        Compute.LOGGER.info("[compute-load] no computers: {}", base.describe());

        long placing = System.nanoTime();
        List<Placed> placed = server.submit(() -> place(server, computers, count, program)).join();
        try {
            BooleanSupplier started = program == null
                ? () -> server.submit(() -> placed.stream().allMatch(p -> computers.activity(p.id()).atPrompt())).join()
                : () -> placed.stream().allMatch(p -> Files.exists(p.drive().resolve("result.txt")));
            long deadline = System.nanoTime() + START_TIMEOUT.toNanos();
            while (!started.getAsBoolean()) {
                if (System.nanoTime() > deadline) {
                    Compute.LOGGER.error("[compute-load] the computers didn't all start in {}", START_TIMEOUT);
                    return false;
                }
                Thread.sleep(250);
            }
            Compute.LOGGER.info("[compute-load] all {} placed and started in {} s", count,
                String.format(Locale.ROOT, "%.1f", (System.nanoTime() - placing) / 1e9));

            Thread.sleep(SETTLE_SECONDS * 1000L);
            // The terminal writes no results.
            List<String[]> before = program == null ? List.of() : results(placed);
            // The slowest pair of calls each program saw, from what it writes every 2 s.
            double[] worst = {0};
            boolean calling = scenario.equals("active") || scenario.equals("reads");
            Runnable slowest = !calling ? () -> { } : () -> {
                for (Placed p : placed) {
                    String[] r = result(p.drive());
                    if (r != null && r.length == 4) worst[0] = Math.max(worst[0], Double.parseDouble(r[3]));
                }
            };
            Window loaded = window(server, computers, vm.get(), WINDOW_SECONDS, slowest);
            List<String[]> after = program == null ? List.of() : results(placed);
            Compute.LOGGER.info("[compute-load] {} computers: {}", count, loaded.describe());
            Compute.LOGGER.info("[compute-load] per computer: VM RSS {} KiB, JVM heap {} KiB", (loaded.vmRssKb() - base.vmRssKb()) / count,
                ((loaded.heap() - base.heap()) >> 10) / count);
            memory(computers, placed);
            if (program != null) programs(scenario, before, after, worst[0]);
            return true;
        } finally {
            // Else the world would keep them, for the next run of this server.
            remove(server, placed);
        }
    }

    /** Places and turns on {@code count} computers above the spawn, keeping their chunks loaded. Server thread. */
    private static List<Placed> place(MinecraftServer server, ServerComputers computers, int count, String program) {
        ServerLevel level = server.overworld();
        BlockPos spawn = level.getSharedSpawnPos();
        int x0 = spawn.getX() - SIDE, z0 = spawn.getZ() - SIDE, top = level.getMaxBuildHeight() - 2;
        List<Placed> placed = new ArrayList<>(count);
        for (int i = 0; i < count; i++) {
            int layer = i / (SIDE * SIDE), k = i % (SIDE * SIDE);
            BlockPos pos = new BlockPos(x0 + k % SIDE * SPACING, top - layer * SPACING, z0 + k / SIDE * SPACING);
            level.setBlockAndUpdate(pos, ComputeContent.COMPUTER.get().defaultBlockState()
                .setValue(ComputerBlock.FACING, Direction.SOUTH));
            ComputerBlockEntity be = (ComputerBlockEntity) level.getBlockEntity(pos);
            ItemStack drive = new ItemStack(ComputeContent.HARD_DRIVE_ITEM.get());
            drive.set(ComputeContent.DRIVE_SIZE.get(), new DriveSize(1, 0));
            be.parts().setItem(Parts.HARD_DRIVE, drive);
            be.parts().setItem(Parts.MEMORY, PartLevel.stack(ComputeContent.MEMORY.get(), 3));
            be.parts().setItem(Parts.GRAPHICS_CARD, PartLevel.stack(ComputeContent.GRAPHICS_CARD.get(), 2));
            be.turnOn();
            Path dir = computers.driveDir(be.driveId());
            try {
                Files.createDirectories(dir);
                // Written before the computer gets its START, at the end of this tick.
                if (program != null) Files.writeString(dir.resolve("startup.py"), program);
            } catch (IOException e) {
                throw new RuntimeException(e);
            }
            placed.add(new Placed(be.computerId(), pos, dir));
        }
        return placed;
    }

    /** Keeps the chunks the computers go in loaded, or lets them go. */
    private static void forceChunks(ServerLevel level, boolean force) {
        BlockPos spawn = level.getSharedSpawnPos();
        int x0 = spawn.getX() - SIDE, z0 = spawn.getZ() - SIDE;
        for (int cx = x0 >> 4; cx <= (x0 + SIDE * SPACING) >> 4; cx++) {
            for (int cz = z0 >> 4; cz <= (z0 + SIDE * SPACING) >> 4; cz++) level.setChunkForced(cx, cz, force);
        }
    }

    /** Removes the computers and, once they have stopped, their drives' files. */
    private static void remove(MinecraftServer server, List<Placed> placed) throws IOException, InterruptedException {
        server.submit(() -> {
            ServerLevel level = server.overworld();
            for (Placed p : placed) level.setBlockAndUpdate(p.pos(), Blocks.AIR.defaultBlockState());
            forceChunks(level, false);
        }).join();
        Thread.sleep(2000);
        for (Placed p : placed) {
            if (!Files.exists(p.drive())) continue;
            try (Stream<Path> files = Files.walk(p.drive())) {
                for (Path f : files.sorted(Comparator.reverseOrder()).toList()) Files.deleteIfExists(f);
            }
        }
    }

    /** Measures for {@code seconds}, taking the server's tick times, and running {@code each}, every second. */
    private static Window window(MinecraftServer server, ServerComputers computers, ProcessHandle vm, int seconds,
                                 Runnable each) throws IOException, InterruptedException {
        System.gc();
        long heap = Runtime.getRuntime().totalMemory() - Runtime.getRuntime().freeMemory();
        long rss = rssKb(vm.pid());
        long[] calls0 = computers.callsRun();
        long vm0 = vmCpu(vm), t0 = System.nanoTime();
        List<Long> ticks = new ArrayList<>();
        int[] last = {server.submit(server::getTickCount).join()};
        for (int s = 0; s < seconds; s++) {
            Thread.sleep(1000);
            server.submit(() -> {
                // A completed tick k's time is at k % 100. The server thread runs this between ticks.
                long[] times = server.getTickTimesNanos();
                int now = server.getTickCount();
                for (int k = Math.max(last[0] + 1, now - times.length + 1); k <= now; k++) ticks.add(times[k % times.length]);
                last[0] = now;
            }).join();
            each.run();
        }
        double elapsed = (System.nanoTime() - t0) / 1e9;
        long[] calls1 = computers.callsRun();
        return new Window(elapsed, ticks.stream().mapToLong(Long::longValue).toArray(), calls1[0] - calls0[0],
            calls1[1] - calls0[1], vmCpu(vm) - vm0, rss, heap);
    }

    private static long vmCpu(ProcessHandle vm) {
        return vm.info().totalCpuDuration().map(Duration::toNanos).orElse(0L);
    }

    private static long rssKb(long pid) throws IOException {
        for (String line : Files.readAllLines(Path.of("/proc/" + pid + "/status"))) {
            if (line.startsWith("VmRSS:")) return Long.parseLong(line.replaceAll("\\D", ""));
        }
        return 0;
    }

    /** Logs what the VM charges a sample of the computers for their memory. */
    private static void memory(ServerComputers computers, List<Placed> placed) {
        int step = Math.max(1, placed.size() / STATS_SAMPLE);
        List<CompletableFuture<ServerComputers.Stats>> asked = new ArrayList<>();
        for (int i = 0; i < placed.size(); i += step) asked.add(computers.stats(placed.get(i).id()));
        long[] used = asked.stream().map(CompletableFuture::join).filter(s -> s != null)
            .mapToLong(ServerComputers.Stats::memoryUsed).sorted().toArray();
        if (used.length == 0) return;
        Compute.LOGGER.info("[compute-load] memory charged per computer ({} asked): mean {} KiB, median {} KiB, max {} KiB",
            used.length, (long) Arrays.stream(used).average().orElse(0) >> 10, used[used.length / 2] >> 10,
            used[used.length - 1] >> 10);
    }

    /**
     * Each program's result.txt, split, or null if it has none yet, or is caught halfway
     * through rewriting it.
     */
    private static List<String[]> results(List<Placed> placed) throws InterruptedException {
        List<String[]> out = new ArrayList<>(placed.size());
        for (Placed p : placed) {
            String[] got = null;
            // A program's write opens the file, emptying it, and writes it later, in its next turn.
            for (int tries = 0; got == null && tries < 40; tries++) {
                if (tries > 0) Thread.sleep(50);
                got = result(p.drive());
            }
            out.add(got);
        }
        return out;
    }

    private static String[] result(Path drive) {
        try {
            String[] fields = Files.readString(drive.resolve("result.txt")).strip().split(" ");
            for (String f : fields) Double.parseDouble(f);
            return fields.length >= 2 ? fields : null;
        } catch (IOException | NumberFormatException e) {
            return null;
        }
    }

    /** Logs the programs' own rates from their results at the start and end of the window. */
    private static void programs(String scenario, List<String[]> before, List<String[]> after, double worst) {
        List<Double> rates = new ArrayList<>();
        double callSeconds = 0;
        long loops = 0;
        for (int i = 0; i < before.size(); i++) {
            String[] a = before.get(i), b = after.get(i);
            if (a == null || b == null) continue;
            double dt = Double.parseDouble(b[0]) - Double.parseDouble(a[0]);
            long dn = Long.parseLong(b[1]) - Long.parseLong(a[1]);
            if (dt <= 0) continue;
            rates.add(dn / dt);
            if (a.length == 4 && b.length == 4) {
                loops += dn;
                callSeconds += Double.parseDouble(b[2]) - Double.parseDouble(a[2]);
            }
        }
        if (rates.isEmpty()) return;
        rates.sort(null);
        double total = rates.stream().mapToDouble(Double::doubleValue).sum();
        String unit = scenario.equals("busy") ? "units of 10,000 loop iterations" : "loops";
        Compute.LOGGER.info(String.format(Locale.ROOT,
            "[compute-load] %s a second per program (%d measured): min %.2f, median %.2f, max %.2f, all together %.1f",
            unit, rates.size(), rates.getFirst(), rates.get(rates.size() / 2), rates.getLast(), total));
        if (loops > 0) {
            Compute.LOGGER.info(String.format(Locale.ROOT,
                "[compute-load] redstone calls, two a loop: mean %.2f ms a loop, slowest pair %.1f ms",
                1000 * callSeconds / loops, 1000 * worst));
        }
    }
}
