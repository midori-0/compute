package io.github.midori0.compute;

import com.mojang.brigadier.CommandDispatcher;
import io.github.midori0.compute.admin.ComputeCommands;
import io.github.midori0.compute.cable.CableBlock;
import io.github.midori0.compute.cable.LevelCables;
import io.github.midori0.compute.cable.Renaming;
import io.github.midori0.compute.computer.ServerComputers;
import io.github.midori0.compute.config.ServerConfig;
import io.github.midori0.compute.device.Recipes;
import io.github.midori0.compute.disc.RomDiscs;
import io.github.midori0.compute.disc.SharedDiscData;
import io.github.midori0.compute.drive.BurningDrives;
import io.github.midori0.compute.network.ClientDispatch;
import io.github.midori0.compute.network.ComputerInputPayload;
import io.github.midori0.compute.network.ComputerPowerPayload;
import io.github.midori0.compute.network.ComputerStatePayload;
import io.github.midori0.compute.network.ProgrammerOpenPayload;
import io.github.midori0.compute.network.ProgrammerReplyPayload;
import io.github.midori0.compute.network.ProgrammerRequestPayload;
import io.github.midori0.compute.network.ProgrammerStatusPayload;
import io.github.midori0.compute.network.OpenRenamePayload;
import io.github.midori0.compute.network.RenameDevicePayload;
import io.github.midori0.compute.network.ScreenUpdatePayload;
import io.github.midori0.compute.network.ServerDataPayload;
import io.github.midori0.compute.network.MonitorUpdatePayload;
import io.github.midori0.compute.network.MonitorViewPayload;
import io.github.midori0.compute.monitor.MonitorWalls;
import io.github.midori0.compute.monitor.ServerMonitors;
import io.github.midori0.compute.platform.Platform;
import io.github.midori0.compute.programmer.ProgrammerSessions;
import io.github.midori0.compute.vm.VmFiles;
import io.github.midori0.compute.vm.VmManager;
import net.minecraft.Util;
import net.minecraft.commands.CommandSourceStack;
import net.minecraft.core.BlockPos;
import net.minecraft.network.protocol.common.ClientboundCustomPayloadPacket;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.server.packs.resources.ResourceManager;
import net.minecraft.server.packs.resources.SimplePreparableReloadListener;
import net.minecraft.util.profiling.ProfilerFiller;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.decoration.ItemFrame;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.block.state.BlockState;

import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Map;
import java.util.concurrent.CompletableFuture;

/**
 * Loader-independent entry point. Each loader module calls these methods from its own
 * entrypoint and lifecycle events.
 */
public final class ComputeCommon {
    /** Environment variable that makes the server stop as soon as it has started (used by CI). */
    private static final String SMOKE_TEST_ENV = "COMPUTE_SMOKE_TEST";
    /**
     * Vanilla has no block that stores energy, so for the smoke test the loaders give
     * lodestones a storage holding this much of {@link #TEST_ENERGY_CAPACITY}, which takes
     * energy in but gives none out.
     */
    public static final long TEST_ENERGY_STORED = 4000;
    public static final long TEST_ENERGY_CAPACITY = 10000;

    private static Platform platform;
    private static VmManager vm;
    private static volatile ServerComputers computers;
    private static volatile ServerMonitors monitors;
    private static volatile ProgrammerSessions programmers;
    private static volatile VmFiles files;
    private static volatile ServerConfig config = ServerConfig.DEFAULTS;
    private static volatile Map<ResourceLocation, RomDiscs.RomDisc> romDiscs = Map.of();
    private static volatile MinecraftServer server;

    /** What the server loads with its data packs. */
    private record ServerData(ServerConfig config, Map<ResourceLocation, RomDiscs.RomDisc> romDiscs) {
    }

    private ComputeCommon() {
    }

