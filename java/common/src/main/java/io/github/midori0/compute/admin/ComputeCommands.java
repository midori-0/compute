package io.github.midori0.compute.admin;

import com.mojang.brigadier.CommandDispatcher;
import com.mojang.brigadier.arguments.IntegerArgumentType;
import com.mojang.brigadier.arguments.StringArgumentType;
import com.mojang.brigadier.builder.LiteralArgumentBuilder;
import io.github.midori0.compute.Compute;
import io.github.midori0.compute.ComputeCommon;
import io.github.midori0.compute.computer.ComputerBlockEntity;
import io.github.midori0.compute.computer.ServerComputers;
import io.github.midori0.compute.disc.Sizes;
import net.minecraft.ChatFormatting;
import net.minecraft.Util;
import net.minecraft.commands.CommandSourceStack;
import net.minecraft.commands.Commands;
import net.minecraft.core.BlockPos;
import net.minecraft.network.chat.ClickEvent;
import net.minecraft.network.chat.Component;
import net.minecraft.network.chat.HoverEvent;
import net.minecraft.network.chat.MutableComponent;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.world.phys.BlockHitResult;
import net.minecraft.world.phys.HitResult;

import java.nio.file.Path;
import java.util.List;
import java.util.Locale;
import java.util.Set;
import java.util.concurrent.CompletableFuture;

/**
 * The admin commands, for operators: {@code /compute list}, {@code inspect},
 * {@code shutdown}, {@code kill} and {@code ls}. A command takes a computer's ID, or with
 * none the computer the player looks at.
 *
 * <p>What comes from the VM (memory and CPU) or from files (a drive's contents) arrives
 * later, and the answer is sent then, on the server thread, so the tick never waits.
 */
public final class ComputeCommands {
    /** Rows on a page of {@code /compute list}. */
    static final int PAGE = 20;
    /** The most things {@code /compute ls} shows of a folder. */
    static final int LS_LIMIT = 100;
    private static final Set<String> VANILLA_DIMENSIONS = Set.of("overworld", "the_nether", "the_end");

    private ComputeCommands() {
    }

    /** Something done to one computer, picked by ID. */
    private interface OnComputer {
        int run(CommandSourceStack source, int id);
    }

    public static void register(CommandDispatcher<CommandSourceStack> dispatcher) {
        dispatcher.register(Commands.literal("compute")
            .requires(source -> source.hasPermission(2))
            .then(Commands.literal("list")
                .executes(c -> list(c.getSource(), 1))
                .then(Commands.argument("page", IntegerArgumentType.integer(1))
                    .executes(c -> list(c.getSource(), IntegerArgumentType.getInteger(c, "page")))))
            .then(onComputer("inspect", ComputeCommands::inspect))
            .then(onComputer("shutdown", ComputeCommands::shutdown))
            .then(onComputer("kill", ComputeCommands::kill))
            .then(Commands.literal("ls")
                .executes(c -> withLookedAt(c.getSource(), (s, id) -> ls(s, id, "")))
                .then(Commands.argument("id", IntegerArgumentType.integer(0))
                    .executes(c -> ls(c.getSource(), IntegerArgumentType.getInteger(c, "id"), ""))
                    .then(Commands.argument("path", StringArgumentType.greedyString())
                        .executes(c -> ls(c.getSource(), IntegerArgumentType.getInteger(c, "id"),
                            StringArgumentType.getString(c, "path")))))));
    }

    private static LiteralArgumentBuilder<CommandSourceStack> onComputer(String name, OnComputer action) {
        return Commands.literal(name)
            .executes(c -> withLookedAt(c.getSource(), action))
            .then(Commands.argument("id", IntegerArgumentType.integer(0))
                .executes(c -> action.run(c.getSource(), IntegerArgumentType.getInteger(c, "id"))));
    }

