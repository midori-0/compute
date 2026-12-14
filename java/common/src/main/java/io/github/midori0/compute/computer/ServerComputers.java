package io.github.midori0.compute.computer;

import io.github.midori0.compute.Compute;
import io.github.midori0.compute.ComputeCommon;
import io.github.midori0.compute.bridge.Messages;
import io.github.midori0.compute.bridge.Values;
import io.github.midori0.compute.bridge.VmTransport;
import io.github.midori0.compute.link.LinkCards;
import io.github.midori0.compute.monitor.ServerMonitors;
import io.github.midori0.compute.link.LinkTable;
import io.github.midori0.compute.cable.LevelCables;
import io.github.midori0.compute.device.CallQueue;
import io.github.midori0.compute.device.DeviceCalls;
import io.github.midori0.compute.device.DeviceException;
import io.github.midori0.compute.network.ComputerInputPayload;
import io.github.midori0.compute.network.ComputerPowerPayload;
import io.github.midori0.compute.network.ComputerStatePayload;
import io.github.midori0.compute.network.ScreenUpdatePayload;
import io.github.midori0.compute.parts.ComputerSpecs;
import io.github.midori0.compute.parts.GraphicsCardItem;
import io.github.midori0.compute.parts.PartLevel;
import io.github.midori0.compute.parts.Parts;
import io.github.midori0.compute.redstone.RedstoneInterfaces;
import io.github.midori0.compute.redstone.Side;
import io.github.midori0.compute.vm.VmFiles;
import io.github.midori0.compute.vm.VmManager;
import net.minecraft.core.BlockPos;
import net.minecraft.network.chat.Component;
import net.minecraft.network.protocol.common.ClientboundCustomPayloadPacket;
import net.minecraft.network.protocol.common.custom.CustomPacketPayload;
import net.minecraft.resources.ResourceKey;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.world.MenuProvider;
import net.minecraft.world.entity.player.Inventory;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.inventory.AbstractContainerMenu;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.storage.LevelResource;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicInteger;

/**
 * The computers running on one server, and the glue between them, the VM and the players
 * looking at their screens.
 *
 * <p>Messages from the VM arrive on the bridge thread. Screen updates are forwarded to
 * viewers from there, unchanged, so screen data never touches the server tick thread; only
 * changes to block entities (power state, label) are handed to the server thread.
 *
 * <p>Device calls wait in a {@link CallQueue} and run on the server thread: as
 * they arrive, while the server waits between ticks, and again at the end of each tick for
 * any left over, all sharing {@link #CALL_BUDGET_NANOS} per tick.
 */
public final class ServerComputers implements VmTransport.Listener {
    /**
     * If the VM dies again this soon after its computers were restarted, one of them is
     * probably crashing it, so they stay off until players turn them on.
     */
    private static final long CRASH_LOOP_NANOS = java.util.concurrent.TimeUnit.MINUTES.toNanos(1);
    /** Server-thread time per tick for device calls, shared by every computer. */
    public static final long CALL_BUDGET_NANOS = TimeUnit.MILLISECONDS.toNanos(1);
    /** The name of a call that runs a batch of calls (see compute-protocol's {@code msg::CALL}). */
    private static final String BATCH = "batch";

    /** Longest paste event accepted from a client, in characters. */
    private static final int MAX_PASTE_CHARS = 4096;

    /** A computer the VM is running. */
    private static final class Running {
        final int id;
        /** What its parts give it, as of its last start: parts only change while it is off. */
        volatile ComputerSpecs specs;
        final ResourceKey<Level> dimension;
        final BlockPos pos;
        final Set<ServerPlayer> viewers = ConcurrentHashMap.newKeySet();
        volatile int state = Messages.STATE_OFF;
        /** True while queued in {@link #toStart}, before START is sent to the VM. */
        volatile boolean pendingStart;
        /** Incremented on each start/stop transition so stale bridge callbacks are ignored. */
        volatile long generation;
        /** What the VM last said it runs: a program's path, or null at the prompt (see {@link #atPrompt}). */
        volatile String program;
        /** Whether the terminal is at its prompt; false while starting or running a program. */
        volatile boolean atPrompt;
        /** A Handheld Programmer's Run that waits for this computer's START to go out. */
        volatile String runAfterStart;
        /** When its START last went out ({@link System#nanoTime}). */
        volatile long startedAt = System.nanoTime();

        Running(int id, ComputerSpecs specs, ResourceKey<Level> dimension, BlockPos pos) {
            this.id = id;
            this.specs = specs;
            this.dimension = dimension;
            this.pos = pos;
        }
    }