    public static void init(Platform platform) {
        ComputeCommon.platform = platform;
        Compute.LOGGER.info("{} loading on {}", Compute.MOD_NAME, platform.loaderName());
        ComputeContent.register(platform);
        platform.serverbound(ComputerInputPayload.TYPE, ComputerInputPayload.CODEC, (payload, player) -> {
            ServerComputers c = computers;
            if (c != null) c.onInput(payload, player);
        });
        platform.serverbound(ComputerPowerPayload.TYPE, ComputerPowerPayload.CODEC, (payload, player) -> {
            ServerComputers c = computers;
            if (c != null) c.onPower(payload, player);
        });
        platform.clientbound(ScreenUpdatePayload.TYPE, ScreenUpdatePayload.CODEC, p -> ClientDispatch.screen.accept(p));
        platform.clientbound(ComputerStatePayload.TYPE, ComputerStatePayload.CODEC, p -> ClientDispatch.state.accept(p));
        platform.serverbound(RenameDevicePayload.TYPE, RenameDevicePayload.CODEC, Renaming::rename);
        platform.clientbound(OpenRenamePayload.TYPE, OpenRenamePayload.CODEC, p -> ClientDispatch.openRename.accept(p));
        platform.clientbound(ServerDataPayload.TYPE, ServerDataPayload.CODEC, p -> ClientDispatch.serverData.accept(p));
        platform.clientbound(MonitorUpdatePayload.TYPE, MonitorUpdatePayload.CODEC, p -> ClientDispatch.monitor.accept(p));
        platform.serverbound(MonitorViewPayload.TYPE, MonitorViewPayload.CODEC, (payload, player) -> {
            ServerMonitors m = monitors;
            if (m != null) m.onView(payload, player);
        });
        platform.serverbound(ProgrammerRequestPayload.TYPE, ProgrammerRequestPayload.CODEC, (payload, player) -> {
            ProgrammerSessions p = programmers;
            if (p != null) p.onRequest(payload, player);
        });
        platform.clientbound(ProgrammerOpenPayload.TYPE, ProgrammerOpenPayload.CODEC,
            p -> ClientDispatch.programmerOpen.accept(p));
        platform.clientbound(ProgrammerReplyPayload.TYPE, ProgrammerReplyPayload.CODEC,
            p -> ClientDispatch.programmerReply.accept(p));
        platform.clientbound(ProgrammerStatusPayload.TYPE, ProgrammerStatusPayload.CODEC,
            p -> ClientDispatch.programmerStatus.accept(p));
        // Read with the data packs, so on a worker thread, at start and on /reload.
        platform.serverReloadListener("server_data", new SimplePreparableReloadListener<ServerData>() {
            @Override
            protected ServerData prepare(ResourceManager manager, ProfilerFiller profiler) {
                ServerConfig loaded = ServerConfig.load(platform.configDir().resolve(ServerConfig.FILE_NAME),
                    Compute.LOGGER::warn);
                return new ServerData(loaded, RomDiscs.load(manager, loaded.disc(),
                    platform.gameDir().resolve(".compute").resolve("rom-discs"), Compute.LOGGER::warn));
            }

            @Override
            protected void apply(ServerData loaded, ResourceManager manager, ProfilerFiller profiler) {
                boolean resized = loaded.config().monitor().pixelsPerBlock() != config.monitor().pixelsPerBlock();
                boolean romsChanged = !loaded.romDiscs().equals(romDiscs);
                config = loaded.config();
                romDiscs = Map.copyOf(loaded.romDiscs());
                Recipes.invalidate();
                SharedDiscData.set(loaded.config().disc(), loaded.config().drive(), RomDiscs.infos(loaded.romDiscs()));
                MinecraftServer s = server;
                if (s != null) s.getPlayerList().getPlayers().forEach(ComputeCommon::sendServerData);
                ServerMonitors m = monitors;
                if (resized && m != null) m.settingsChanged();
                if (romsChanged) LevelCables.refreshRomDrives();
                Path cacheDir = platform.gameDir().resolve(".compute").resolve("rom-discs");
                Util.ioPool().execute(() -> RomDiscs.removeUnused(cacheDir, romDiscs, Compute.LOGGER::warn));
            }
        });
        platform.onPlayerJoin(ComputeCommon::sendServerData);
    }

    private static void sendServerData(ServerPlayer player) {
        ServerDataPayload payload = ServerDataPayload.of(config.disc(), config.drive(),
            new ArrayList<>(RomDiscs.infos(romDiscs).values()), config.monitor());
        player.connection.send(new ClientboundCustomPayloadPacket(payload));
    }

    /** A ROM disc the server's data packs provide, or null. */
    public static RomDiscs.RomDisc romDisc(ResourceLocation id) {
        return id == null ? null : romDiscs.get(id);
    }

    /** The server config as last loaded; its defaults until the server has loaded it. */
    public static ServerConfig config() {
        return config;
    }

    public static Platform platform() {
        return platform;
    }

    /** The Handheld Programmers' editor sessions, or {@code null} when no server runs. */
    public static ProgrammerSessions programmers() {
        return programmers;
    }

    /** The computers of the running server, or {@code null} when no server runs. */
    public static ServerComputers computers() {
        return computers;
    }

    /** The monitor walls of the running server, or {@code null} when no server runs. */
    public static ServerMonitors monitors() {
        return monitors;
    }

    /** Called before the server loads its worlds. */
    public static void onServerStarting(MinecraftServer server) {
        ComputeCommon.server = server;
        vm = new VmManager(platform.gameDir());
        files = new VmFiles(vm);
        ServerMonitors m = new ServerMonitors(server, vm);
        monitors = m;
        ServerComputers c = new ServerComputers(server, vm, files, m);
        computers = c;
        programmers = new ProgrammerSessions(server, files);
        vm.start(c, () -> server.execute(c::restartAll));
    }