    /** Runs {@code action} on the computer the player looks at. */
    private static int withLookedAt(CommandSourceStack source, OnComputer action) {
        ServerPlayer player = source.getPlayer();
        if (player == null) {
            source.sendFailure(Component.translatable("command.compute.give_id"));
            return 0;
        }
        HitResult hit = player.pick(player.blockInteractionRange(), 0, false);
        if (hit.getType() == HitResult.Type.BLOCK && hit instanceof BlockHitResult block
            && player.serverLevel().getBlockEntity(block.getBlockPos()) instanceof ComputerBlockEntity be) {
            if (be.computerId() < 0) {
                // It was never turned on, so it has no ID yet.
                source.sendFailure(Component.translatable("command.compute.looked_at_off"));
                return 0;
            }
            return action.run(source, be.computerId());
        }
        source.sendFailure(Component.translatable("command.compute.look_or_id"));
        return 0;
    }

    /** Computer {@code id}, or null after saying it isn't running. */
    private static ServerComputers.Info running(CommandSourceStack source, int id) {
        ServerComputers computers = ComputeCommon.computers();
        ServerComputers.Info info = computers == null ? null : computers.info(id);
        if (info == null) source.sendFailure(Component.translatable("command.compute.not_running", id));
        return info;
    }

    // ---- list ----

    private static int list(CommandSourceStack source, int page) {
        ServerComputers computers = ComputeCommon.computers();
        if (computers == null) {
            source.sendSuccess(() -> Component.translatable("command.compute.list.none"), false);
            return 0;
        }
        List<ServerComputers.Info> all = computers.runningInfo();
        if (all.isEmpty()) {
            source.sendSuccess(() -> Component.translatable("command.compute.list.none"), false);
            return 0;
        }
        int pages = (all.size() + PAGE - 1) / PAGE;
        if (page > pages) {
            source.sendFailure(Component.translatable("command.compute.list.no_page", page, pages));
            return 0;
        }
        List<ServerComputers.Info> rows = all.subList((page - 1) * PAGE, Math.min(page * PAGE, all.size()));
        List<String> labels = rows.stream().map(i -> computers.label(i.id())).toList();
        List<CompletableFuture<ServerComputers.Stats>> stats = rows.stream().map(i -> computers.stats(i.id())).toList();
        CompletableFuture.allOf(stats.toArray(CompletableFuture[]::new)).thenRunAsync(() -> {
            MutableComponent out = all.size() == 1
                ? Component.translatable("command.compute.list.one")
                : Component.translatable("command.compute.list.many", all.size());
            if (pages > 1) out = Component.translatable("command.compute.list.page", out, page, pages);
            for (int k = 0; k < rows.size(); k++) {
                out.append("\n").append(row(rows.get(k), labels.get(k), stats.get(k).join()));
            }
            MutableComponent message = out;
            source.sendSuccess(() -> message, false);
        }, source.getServer()).exceptionally(e -> failed(source, e));
        return rows.size();
    }

    private static Component row(ServerComputers.Info info, String label, ServerComputers.Stats stats) {
        Component name = label == null
            ? Component.translatable("command.compute.no_label").withStyle(ChatFormatting.GRAY)
            : Component.literal(label);
        Component doing = info.activity().program() != null
            ? Component.literal(program(info.activity().program()))
            : Component.translatable(info.activity().atPrompt() ? "command.compute.at_prompt" : "command.compute.starting");
        Component memory = stats == null
            ? Component.translatable("command.compute.memory_unknown").withStyle(ChatFormatting.GRAY)
            : Component.translatable("command.compute.of", Sizes.format(stats.memoryUsed()),
                Sizes.format(stats.memoryLimit()));
        return Component.empty().append(id(info.id())).append("  ").append(name).append("  ").append(doing)
            .append("  ").append(memory).append("  ").append(where(info, false));
    }

    // ---- inspect ----