    private final MinecraftServer server;
    private final VmManager vm;
    /** Minecraft's own file requests, whose answers arrive here with the VM's other messages. */
    private final VmFiles files;
    /** Monitor walls, whose pictures arrive with the VM's other messages. */
    private final ServerMonitors monitors;
    private final Path drivesDir;
    private final Map<Integer, Running> running = new ConcurrentHashMap<>();
    /**
     * Players whose Handheld Programmer shows a computer's screen in its output panel, by
     * computer ID. Apart from {@link Running#viewers}: they have no menu open, and they
     * keep watching across the computer stopping and starting.
     */
    private final Map<Integer, Set<ServerPlayer>> watchers = new ConcurrentHashMap<>();
    /** Waiters for a computer's next state change (used by the startup self-test). */
    private final Map<Integer, CompletableFuture<Integer>> stateWaiters = new ConcurrentHashMap<>();
    /** When {@link #restartAll} last ran ({@link System#nanoTime}), or null if it never has. */
    private volatile Long restartedAt;
    /**
     * Computers to start at the end of the tick (server thread only). A computer starts
     * while its chunk loads, before the connectors around it have been looked at; waiting
     * lets START carry its devices, so programs see them from their first instruction.
     */
    private final Set<Integer> toStart = new LinkedHashSet<>();
    private final CallQueue calls = new CallQueue(CALL_BUDGET_NANOS, System::nanoTime);
    /** Whether a drain of {@link #calls} is already waiting to run on the server thread. */
    private final AtomicBoolean drainScheduled = new AtomicBoolean();
    /** The admin commands' questions to the VM, by call ID. */
    private final Map<Integer, CompletableFuture<Stats>> statsWaiters = new ConcurrentHashMap<>();
    private final AtomicInteger lastStatsCall = new AtomicInteger();
    private final CallQueue.Runner runner = new CallQueue.Runner() {
        @Override
        public void run(CallQueue.Call call) {
            runCall(call);
        }

        @Override
        public void refuse(CallQueue.Call call, String message) {
            replyError(call.computer(), call.id(), "RuntimeError", message);
        }
    };

    public ServerComputers(MinecraftServer server, VmManager vm, VmFiles files, ServerMonitors monitors) {
        this.server = server;
        this.vm = vm;
        this.files = files;
        this.monitors = monitors;
        this.drivesDir = server.getWorldPath(LevelResource.ROOT).resolve("compute").resolve("drives")
            .toAbsolutePath().normalize();
    }

    /**
     * Starts (or restarts, if its program had ended) the computer of a block entity. A
     * computer missing a part can't start.
     */
    public void start(ComputerBlockEntity be) {
        int id = be.computerId();
        ComputerSpecs specs = be.specs().specs();
        if (id < 0 || be.getLevel() == null || specs == null) return;
        Running existing = running.get(id);
        if (existing != null && existing.pos.equals(be.getBlockPos())
            && existing.state == Messages.STATE_RUNNING) {
            return;
        }
        Running r = existing != null && existing.pos.equals(be.getBlockPos())
            ? existing
            : new Running(id, specs, be.getLevel().dimension(), be.getBlockPos());
        r.specs = specs;
        running.put(id, r);
        r.generation++;
        r.pendingStart = true;
        r.state = Messages.STATE_RUNNING;
        toStart.add(id);
    }

    /** The end of a server tick, after the cable networks caught up. */
    public void onTick() {
        if (!toStart.isEmpty()) {
            List<Integer> starting = new ArrayList<>(toStart);
            toStart.clear();
            for (int id : starting) {
                Running r = running.get(id);
                if (r != null) {
                    r.pendingStart = false;
                    withBlockEntity(r, be -> {
                        be.resetRedstone();
                        sendStart(r, be.label());
                    });
                }
            }
        }
        calls.newTick();
        calls.drain(runner);
    }

    /** Runs waiting device calls on the server thread soon, if this tick's budget allows. */
    private void scheduleDrain() {
        if (!drainScheduled.compareAndSet(false, true)) return;
        server.execute(() -> {
            drainScheduled.set(false);
            calls.drain(runner);
        });
    }

    /**
     * Runs a device call, a call to the computer's own block, or a batch of them, and
     * replies to it. Server thread.
     */
    private void runCall(CallQueue.Call call) {
        Running r = running.get(call.computer());
        ServerLevel level = r == null ? null : server.getLevel(r.dimension);
        if (level == null) return;
        try {
            byte[] encoded = call.method().equals(BATCH)
                ? runBatch(r, level, call.args())
                : Values.encode(runOne(r, level, call.method(), call.args()));
            vm.send(Messages.REPLY, call.computer(), call.id(), encoded);
        } catch (DeviceException e) {
            replyError(call.computer(), call.id(), e.exception(), e.getMessage());
        } catch (RuntimeException e) {
            // A bug here or in another mod's inventory: the program gets an error, the server
            // carries on.
            Compute.LOGGER.error("Device call {} from computer {} failed", call.method(), call.computer(), e);
            replyError(call.computer(), call.id(), "DeviceError", "the device failed (" + e + ")");
        }
    }

