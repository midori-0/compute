package io.github.midori0.compute;

import io.github.midori0.compute.bridge.Messages;
import io.github.midori0.compute.cable.CableBlock;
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
import net.minecraft.world.Container;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.Items;
import net.minecraft.world.item.context.UseOnContext;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.ChestBlock;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.state.properties.ChestType;
import net.minecraft.world.phys.BlockHitResult;
import net.minecraft.world.phys.Vec3;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.TimeUnit;

/**
 * The server smoke test's check of devices in a real world: above spawn it builds a
 * chest, a double chest and a furnace, joined by cables and connectors to a computer
 * whose program moves items between them and sorts a chest, then checks the blocks'
 * contents.
 *
 * <pre>
 *            computer
 *   chest  [c]-[c]-[c]  double chest
 *               |
 *            furnace (north)
 * </pre>
 *
 * Connectors are placed by using the connector item on the blocks, as a player would.
 */
final class DeviceSelfTest {
    private static final String PROGRAM = """
        import devices
        from devices import find, Inventory, Furnace
        try:
            chests = [c for c in devices.list() if isinstance(c, Inventory) and not isinstance(c, Furnace)]
            src = [c for c in chests if "minecraft:cobblestone" in c][0]
            dst = [c for c in chests if c.name != src.name][0]
            furnace = find(Furnace)
            moved = src.move(src.find("minecraft:cobblestone"), to=dst, count=12)
            fuel = src.move(src.find("#minecraft:coals"), to=furnace.fuel)
            src.sort()
            result = [len(chests), len(dst), moved, dst.count("minecraft:cobblestone"), fuel,
                      furnace.fuel[0].count, src.count("#minecraft:logs"), src[0].count, src[1].id,
                      furnace.block, len([d for d in devices.list() if d.block == "minecraft:chest"])]
            text = " ".join([str(n) for n in result])
        except Exception as e:
            text = "error " + repr(e)
        with open("result.txt", "w") as f:
            f.write(text)
        """;
    /**
     * Two chests (one double), 12 cobblestone moved, 4 coal into the furnace, 5 logs left,
     * and after sorting the two cobblestone stacks (8 and 10) merged ahead of the logs. Then
     * the furnace's block, and the two chests found by their block.
     */
    private static final String EXPECTED = "2 54 12 12 4 4 5 18 minecraft:oak_log minecraft:furnace 2";

    private DeviceSelfTest() {
    }

    static CompletableFuture<Boolean> run(MinecraftServer server, ServerComputers computers) {
        CompletableFuture<Boolean> result = new CompletableFuture<>();
        server.execute(() -> {
            try {
                build(server, computers, result);
            } catch (RuntimeException | IOException e) {
                Compute.LOGGER.error("[compute-smoke] the device test failed to set up", e);
                result.complete(false);
            }
        });
        return result.completeOnTimeout(false, 60, TimeUnit.SECONDS);
    }

    private static void build(MinecraftServer server, ServerComputers computers, CompletableFuture<Boolean> result)
        throws IOException {
        ServerLevel level = server.overworld();
        BlockPos spawn = level.getSharedSpawnPos();
        BlockPos chest = new BlockPos(spawn.getX(), level.getMaxBuildHeight() - 4, spawn.getZ());
        BlockPos middle = chest.east(2);
        BlockPos computer = middle.above();
        BlockPos furnace = middle.north();
        BlockPos left = chest.east(4);
        BlockPos right = chest.east(5);
        clear(level, chest);

        level.setBlockAndUpdate(chest, Blocks.CHEST.defaultBlockState());
        // A double chest: the left half's other half is clockwise of where it faces.
        BlockState half = Blocks.CHEST.defaultBlockState().setValue(ChestBlock.FACING, Direction.NORTH);
        level.setBlockAndUpdate(left, half.setValue(ChestBlock.TYPE, ChestType.LEFT));
        level.setBlockAndUpdate(right, half.setValue(ChestBlock.TYPE, ChestType.RIGHT));
        level.setBlockAndUpdate(furnace, Blocks.FURNACE.defaultBlockState());
        level.setBlockAndUpdate(computer, ComputeContent.COMPUTER.get()
            .defaultBlockState().setValue(ComputerBlock.FACING, Direction.NORTH));

        connect(level, chest, Direction.EAST);
        connect(level, left, Direction.WEST);
        level.setBlockAndUpdate(middle, CableBlock.withArms(ComputeContent.CABLE.get().defaultBlockState(), level, middle));
        connect(level, computer, Direction.DOWN);
        connect(level, furnace, Direction.SOUTH);

        Container items = (Container) level.getBlockEntity(chest);
        items.setItem(0, new ItemStack(Items.COBBLESTONE, 20));
        items.setItem(3, new ItemStack(Items.OAK_LOG, 5));
        items.setItem(5, new ItemStack(Items.COAL, 4));
        items.setItem(7, new ItemStack(Items.COBBLESTONE, 10));

        ComputerBlockEntity be = (ComputerBlockEntity) level.getBlockEntity(computer);
        Started started = startProgram(computers, be, PROGRAM);
        started.ended().thenAccept(ignored -> server.execute(
            () -> result.complete(check(level, chest, left, furnace, started.dir()))));
    }