    private static int inspect(CommandSourceStack source, int id) {
        ServerComputers.Info info = running(source, id);
        ServerComputers computers = ComputeCommon.computers();
        if (info == null || computers == null) return 0;
        String label = computers.label(id);
        int devices = computers.deviceCount(id);
        Path drive = computers.driveDir(info.specs().drive());
        CompletableFuture<DriveFiles.Use> disk = CompletableFuture.supplyAsync(() -> DriveFiles.use(drive), Util.ioPool())
            .exceptionally(e -> null);
        computers.stats(id).thenCombine(disk, (stats, use) -> inspection(info, label, devices, stats, use))
            .thenAcceptAsync(out -> source.sendSuccess(() -> out, false), source.getServer())
            .exceptionally(e -> failed(source, e));
        return 1;
    }

    private static Component inspection(ServerComputers.Info info, String label, int devices,
                                        ServerComputers.Stats stats, DriveFiles.Use use) {
        MutableComponent out = label == null
            ? Component.translatable("command.compute.inspect.title", info.id())
            : Component.translatable("command.compute.inspect.title_label", info.id(), label);
        String on = AdminText.duration(info.onNanos());
        String program = info.activity().program();
        line(out, program != null ? Component.translatable("command.compute.inspect.running", program(program), on)
            : Component.translatable(info.activity().atPrompt()
                ? "command.compute.inspect.at_prompt" : "command.compute.inspect.starting", on));
        line(out, where(info, true));
        if (stats == null) {
            line(out, Component.translatable("command.compute.inspect.no_stats"));
        } else {
            line(out, Component.translatable("command.compute.inspect.memory", Sizes.format(stats.memoryUsed()),
                Sizes.format(stats.memoryLimit()), Sizes.format(stats.memoryPeak())));
            String cpu = AdminText.percent(stats.cpuNanos(), stats.windowNanos());
            // The window is a minute, less a fraction of a second, once the computer has been on that long.
            line(out, Component.translatable(stats.windowNanos() >= 59_000_000_000L
                ? "command.compute.inspect.cpu" : "command.compute.inspect.cpu_since", cpu));
        }
        long capacity = info.specs().diskCapacity();
        line(out, use == null
            ? Component.translatable("command.compute.inspect.screen_unread", info.specs().width(),
                info.specs().height(), Sizes.format(capacity))
            : Component.translatable("command.compute.inspect.screen", info.specs().width(), info.specs().height(),
                Sizes.format(use.bytes()), Sizes.format(capacity), files(use.files())));
        Component viewers = switch (info.viewers()) {
            case 0 -> Component.translatable("command.compute.inspect.viewers_none");
            case 1 -> Component.translatable("command.compute.inspect.viewers_one");
            default -> Component.translatable("command.compute.inspect.viewers_many", info.viewers());
        };
        line(out, Component.translatable(switch (devices) {
            case 0 -> "command.compute.inspect.devices_none";
            case 1 -> "command.compute.inspect.devices_one";
            default -> "command.compute.inspect.devices_many";
        }, devices, viewers));
        return out;
    }

    private static void line(MutableComponent out, Component line) {
        out.append("\n  ").append(line);
    }

    // ---- shutdown and kill ----

    private static int shutdown(CommandSourceStack source, int id) {
        ServerComputers computers = ComputeCommon.computers();
        if (computers == null || running(source, id) == null || !computers.shutdown(id)) return 0;
        source.sendSuccess(() -> Component.translatable("command.compute.shutdown", id), true);
        return 1;
    }

    private static int kill(CommandSourceStack source, int id) {
        ServerComputers.Info info = running(source, id);
        ServerComputers computers = ComputeCommon.computers();
        if (info == null || computers == null) return 0;
        String program = info.activity().program();
        if (program == null) {
            source.sendFailure(Component.translatable("command.compute.kill.no_program", id));
            return 0;
        }
        computers.stopProgram(id);
        source.sendSuccess(() -> Component.translatable("command.compute.kill", program(program), id), true);
        return 1;
    }

    // ---- ls ----