    /** Runs one device call, or one call to the computer's own block. Server thread. */
    private Object runOne(Running r, ServerLevel level, String method, List<Object> args) throws DeviceException {
        if (method.startsWith(ComputerCalls.PREFIX)) {
            if (!level.isLoaded(r.pos) || !(level.getBlockEntity(r.pos) instanceof ComputerBlockEntity be)
                || be.computerId() != r.id) {
                throw new DeviceException("RuntimeError", "the computer's block is gone");
            }
            return ComputerCalls.run(be, method, args);
        }
        return DeviceCalls.run(level, r.pos, ComputeCommon.config().deviceLimit(), method, args);
    }

    /**
     * Runs a batch: its calls in order, all now, so no other computer's calls
     * come between them and they see one state of the world. Returns the encoded result list,
     * with each call that ran as {@code [true, value]} or {@code [false, exception, message]};
     * calls after the first failure don't run when the program asked to stop on one, nor those
     * after the results reach {@link Messages#MAX_BATCH_REPLY} or the batch exceeds
     * {@link #CALL_BUDGET_NANOS}. Server thread.
     */
    private byte[] runBatch(Running r, ServerLevel level, List<Object> args) throws DeviceException {
        if (args.size() != 2 || !(args.get(0) instanceof Boolean stopOnError) || !(args.get(1) instanceof List<?> calls)) {
            throw new DeviceException("RuntimeError", "malformed batch");
        }
        int limit = ComputeCommon.config().batchLimit();
        if (calls.size() > limit) {
            throw new DeviceException("ValueError", "a batch can hold at most " + limit + " calls, and this one has "
                + calls.size());
        }
        long deadline = System.nanoTime() + CALL_BUDGET_NANOS;
        List<byte[]> encodedResults = new ArrayList<>(calls.size());
        long size = 0;
        for (int i = 0; i < calls.size(); i++) {
            if (i > 0 && System.nanoTime() - deadline >= 0) {
                encodedResults.add(Values.encode(List.of(false, "DeviceError",
                    "the batch exceeded the per-tick server time budget")));
                break;
            }
            Object c = calls.get(i);
            List<Object> result;
            String method = BATCH;
            try {
                if (!(c instanceof List<?> call) || call.isEmpty() || !(call.getFirst() instanceof String name)) {
                    throw new DeviceException("RuntimeError", "malformed call in a batch");
                }
                method = name;
                result = Arrays.asList(true, runOne(r, level, name, new ArrayList<Object>(call.subList(1, call.size()))));
            } catch (DeviceException e) {
                result = List.of(false, e.exception(), e.getMessage());
            } catch (RuntimeException e) {
                Compute.LOGGER.error("Device call {} from computer {} failed", method, r.id, e);
                result = List.of(false, "DeviceError", "the device failed (" + e + ")");
            }
            byte[] encoded = Values.encode(result);
            if (size + encoded.length > Messages.MAX_BATCH_REPLY) {
                encodedResults.add(Values.encode(List.of(false, "DeviceError",
                    "its result was too large to send back in a batch, though the call ran")));
                break;
            }
            size += encoded.length;
            encodedResults.add(encoded);
            if (stopOnError && !(Boolean) result.getFirst()) break;
        }
        return Values.encodeRawList(encodedResults);
    }

    private void replyError(int computer, int call, String exception, String message) {
        vm.send(Messages.REPLY_ERROR, computer, call, Values.encode(List.of(exception, message)));
    }

    /** The devices computer {@code r} can reach, as a DEVICES payload. Server thread. */
    private List<Object> devices(Running r) {
        ServerLevel level = server.getLevel(r.dimension);
        if (level == null) return List.of(0, List.of());
        return LevelCables.of(level).devicesPayload(r.pos, ComputeCommon.config().deviceLimit());
    }

    /** The devices the computer at {@code pos} can reach may have changed. Server thread. */
    public void devicesChanged(ServerLevel level, BlockPos pos) {
        // Reading a block entity in an unloaded chunk would load it.
        if (!level.isLoaded(pos) || !(level.getBlockEntity(pos) instanceof ComputerBlockEntity be)) return;
        Running r = running.get(be.computerId());
        if (r == null || !r.pos.equals(pos) || r.dimension != level.dimension() || toStart.contains(r.id)) return;
        vm.send(Messages.DEVICES, r.id, 0, Values.encode(devices(r)));
    }