    /** A program started by {@link #startProgram}: the computer's drive, and its end. */
    record Started(Path dir, CompletableFuture<Integer> ended) {
    }

    /**
     * Gives the computer parts as a player would put them in (a drive of one fresh disc,
     * 4 MiB, 192 by 108), turns it on, and runs {@code program} as its startup.py.
     */
    static Started startProgram(ServerComputers computers, ComputerBlockEntity be, String program) throws IOException {
        ItemStack drive = new ItemStack(ComputeContent.HARD_DRIVE_ITEM.get());
        drive.set(ComputeContent.DRIVE_SIZE.get(), new DriveSize(1, 0));
        be.parts().setItem(Parts.HARD_DRIVE, drive);
        be.parts().setItem(Parts.MEMORY, PartLevel.stack(ComputeContent.MEMORY.get(), 3));
        be.parts().setItem(Parts.GRAPHICS_CARD, PartLevel.stack(ComputeContent.GRAPHICS_CARD.get(), 2));
        be.turnOn();
        int id = be.computerId();
        Path dir = computers.driveDir(be.driveId());
        Files.createDirectories(dir);
        Files.deleteIfExists(dir.resolve("result.txt"));
        Files.writeString(dir.resolve("startup.py"), program);

        // Waiters complete on the bridge thread before it reads the next message, so the
        // end can't be missed between these steps.
        CompletableFuture<Integer> ended = computers.nextState(id)
            .thenCompose(state -> state == Messages.STATE_RUNNING
                ? computers.nextState(id) : CompletableFuture.completedFuture(state));
        return new Started(dir, ended);
    }

    /** What the program wrote to result.txt. */
    static String result(Path dir) {
        try {
            return Files.readString(dir.resolve("result.txt")).strip();
        } catch (IOException e) {
            return "no result: " + e;
        }
    }

    /** Uses a connector on {@code face} of the block at {@code pos}, as a player would. */
    static void connect(ServerLevel level, BlockPos pos, Direction face) {
        ItemStack stack = new ItemStack(ComputeContent.CONNECTOR.get());
        BlockHitResult hit = new BlockHitResult(Vec3.atCenterOf(pos).relative(face, 0.5), face, pos, false);
        stack.useOn(new UseOnContext(level, null, InteractionHand.MAIN_HAND, stack, hit) {
        });
    }

    private static boolean check(ServerLevel level, BlockPos chest, BlockPos left, BlockPos furnace, Path dir) {
        String got = result(dir);
        Container src = (Container) level.getBlockEntity(chest);
        Container dst = ChestBlock.getContainer((ChestBlock) Blocks.CHEST, level.getBlockState(left), level, left, true);
        Container fuel = (Container) level.getBlockEntity(furnace);
        boolean sorted = src.getItem(0).is(Items.COBBLESTONE) && src.getItem(0).getCount() == 18
            && src.getItem(1).is(Items.OAK_LOG) && src.getItem(1).getCount() == 5
            && count(src, Items.COBBLESTONE) + count(src, Items.OAK_LOG) == 23;
        boolean ok = EXPECTED.equals(got) && sorted && count(dst, Items.COBBLESTONE) == 12
            && count(src, Items.COAL) == 0 && fuel.getItem(1).is(Items.COAL) && fuel.getItem(1).getCount() == 4;
        Compute.LOGGER.info("[compute-smoke] devices: program wrote '{}', expected '{}'; chests hold {} and {}"
                + " cobblestone, the first sorted as {}, {}; furnace fuel {}", got, EXPECTED,
            count(src, Items.COBBLESTONE), count(dst, Items.COBBLESTONE), src.getItem(0), src.getItem(1),
            fuel.getItem(1));
        clear(level, chest);
        return ok;
    }

    private static int count(Container container, Item item) {
        int n = 0;
        for (int i = 0; i < container.getContainerSize(); i++) {
            if (container.getItem(i).is(item)) n += container.getItem(i).getCount();
        }
        return n;
    }

    /** Empties and removes everything the test builds, so nothing drops or stays behind. */
    private static void clear(ServerLevel level, BlockPos chest) {
        for (BlockPos pos : BlockPos.betweenClosed(chest.offset(-1, 0, -1), chest.offset(6, 1, 1))) {
            if (level.getBlockEntity(pos) instanceof Container c) c.clearContent();
            level.setBlockAndUpdate(pos, Blocks.AIR.defaultBlockState());
        }
    }
}
