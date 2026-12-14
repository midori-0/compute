package io.github.midori0.compute;

import io.github.midori0.compute.computer.ComputerBlock;
import io.github.midori0.compute.computer.ComputerBlockEntity;
import io.github.midori0.compute.computer.ServerComputers;
import net.minecraft.commands.CommandSource;
import net.minecraft.commands.CommandSourceStack;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.network.chat.Component;
import net.minecraft.network.chat.contents.PlainTextContents;
import net.minecraft.network.chat.contents.TranslatableContents;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.level.block.Blocks;

import java.io.IOException;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.CopyOnWriteArrayList;
import java.util.concurrent.Executor;
import java.util.concurrent.TimeUnit;
import java.util.function.BooleanSupplier;

/**
 * The server smoke test's check of the admin commands. It runs a program that
 * writes some files and then waits, and sends each command through the server's own
 * dispatcher, as an operator typing it would. Answers are checked by translation key and
 * arguments, so the check doesn't depend on the server's language.
 */
final class AdminSelfTest {
    private static final String PROGRAM = """
        import fs
        import time
        fs.makedirs("lib")
        with open("lib/inside.py", "w") as f:
            f.write("x = 1\\n")
        with open("notes.txt", "w") as f:
            f.write("n" * 1000)
        with open("result.txt", "w") as f:
            f.write("ready")
        while True:
            time.sleep(0.05)
        """;
    private static final int POLLS = 100;

    private AdminSelfTest() {
    }

    /** One command, and what its answer must contain once {@code done} holds. */
    private record Step(String command, String want, BooleanSupplier done) {
    }

    /** Collects what the commands answer. */
    private static final class Answers implements CommandSource {
        final List<Component> messages = new CopyOnWriteArrayList<>();

        @Override
        public void sendSystemMessage(Component message) {
            messages.add(message);
        }

        @Override
        public boolean acceptsSuccess() {
            return true;
        }

        @Override
        public boolean acceptsFailure() {
            return true;
        }

        @Override
        public boolean shouldInformAdmins() {
            return false;
        }
    }

    static CompletableFuture<Boolean> run(MinecraftServer server, ServerComputers computers) {
        CompletableFuture<Boolean> result = new CompletableFuture<>();
        server.execute(() -> {
            try {
                start(server, computers, result);
            } catch (RuntimeException | IOException e) {
                Compute.LOGGER.error("[compute-smoke] the admin command test failed to set up", e);
                result.complete(false);
            }
        });
        return result.completeOnTimeout(false, 60, TimeUnit.SECONDS);
    }

    private static void start(MinecraftServer server, ServerComputers computers, CompletableFuture<Boolean> result)
        throws IOException {
        ServerLevel level = server.overworld();
        BlockPos spawn = level.getSharedSpawnPos();
        BlockPos pos = new BlockPos(spawn.getX() - 10, level.getMaxBuildHeight() - 4, spawn.getZ() + 20);
        level.setBlockAndUpdate(pos, ComputeContent.COMPUTER.get().defaultBlockState()
            .setValue(ComputerBlock.FACING, Direction.SOUTH));
        ComputerBlockEntity be = (ComputerBlockEntity) level.getBlockEntity(pos);
        DeviceSelfTest.Started started = DeviceSelfTest.startProgram(computers, be, PROGRAM);
        int id = be.computerId();
        Path dir = started.dir();
        Answers answers = new Answers();
        CommandSourceStack source = server.createCommandSourceStack().withSource(answers).withPermission(4);
        BooleanSupplier always = () -> true;
        List<Step> steps = List.of(
            new Step("compute list", "command.compute.list.", always),
            new Step("compute list", id + "  ", always),
            new Step("compute list", "startup.py", always),
            new Step("compute inspect " + id, "command.compute.inspect.title(" + id + ")", always),
            new Step("compute inspect " + id, "command.compute.inspect.memory(", always),
            new Step("compute inspect " + id, "command.compute.inspect.cpu_since(", always),
            new Step("compute inspect " + id, "command.compute.inspect.screen(192,108,", always),
            new Step("compute inspect " + id, "command.compute.files_many(4)", always),
            new Step("compute ls " + id, "command.compute.ls.folder(lib/,6 bytes,command.compute.files_one())"
                + "\n  command.compute.ls.file(notes.txt,1000 bytes)", always),
            new Step("compute ls " + id + " lib", "command.compute.ls.title_in(" + id + ",/lib)"
                + "\n  command.compute.ls.file(inside.py,6 bytes)", always),
            new Step("compute ls " + id + " ../..", "command.compute.ls.no_folder(" + id, always),
            new Step("compute inspect 99999", "command.compute.not_running(99999)", always),
            new Step("compute kill " + id, "command.compute.kill(startup.py," + id + ")",
                () -> computers.activity(id).atPrompt()),
            new Step("compute kill " + id, "command.compute.kill.no_program(" + id + ")", always),
            new Step("compute shutdown " + id, "command.compute.shutdown(" + id + ")",
                () -> !computers.activity(id).on()));
        Executor tick = CompletableFuture.delayedExecutor(50, TimeUnit.MILLISECONDS, server);
        // The program has written its files once result.txt says so.
        Runnable[] ready = new Runnable[1];
        int[] waited = new int[1];
        ready[0] = () -> {
            if (DeviceSelfTest.result(dir).equals("ready")) {
                step(server, source, answers, steps, 0, tick, level, pos, result);
            } else if (++waited[0] > POLLS) {
                Compute.LOGGER.info("[compute-smoke] admin commands: the program didn't start, it got as far as {}",
                    DeviceSelfTest.result(dir));
                finish(level, pos, result, false);
            } else {
                tick.execute(ready[0]);
            }
        };
        tick.execute(ready[0]);
    }