    /**
     * Tells computer {@code be}'s program that the signal reaching one of its sides changed.
     * Server thread.
     */
    void redstoneChanged(ComputerBlockEntity be, Side side, int level) {
        Running r = running.get(be.computerId());
        if (r == null || !r.pos.equals(be.getBlockPos()) || toStart.contains(r.id) || r.state != Messages.STATE_RUNNING) return;
        vm.send(Messages.EVENT, r.id, 0, Values.encode(Arrays.asList("redstone", null, side.id(), (long) level)));
    }

    /**
     * Sends {@code event} to the computer at {@code pos} in {@code level}, if it is running and
     * may use its devices (a network with more devices than it may use gives it no events
     * about them). Server thread.
     */
    public void sendEvent(ServerLevel level, BlockPos pos, int deviceCount, byte[] event) {
        if (deviceCount > ComputeCommon.config().deviceLimit()) return;
        if (!level.isLoaded(pos) || !(level.getBlockEntity(pos) instanceof ComputerBlockEntity be)) return;
        Running r = running.get(be.computerId());
        if (r == null || !r.pos.equals(pos) || r.dimension != level.dimension() || toStart.contains(r.id)
            || r.state != Messages.STATE_RUNNING) {
            return;
        }
        vm.send(Messages.EVENT, r.id, 0, event);
    }

    /** Whether a program runs on the computer at {@code pos} in {@code level}. */
    public boolean isRunningAt(ServerLevel level, BlockPos pos) {
        if (!level.isLoaded(pos) || !(level.getBlockEntity(pos) instanceof ComputerBlockEntity be)) return false;
        Running r = running.get(be.computerId());
        return r != null && r.pos.equals(pos) && r.dimension == level.dimension() && r.state == Messages.STATE_RUNNING;
    }

    /** The directory holding hard drive {@code id}'s files. Computers have no files of their own. */
    public Path driveDir(int id) {
        return drivesDir.resolve(Integer.toString(id));
    }

    /**
     * Sends START, then what the computer needs right after it: its links, and a Run from a
     * Handheld Programmer that waited for it (it would be lost if it came first).
     */
    private void sendStart(Running r, String label) {
        r.program = null;
        r.atPrompt = false;
        r.startedAt = System.nanoTime();
        sendStart(r.id, r.specs, label, devices(r));
        sendLinks(r.id);
        String run = r.runAfterStart;
        if (run != null) {
            r.runAfterStart = null;
            vm.send(Messages.RUN, r.id, 0, Values.encode(run));
        }
    }

    private void sendStart(int id, ComputerSpecs specs, String label, List<Object> devices) {
        List<Object> config = Arrays.asList(
            driveDir(specs.drive()).toString(),
            (long) specs.width(), (long) specs.height(), (long) Parts.LINE_HEIGHT,
            specs.memoryLimit(), specs.diskCapacity(), label, ComputeCommon.platform().modVersion(),
            (long) ComputeCommon.config().deviceLimit(), devices);
        vm.send(Messages.START, id, 0, Values.encode(config));
    }

    /**
     * Tells a running computer its links to Link Cards, for the program {@code link}.
     * Server thread: the links are the world's saved data.
     */
    public void sendLinks(int id) {
        if (!running.containsKey(id)) return;
        LinkTable links = LinkCards.get(server);
        List<Object> cards = links.cards(id).stream().map(card -> (Object) (long) card).toList();
        vm.send(Messages.LINKS, id, 0, Values.encode(Arrays.asList(links.linkingOn(id), cards)));
    }

    /** Stops the computer at {@code pos}, if that is where computer {@code id} runs. */
    public void stop(int id, BlockPos pos) {
        Running r = running.get(id);
        if (r == null || !r.pos.equals(pos)) return;
        r.generation++;
        r.pendingStart = false;
        running.remove(id);
        toStart.remove(id);
        calls.cancelAll(id);
        vm.send(Messages.STOP, id, 0, new byte[0]);
        ServerLevel level = server.getLevel(r.dimension);
        if (level != null) server.execute(() -> RedstoneInterfaces.computerStopped(level, pos));
        for (ServerPlayer viewer : r.viewers) {
            server.execute(viewer::closeContainer);
        }
    }

    /** Opens a computer's screen for a player. */
    public void open(ServerPlayer player, ComputerBlockEntity be) {
        Running r = running.get(be.computerId());
        if (r == null) return;
        MenuProvider provider = new MenuProvider() {
            @Override
            public Component getDisplayName() {
                return be.getBlockState().getBlock().getName();
            }

            @Override
            public AbstractContainerMenu createMenu(int containerId, Inventory inventory, Player p) {
                return new ComputerMenu(containerId, inventory, data(r));
            }
        };
        ComputeCommon.platform().openMenu(player, provider, data(r), ComputerMenu.OpenData.CODEC);
        r.viewers.add(player);
        if (!toStart.contains(r.id)) vm.send(Messages.RESYNC, r.id, 0, new byte[0]);
    }