    /** Adds the admin commands, when the server sets up its commands. */
    public static void registerCommands(CommandDispatcher<CommandSourceStack> dispatcher) {
        ComputeCommands.register(dispatcher);
    }

    /** Whether this is the server smoke test's run. */
    public static boolean smokeTest() {
        return "1".equals(System.getenv(SMOKE_TEST_ENV));
    }

    public static void onServerStarted(MinecraftServer server) {
        if (LoadTest.requested() && computers != null) {
            LoadTest.run(server, computers);
        } else if (smokeTest()) {
            ServerComputers c = computers;
            if (vm == null || !vm.isRunning() || c == null) {
                smokeResult(server, false);
                return;
            }
            c.selfTest()
                .thenCompose(ok -> ok ? filesSelfTest(server) : CompletableFuture.completedFuture(false))
                .thenCompose(ok -> ok ? DeviceSelfTest.run(server, c) : CompletableFuture.completedFuture(false))
                .thenCompose(ok -> ok ? VanillaSelfTest.run(server, c) : CompletableFuture.completedFuture(false))
                .thenCompose(ok -> ok ? DriveSelfTest.run(server, c) : CompletableFuture.completedFuture(false))
                .thenCompose(ok -> ok ? MonitorSelfTest.run(server, c) : CompletableFuture.completedFuture(false))
                .thenCompose(ok -> ok ? AdminSelfTest.run(server, c) : CompletableFuture.completedFuture(false))
                .thenAccept(ok -> server.execute(() -> smokeResult(server, ok)));
        }
    }

    /** Writes and reads back a file through the VM, as the Handheld Programmer does. */
    private static java.util.concurrent.CompletableFuture<Boolean> filesSelfTest(MinecraftServer server) {
        ProgrammerSessions p = programmers;
        if (p == null) return java.util.concurrent.CompletableFuture.completedFuture(false);
        java.nio.file.Path disc = p.discDir(Integer.MAX_VALUE);
        byte[] data = "print('self-test')\n".getBytes(java.nio.charset.StandardCharsets.UTF_8);
        return files.request(disc, 32 * 1024, false, false, "write", "/self-test.py", data)
            .thenCompose(w -> files.request(disc, 32 * 1024, false, false, "read", "/self-test.py", 1024L))
            .thenApply(r -> r.ok() && java.util.Arrays.equals(data, (byte[]) r.value()));
    }

    private static void smokeResult(MinecraftServer server, boolean ok) {
        Compute.LOGGER.info("[compute-smoke] {} on {}", ok ? "PASS" : "FAIL", platform.loaderName());
        server.halt(false);
    }

    /** Called at the end of every server tick. */
    public static void onServerTick(MinecraftServer server) {
        // First, so a burn that ends is announced with this tick's changes.
        BurningDrives.tick();
        // Before the cables, so connectors look at walls as they now are.
        MonitorWalls.tickAll();
        LevelCables.tickAll();
        ServerMonitors m = monitors;
        if (m != null) m.tick();
        ServerComputers c = computers;
        if (c != null) c.onTick();
        ProgrammerSessions p = programmers;
        if (p != null) p.tick();
    }

    /** A chunk finished loading. Any thread: the cables are told on the server thread. */
    public static void onChunkLoad(ServerLevel level, ChunkPos chunk) {
        if (level.getServer().isSameThread()) {
            LevelCables.chunkLoaded(level, chunk);
        } else {
            level.getServer().execute(() -> LevelCables.chunkLoaded(level, chunk));
        }
    }

    /** A chunk is unloading. Any thread: the cables are told on the server thread. */
    public static void onChunkUnload(ServerLevel level, ChunkPos chunk) {
        if (level.getServer().isSameThread()) {
            LevelCables.chunkUnloaded(level, chunk);
        } else {
            level.getServer().execute(() -> LevelCables.chunkUnloaded(level, chunk));
        }
    }

    /**
     * An entity joined or left a server level. An item frame's coming or going changes what
     * connectors facing its space attach. Server thread.
     */
    public static void onEntityChanged(ServerLevel level, Entity entity) {
        if (entity instanceof ItemFrame frame) LevelCables.of(level).entityChanged(frame.getPos());
    }

    /**
     * Called on the server before a player breaks a block. Returns whether it should break
     * as usual; mining a connector removes only the connector.
     */
    public static boolean beforeBlockBreak(Level level, Player player, BlockPos pos, BlockState state) {
        if (state.getBlock() instanceof CableBlock cable && level instanceof ServerLevel serverLevel) {
            return cable.beforeBreak(serverLevel, pos, state, player);
        }
        return true;
    }

    public static void onServerStopping(MinecraftServer server) {
        ComputeCommon.server = null;
        LevelCables.clear();
        MonitorWalls.clear();
        BurningDrives.clear();
        Recipes.invalidate();
        computers = null;
        monitors = null;
        programmers = null;
        files = null;
        if (vm != null) {
            vm.stop();
            vm = null;
        }
    }
}