    private static void step(MinecraftServer server, CommandSourceStack source, Answers answers, List<Step> steps,
                             int n, Executor tick, ServerLevel level, BlockPos pos, CompletableFuture<Boolean> result) {
        if (n == steps.size()) {
            Compute.LOGGER.info("[compute-smoke] admin commands: all {} steps answered as expected", steps.size());
            finish(level, pos, result, true);
            return;
        }
        Step step = steps.get(n);
        int before = answers.messages.size();
        server.getCommands().performPrefixedCommand(source, step.command());
        int[] polls = new int[1];
        Runnable[] check = new Runnable[1];
        check[0] = () -> {
            List<String> got = new ArrayList<>();
            for (Component m : answers.messages.subList(before, answers.messages.size())) got.add(flat(m));
            if (got.stream().anyMatch(s -> s.contains(step.want())) && step.done().getAsBoolean()) {
                if (n == 0 || n == 3) {
                    // As an operator reads them, for a look at the smoke test's log.
                    for (Component m : answers.messages.subList(before, answers.messages.size())) {
                        Compute.LOGGER.info("[compute-smoke] admin commands: '{}' answered\n{}", step.command(),
                            m.getString());
                    }
                }
                step(server, source, answers, steps, n + 1, tick, level, pos, result);
            } else if (++polls[0] > POLLS) {
                Compute.LOGGER.info("[compute-smoke] admin commands: '{}' answered\n{}\nexpected it to contain\n{}",
                    step.command(), String.join("\n", got), step.want());
                finish(level, pos, result, false);
            } else {
                tick.execute(check[0]);
            }
        };
        tick.execute(check[0]);
    }

    private static void finish(ServerLevel level, BlockPos pos, CompletableFuture<Boolean> result, boolean ok) {
        level.setBlockAndUpdate(pos, Blocks.AIR.defaultBlockState());
        result.complete(ok);
    }

    /** A message as its keys and arguments, such as {@code command.compute.shutdown(4)}. */
    static String flat(Component c) {
        StringBuilder out = new StringBuilder();
        if (c.getContents() instanceof TranslatableContents t) {
            out.append(t.getKey()).append('(');
            Object[] args = t.getArgs();
            for (int i = 0; i < args.length; i++) {
                if (i > 0) out.append(',');
                out.append(args[i] instanceof Component a ? flat(a) : String.valueOf(args[i]));
            }
            out.append(')');
        } else if (c.getContents() instanceof PlainTextContents p) {
            out.append(p.text());
        }
        for (Component sibling : c.getSiblings()) out.append(flat(sibling));
        return out.toString();
    }
}