    private static ComputerMenu.OpenData data(Running r) {
        return new ComputerMenu.OpenData(r.id, r.specs.width(), r.specs.height(), r.pos, r.state, 0);
    }

    /**
     * Opens the screen of a computer that couldn't turn on because it is missing parts: it
     * says which, at the size its graphics card gives (the smallest without one).
     */
    public void openMissing(ServerPlayer player, ComputerBlockEntity be, Set<ComputerSpecs.Part> missing) {
        ItemStack graphics = be.parts().getItem(Parts.GRAPHICS_CARD);
        int level = graphics.getItem() instanceof GraphicsCardItem ? PartLevel.of(graphics) : 1;
        ComputerMenu.OpenData data = new ComputerMenu.OpenData(be.computerId(), Parts.width(level), Parts.height(level),
            be.getBlockPos(), Messages.STATE_OFF, ComputerSpecs.mask(missing));
        MenuProvider provider = new MenuProvider() {
            @Override
            public Component getDisplayName() {
                return be.getBlockState().getBlock().getName();
            }

            @Override
            public AbstractContainerMenu createMenu(int containerId, Inventory inventory, Player p) {
                return new ComputerMenu(containerId, inventory, data);
            }
        };
        ComputeCommon.platform().openMenu(player, provider, data, ComputerMenu.OpenData.CODEC);
    }

    /** What a computer is doing, as Run and Stop and the Programmer's status bar see it. */
    public record Activity(boolean on, boolean atPrompt, String program) {
        static final Activity OFF = new Activity(false, false, null);
    }

    /** What computer {@code id} is doing; off if the VM doesn't run it. */
    public Activity activity(int id) {
        Running r = running.get(id);
        if (r == null || r.state != Messages.STATE_RUNNING) return Activity.OFF;
        return new Activity(true, r.atPrompt, r.program);
    }

    /**
     * Runs a program on a computer as if typed at its terminal (a Handheld Programmer's Run).
     * Server thread. A computer just turned on gets its START at the end of the tick, so the
     * Run goes right after it.
     */
    public void runProgram(int id, String path) {
        Running r = running.get(id);
        if (r == null) return;
        if (toStart.contains(id)) r.runAfterStart = path;
        else vm.send(Messages.RUN, id, 0, Values.encode(path));
    }

    /** What the admin commands show of a running computer. */
    public record Info(int id, ResourceKey<Level> dimension, BlockPos pos, ComputerSpecs specs, Activity activity,
                       long onNanos, int viewers) {
    }

    /** The running computers, by ID. */
    public List<Info> runningInfo() {
        List<Info> out = new ArrayList<>();
        for (Running r : running.values()) {
            if (r.state == Messages.STATE_RUNNING) out.add(info(r));
        }
        out.sort(java.util.Comparator.comparingInt(Info::id));
        return out;
    }

    /** Running computer {@code id}, or null if it isn't running. */
    public Info info(int id) {
        Running r = running.get(id);
        return r == null || r.state != Messages.STATE_RUNNING ? null : info(r);
    }

    private Info info(Running r) {
        Set<ServerPlayer> viewers = new java.util.HashSet<>(r.viewers);
        Set<ServerPlayer> watching = watchers.get(r.id);
        if (watching != null) viewers.addAll(watching);
        return new Info(r.id, r.dimension, r.pos, r.specs, new Activity(true, r.atPrompt, r.program),
            System.nanoTime() - r.startedAt, viewers.size());
    }

    /** A running computer's label, or null for none. Server thread. */
    public String label(int id) {
        Running r = running.get(id);
        if (r == null) return null;
        String[] label = new String[1];
        withBlockEntity(r, be -> label[0] = be.label());
        return label[0];
    }

    /** How many devices a running computer's network has. Server thread. */
    public int deviceCount(int id) {
        Running r = running.get(id);
        return r == null || !(devices(r).getFirst() instanceof Number n) ? 0 : n.intValue();
    }

    /**
     * A computer's memory and CPU use as the VM measures it (compute-protocol's {@code
     * msg::STATS_REPLY}): CPU is how many nanoseconds it ran in the last {@code windowNanos}.
     */
    public record Stats(long memoryUsed, long memoryPeak, long memoryLimit, long cpuNanos, long windowNanos) {
    }

    /** The calls programs made that ran on the server thread so far, and the time they took. */
    public long[] callsRun() {
        return new long[] {calls.ranTotal(), calls.nanosTotal()};
    }