    private static int ls(CommandSourceStack source, int id, String path) {
        ServerComputers.Info info = running(source, id);
        ServerComputers computers = ComputeCommon.computers();
        if (info == null || computers == null) return 0;
        Path root = computers.driveDir(info.specs().drive());
        Path dir = DriveFiles.resolve(root, path);
        String shown = dir == null ? path.strip() : "/" + root.toAbsolutePath().normalize().relativize(dir)
            .toString().replace('\\', '/');
        CompletableFuture.supplyAsync(() -> DriveFiles.list(root, path), Util.ioPool()).exceptionally(e -> null)
            .thenAcceptAsync(entries -> {
                if (entries == null) {
                    source.sendFailure(Component.translatable("command.compute.ls.no_folder", id, shown));
                    return;
                }
                MutableComponent out = shown.equals("/")
                    ? Component.translatable("command.compute.ls.title", id)
                    : Component.translatable("command.compute.ls.title_in", id, shown);
                if (entries.isEmpty()) line(out, Component.translatable("command.compute.ls.empty"));
                for (DriveFiles.Entry e : entries.subList(0, Math.min(LS_LIMIT, entries.size()))) {
                    line(out, e.folder()
                        ? Component.translatable("command.compute.ls.folder", e.name() + "/", Sizes.format(e.bytes()),
                            files(e.files()))
                        : Component.translatable("command.compute.ls.file", e.name(), Sizes.format(e.bytes())));
                }
                if (entries.size() > LS_LIMIT) {
                    line(out, Component.translatable("command.compute.ls.more", entries.size() - LS_LIMIT));
                }
                source.sendSuccess(() -> out, false);
            }, source.getServer()).exceptionally(e -> failed(source, e));
        return 1;
    }

    /** An answer that couldn't be made, which is a bug: logged, and the operator told. */
    private static Void failed(CommandSourceStack source, Throwable e) {
        Compute.LOGGER.error("A /compute command failed", e);
        source.getServer().execute(() -> source.sendFailure(Component.translatable("command.compute.failed")));
        return null;
    }

    // ---- pieces ----

    /** A computer's ID, clicked to inspect it. */
    private static Component id(int id) {
        return Component.literal(Integer.toString(id)).withStyle(style -> style.withColor(ChatFormatting.AQUA)
            .withClickEvent(new ClickEvent(ClickEvent.Action.RUN_COMMAND, "/compute inspect " + id))
            .withHoverEvent(new HoverEvent(HoverEvent.Action.SHOW_TEXT, Component.translatable("command.compute.click_inspect"))));
    }

    /**
     * Where a computer is, clicked to teleport onto it: "Overworld 120 64 -30", or in full,
     * "In the Overworld at 120 64 -30".
     */
    private static Component where(ServerComputers.Info info, boolean full) {
        BlockPos p = info.pos();
        ResourceLocation dim = info.dimension().location();
        String at = p.getX() + " " + p.getY() + " " + p.getZ();
        boolean vanilla = dim.getNamespace().equals(ResourceLocation.DEFAULT_NAMESPACE)
            && VANILLA_DIMENSIONS.contains(dim.getPath());
        Component name = vanilla
            ? Component.translatable("command.compute.dimension." + dim.getPath() + (full ? ".in" : ""))
            : Component.literal(dim.toString());
        String teleport = String.format(Locale.ROOT, "/execute in %s run tp @s %.1f %d %.1f", dim,
            p.getX() + 0.5, p.getY() + 1, p.getZ() + 0.5);
        MutableComponent text = full
            ? Component.translatable("command.compute.inspect.where", name, at)
            : Component.translatable("command.compute.where", name, at);
        return text.withStyle(style -> style.withClickEvent(new ClickEvent(ClickEvent.Action.RUN_COMMAND, teleport))
            .withHoverEvent(new HoverEvent(HoverEvent.Action.SHOW_TEXT, Component.translatable("command.compute.click_teleport"))));
    }

    /** A program's path as it is shown: on the disk, without the leading slash. */
    private static String program(String path) {
        return path.startsWith("/") ? path.substring(1) : path;
    }

    private static Component files(long n) {
        return n == 0 ? Component.translatable("command.compute.files_none")
            : n == 1 ? Component.translatable("command.compute.files_one")
            : Component.translatable("command.compute.files_many", n);
    }
}