    /** Asks the VM about a computer. Completes with null if it doesn't run it or doesn't answer. */
    public CompletableFuture<Stats> stats(int id) {
        int call = lastStatsCall.incrementAndGet();
        CompletableFuture<Stats> answer = new CompletableFuture<>();
        statsWaiters.put(call, answer);
        vm.send(Messages.STATS, id, call, new byte[0]);
        return answer.completeOnTimeout(null, 2, TimeUnit.SECONDS).whenComplete((s, e) -> statsWaiters.remove(call));
    }

    /** Turns a computer off as its power button does. Returns false if it wasn't running. Server thread. */
    public boolean shutdown(int id) {
        Running r = running.get(id);
        if (r == null || r.state != Messages.STATE_RUNNING) return false;
        powerOff(r);
        return true;
    }

    /** Stops a computer's program at once (a Handheld Programmer's Stop). */
    public void stopProgram(int id) {
        if (running.containsKey(id)) vm.send(Messages.STOP_PROGRAM, id, 0, new byte[0]);
    }

    /** Streams a computer's screen to a player's output panel, starting with all of it. */
    public void watch(int id, ServerPlayer player) {
        watchers.computeIfAbsent(id, k -> ConcurrentHashMap.newKeySet()).add(player);
        if (running.containsKey(id)) vm.send(Messages.RESYNC, id, 0, new byte[0]);
    }

    /** Stops streaming a computer's screen to a player. */
    public void unwatch(int id, ServerPlayer player) {
        watchers.computeIfPresent(id, (k, set) -> {
            set.remove(player);
            return set.isEmpty() ? null : set;
        });
    }

    /** Stops streaming any computer's screen to a player, who closed the editor or left. */
    public void unwatchAll(ServerPlayer player) {
        for (Integer id : watchers.keySet()) unwatch(id, player);
    }

    public void removeViewer(int id, ServerPlayer player) {
        Running r = running.get(id);
        if (r != null) r.viewers.remove(player);
    }

    /**
     * The power button on a player's open screen: turns the computer on as using its block
     * does, or off as if its program had shut it down. Its screen stays open either way.
     * Server thread.
     */
    public void onPower(ComputerPowerPayload payload, ServerPlayer player) {
        if (!(player.containerMenu instanceof ComputerMenu menu) || menu.computer() != payload.computer()) return;
        Running r = running.get(payload.computer());
        // A computer that couldn't turn on for want of parts has nothing running to switch.
        if (r == null || payload.on() == (r.state == Messages.STATE_RUNNING)) return;
        if (payload.on()) withBlockEntity(r, ComputerBlockEntity::turnOn);
        else powerOff(r);
    }

    /**
     * Turns computer {@code r} off, keeping its viewers so they see it start again. The VM
     * forgets it, so this reports the state the VM would have.
     */
    private void powerOff(Running r) {
        r.generation++;
        r.pendingStart = false;
        toStart.remove(r.id);
        calls.cancelAll(r.id);
        vm.send(Messages.STOP, r.id, 0, new byte[0]);
        r.state = Messages.STATE_OFF;
        r.atPrompt = false;
        r.program = null;
        CompletableFuture<Integer> waiter = stateWaiters.remove(r.id);
        if (waiter != null) waiter.complete(Messages.STATE_OFF);
        sendToViewers(r, new ComputerStatePayload(r.id, Messages.STATE_OFF, ""));
        withBlockEntity(r, be -> {
            be.setOn(false);
            RedstoneInterfaces.computerStopped((ServerLevel) be.getLevel(), be.getBlockPos());
        });
    }

    /** An input event from a player's open screen. Server thread. */
    public void onInput(ComputerInputPayload payload, ServerPlayer player) {
        if (!(player.containerMenu instanceof ComputerMenu menu) || menu.computer() != payload.computer()) return;
        if (!running.containsKey(payload.computer()) || !isValidEvent(payload.event())) return;
        vm.send(Messages.EVENT, payload.computer(), 0, payload.event());
    }

    static boolean isValidEvent(byte[] encoded) {
        try {
            if (!(Values.decode(encoded) instanceof List<?> event) || event.isEmpty()) return false;
            if (!(event.get(0) instanceof String name)) return false;
            return switch (name) {
                case "key" -> event.size() == 3
                    && event.get(1) instanceof Long
                    && event.get(2) instanceof Boolean;
                case "key_up" -> event.size() == 2
                    && event.get(1) instanceof Long;
                case "char" -> event.size() == 2
                    && event.get(1) instanceof String s
                    && !s.isEmpty() && s.length() <= 2 && s.codePointCount(0, s.length()) == 1;
                case "paste" -> event.size() == 2
                    && event.get(1) instanceof String s
                    && !s.isEmpty() && s.length() <= MAX_PASTE_CHARS;
                case "terminate" -> event.size() == 1;
                case "mouse_click", "mouse_up", "mouse_drag", "mouse_scroll" -> event.size() == 4
                    && event.get(1) instanceof Long
                    && event.get(2) instanceof Long
                    && event.get(3) instanceof Long;
                default -> false;
            };
        } catch (Values.DecodeException e) {
            return false;
        }
    }

    // ---- messages from the VM (bridge thread) ----

    @Override
    public void onMessage(int kind, int computer, int call, byte[] payload) {
        Running r = running.get(computer);
        switch (kind) {
            case Messages.SCREEN -> {
                if (r != null) sendToViewers(r, new ScreenUpdatePayload(computer, payload));
            }
            case Messages.STATE -> {
                if (!(decode(payload) instanceof List<?> list) || list.size() != 2
                    || !(list.get(0) instanceof Long state) || !(list.get(1) instanceof String message)) {
                    return;
                }
                // A computer queued to start hasn't sent START yet: any state arriving now belongs
                // to the previous run and must not clobber the restart.
                if (r != null && r.pendingStart) return;
                CompletableFuture<Integer> waiter = stateWaiters.remove(computer);
                if (waiter != null) waiter.complete(state.intValue());
                if (r == null) return;
                long gen = r.generation;
                r.state = state.intValue();
                ComputerStatePayload statePayload = new ComputerStatePayload(computer, state.intValue(), message);
                if (state == Messages.STATE_CRASHED) {
                    Compute.LOGGER.warn("Computer {} crashed: {}", computer, statePayload.message());
                }
                sendToViewers(r, statePayload);
                boolean on = state == Messages.STATE_RUNNING;
                server.execute(() -> {
                    if (r.generation != gen || r.pendingStart) return;
                    withBlockEntity(r, be -> {
                        be.setOn(on);
                        if (!on) RedstoneInterfaces.computerStopped((ServerLevel) be.getLevel(), be.getBlockPos());
                    });
                });
            }
            case Messages.LABEL -> {
                if (r == null) return;
                Object label = decode(payload);
                if (label == null || label instanceof String) {
                    server.execute(() -> withBlockEntity(r, be -> be.setLabel((String) label)));
                }
            }
            case Messages.PROGRAM -> {
                if (r == null) return;
                Object program = decode(payload);
                if (program == null || program instanceof String) {
                    r.program = (String) program;
                    r.atPrompt = program == null;
                }
            }
            case Messages.LINK_SET -> {
                if (decode(payload) instanceof Boolean on) {
                    server.execute(() -> {
                        LinkCards.get(server).setLinking(computer, on);
                        LinkCards.changed(server);
                        // Now that it uses linking, its drive is recorded for the cards.
                        Running linked = running.get(computer);
                        if (linked != null) withBlockEntity(linked, be -> LinkCards.driveChanged(server, computer, be.drive()));
                    });
                }
            }
            case Messages.LINK_REMOVE -> {
                if (decode(payload) instanceof Long card) {
                    server.execute(() -> {
                        if (LinkCards.get(server).remove(computer, card.intValue())) LinkCards.changed(server);
                        sendLinks(computer);
                    });
                }
            }
            case Messages.FILES_REPLY, Messages.FILES_ERROR -> files.onReply(kind, call, payload);
            // The record's computer ID is the wall's.
            case Messages.MONITOR -> monitors.forward(computer, payload);
            case Messages.CALL -> {
                // A call sent just before the computer was turned off has no one to answer.
                if (r == null || r.state != Messages.STATE_RUNNING) return;
                if (!(decode(payload) instanceof List<?> list) || list.isEmpty() || !(list.getFirst() instanceof String method)) {
                    replyError(computer, call, "RuntimeError", "malformed call");
                    return;
                }
                if (calls.add(new CallQueue.Call(computer, call, method, new ArrayList<>(list.subList(1, list.size()))),
                    runner)) {
                    scheduleDrain();
                }
            }
            case Messages.CANCEL -> calls.cancel(computer, call);
            case Messages.STATS_REPLY -> {
                CompletableFuture<Stats> waiter = statsWaiters.remove(call);
                if (waiter == null) return;
                if (decode(payload) instanceof List<?> l && l.size() == 5
                    && l.stream().allMatch(Long.class::isInstance)) {
                    waiter.complete(new Stats((Long) l.get(0), (Long) l.get(1), (Long) l.get(2), (Long) l.get(3),
                        (Long) l.get(4)));
                } else {
                    waiter.complete(null);
                }
            }
            default -> {
            }
        }
    }

    @Override
    public void onClosed() {
        files.onClosed();
        for (CompletableFuture<Stats> waiter : statsWaiters.values()) waiter.complete(null);
        // The VM is gone: every computer stopped. The VM manager restarts it and then calls
        // restartAll(), which starts again the computers that are still on. Nobody waits for
        // the calls it made any more.
        calls.clear();
        if (vm.isStopped()) return;
        Long restarted = restartedAt;
        boolean looping = restarted != null && System.nanoTime() - restarted < CRASH_LOOP_NANOS;
        String message = looping
            ? "The computer VM stopped again soon after restarting. Use the computer to turn it on"
            : "The computer VM stopped";
        if (looping) Compute.LOGGER.error("Compute VM stopped again within a minute of restarting its computers;"
            + " leaving them off until players turn them on");
        List<Running> toTurnOff = looping ? new ArrayList<>() : null;
        for (Running r : running.values()) {
            r.state = Messages.STATE_CRASHED;
            sendToViewers(r, new ComputerStatePayload(r.id, r.state, message));
            if (looping) toTurnOff.add(r);
        }
        if (toTurnOff != null && !toTurnOff.isEmpty()) {
            server.execute(() -> {
                for (Running r : toTurnOff) {
                    withBlockEntity(r, be -> {
                        be.setOn(false);
                        RedstoneInterfaces.computerStopped((ServerLevel) be.getLevel(), be.getBlockPos());
                    });
                }
            });
        }
    }

    /** Starts every computer that was running before the VM restarted. Server thread. */
    public void restartAll() {
        restartedAt = System.nanoTime();
        monitors.vmRestarted();
        for (Running r : running.values()) {
            withBlockEntity(r, be -> {
                if (be.isOn()) {
                    r.generation++;
                    r.pendingStart = false;
                    r.state = Messages.STATE_RUNNING;
                    be.resetRedstone();
                    sendStart(r, be.label());
                }
            });
        }
    }

    private static Object decode(byte[] payload) {
        try {
            return Values.decode(payload);
        } catch (Values.DecodeException e) {
            return null;
        }
    }

    private void withBlockEntity(Running r, java.util.function.Consumer<ComputerBlockEntity> action) {
        ServerLevel level = server.getLevel(r.dimension);
        if (level != null && level.isLoaded(r.pos)
            && level.getBlockEntity(r.pos) instanceof ComputerBlockEntity be && be.computerId() == r.id) {
            action.accept(be);
        }
    }

    private void sendToViewers(Running r, CustomPacketPayload payload) {
        Set<ServerPlayer> watching = watchers.get(r.id);
        if (r.viewers.isEmpty() && (watching == null || watching.isEmpty())) return;
        ClientboundCustomPayloadPacket packet = new ClientboundCustomPayloadPacket(payload);
        for (ServerPlayer viewer : r.viewers) {
            if (!viewer.hasDisconnected()) viewer.connection.send(packet);
        }
        if (watching == null) return;
        for (ServerPlayer watcher : watching) {
            if (watcher.hasDisconnected()) watching.remove(watcher);
            else if (!r.viewers.contains(watcher)) watcher.connection.send(packet);
        }
    }

    /** The next power state computer {@code id} reports (a {@code Messages.STATE_*} code). */
    public CompletableFuture<Integer> nextState(int id) {
        CompletableFuture<Integer> waiter = new CompletableFuture<>();
        stateWaiters.put(id, waiter);
        return waiter;
    }

    /**
     * Starts a computer with no block, waits for its program to run and end, and stops it:
     * the server smoke test's check that the VM really runs programs.
     */
    public CompletableFuture<Boolean> selfTest() {
        int id = Integer.MAX_VALUE;
        // A program that ends, on a drive of its own; without one the computer would run
        // the terminal and wait.
        ComputerSpecs specs = ComputerSpecs.of(id, 1024 * 1024, 1, 1).specs();
        try {
            Files.createDirectories(driveDir(id));
            Files.writeString(driveDir(id).resolve("startup.py"), "print('self-test')\n");
        } catch (IOException e) {
            Compute.LOGGER.error("Cannot write the self-test program", e);
            return CompletableFuture.completedFuture(false);
        }
        CompletableFuture<Integer> started = new CompletableFuture<>();
        stateWaiters.put(id, started);
        sendStart(id, specs, null, List.of(0, List.of()));
        return started
            .thenCompose(state -> {
                CompletableFuture<Integer> ended = new CompletableFuture<>();
                stateWaiters.put(id, ended);
                // Waiters complete on the bridge thread before it reads the next message, so
                // the end can't be missed between these two steps.
                return state == Messages.STATE_RUNNING ? ended : CompletableFuture.completedFuture(state);
            })
            .orTimeout(30, java.util.concurrent.TimeUnit.SECONDS)
            .handle((state, error) -> {
                stateWaiters.remove(id);
                vm.send(Messages.STOP, id, 0, new byte[0]);
                return error == null && state == Messages.STATE_OFF;
            });
    }
}
