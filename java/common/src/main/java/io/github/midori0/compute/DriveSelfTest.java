package io.github.midori0.compute;

import io.github.midori0.compute.cable.CableBlock;
import io.github.midori0.compute.computer.ComputerBlock;
import io.github.midori0.compute.computer.ComputerBlockEntity;
import io.github.midori0.compute.computer.ServerComputers;
import io.github.midori0.compute.disc.DataDiscItem;
import io.github.midori0.compute.disc.DiscData;
import io.github.midori0.compute.drive.DiscDriveBlock;
import io.github.midori0.compute.drive.DiscDriveBlockEntity;
import io.github.midori0.compute.drive.DriveLight;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.Clearable;
import net.minecraft.world.Container;
import net.minecraft.world.entity.item.ItemEntity;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.Items;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.phys.AABB;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.Executor;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicReference;

/**
 * The server smoke test's check of the disc drive in a real world. North of
 * the device test's blocks it builds a computer, a drive holding a music disc and a chest
 * holding another, joined by a cable. The program burns the first disc, writes a file to
 * it, labels it and ejects it, then moves the second disc in from the chest and starts
 * burning it, which the test stops by taking the disc out.
 *
 * <pre>
 *   above   computer
 *   north          drive  chest
 *   cable   [c]    [c]    [c]
 * </pre>
 */
final class DriveSelfTest {
    private static final String PROGRAM = """
        import fs
        from devices import find, Drive
        from events import events
        out = []

        def check(name, *values):
            out.append(name + " " + " ".join([str(v) for v in values]))
            save()

        def save():
            with open("result.txt", "w") as f:
                f.write("\\n".join(out))

        def wait_for(name):
            for e in events():
                if e.name == name:
                    return e

        try:
            drive = find(Drive)
            chest = find(lambda d: d.block == "minecraft:chest")
            check("before", drive.item.id, drive.disc, fs.listdir("/discs"))
            drive.burn()
            disc = drive.disc
            check("burned", drive.item.id, disc.id is not None, disc.label, disc.path, disc.capacity, disc.used,
                  disc.free, disc.read_only, fs.listdir("/discs"))
            with open(disc.path + "/hello.txt", "w") as f:
                f.write("hello")
            check("files", fs.listdir(disc.path), disc.used, disc.free, fs.listdir("/"))
            disc.label = "Backups"
            check("label", disc.label, drive.disc.label)
            try:
                disc.label = "x" * 33
            except ValueError as e:
                check("long", e)
            try:
                drive.burn()
            except DeviceError as e:
                check("again", e)
            drive.eject()
            e = wait_for("disc_removed")
            check("ejected", e.drive.name == drive.name, drive.item, drive.disc, fs.listdir("/discs"))
            try:
                open(disc.path + "/hello.txt")
            except OSError as e:
                check("gone", e)
            chest.move(0, to=drive)
            e = wait_for("disc_inserted")
            check("inserted", e.drive.name == drive.name, drive.item.id, drive.disc)
            try:
                drive.burn()
            except DeviceError as e:
                check("cancelled", e)
            check("after", drive.item, fs.listdir("/discs"))
        except Exception as e:
            out.append("error " + repr(e))
        save()
        """;
    private static final String EXPECTED = """
        before minecraft:music_disc_cat None []
        burned compute:data_disc True None /discs/disc_drive_0 32768 0 32768 False ['disc_drive_0']
        files ['hello.txt'] 517 32251 ['discs', 'result.txt', 'rom', 'startup.py']
        label Backups Backups
        long a label is at most 32 characters
        again 'disc_drive_0' already holds a data disc
        ejected True None None []
        gone the disc was removed
        inserted True minecraft:music_disc_13 None
        cancelled the disc was taken out of 'disc_drive_0' while it burned
        after None []""";

    private DriveSelfTest() {
    }

    static CompletableFuture<Boolean> run(MinecraftServer server, ServerComputers computers) {
        CompletableFuture<Boolean> result = new CompletableFuture<>();
        AtomicReference<Path> dir = new AtomicReference<>();
        server.execute(() -> {
            try {
                dir.set(build(server, computers, result));
            } catch (RuntimeException | IOException e) {
                Compute.LOGGER.error("[compute-smoke] the drive test failed to set up", e);
                result.complete(false);
            }
        });
        return result.completeOnTimeout(null, 60, TimeUnit.SECONDS).thenApply(ok -> {
            // The program writes as it goes, so a stuck one shows how far it got.
            if (ok == null) {
                ServerLevel level = server.overworld();
                BlockPos drive = origin(level).east().north();
                String state = server.submit(() -> level.getBlockEntity(drive) instanceof DiscDriveBlockEntity be
                    ? be.disc() + ", burning " + be.burning() + ", ticking " + level.shouldTickBlocksAt(drive)
                    + ", light " + level.getBlockState(drive).getValue(DiscDriveBlock.LIGHT) : "no drive").join();
                Compute.LOGGER.info("[compute-smoke] drive: timed out with the drive holding {}, the program got as"
                    + " far as\n{}", state, dir.get() == null ? "nothing" : DeviceSelfTest.result(dir.get()));
            }
            return ok != null && ok;
        });
    }

    /** Where the test builds: north of the device test's blocks, clear of them. */
    private static BlockPos origin(ServerLevel level) {
        BlockPos spawn = level.getSharedSpawnPos();
        return new BlockPos(spawn.getX(), level.getMaxBuildHeight() - 4, spawn.getZ() - 6);
    }

    /** Builds the blocks and starts the program, returning the computer's drive. */
    private static Path build(MinecraftServer server, ServerComputers computers, CompletableFuture<Boolean> result)
        throws IOException {
        ServerLevel level = server.overworld();
        BlockPos origin = origin(level);
        clear(level, origin);
        for (int x = 0; x <= 2; x++) {
            BlockPos pos = origin.east(x);
            level.setBlockAndUpdate(pos, CableBlock.withArms(ComputeContent.CABLE.get().defaultBlockState(), level, pos));
        }
        BlockPos computer = origin.above();
        BlockPos drive = origin.east().north();
        BlockPos chest = origin.east(2).north();
        level.setBlockAndUpdate(computer, ComputeContent.COMPUTER.get()
            .defaultBlockState().setValue(ComputerBlock.FACING, Direction.NORTH));
        // Its front faces away from the cable, over a floor the ejected disc lands on. The drive
        // throws it out as a dispenser does, so the floor is wide enough that it can't slide
        // off and fall.
        level.setBlockAndUpdate(drive, ComputeContent.DISC_DRIVE.get()
            .defaultBlockState().setValue(DiscDriveBlock.FACING, Direction.NORTH));
        for (BlockPos pos : BlockPos.betweenClosed(drive.north().below().west(), drive.north(3).below().east())) {
            level.setBlockAndUpdate(pos, Blocks.STONE.defaultBlockState());
        }
        level.setBlockAndUpdate(chest, Blocks.CHEST.defaultBlockState());
        ((DiscDriveBlockEntity) level.getBlockEntity(drive)).insert(new ItemStack(Items.MUSIC_DISC_CAT));
        ((Container) level.getBlockEntity(chest)).setItem(0, new ItemStack(Items.MUSIC_DISC_13));
        DeviceSelfTest.connect(level, computer, Direction.DOWN);
        DeviceSelfTest.connect(level, drive, Direction.SOUTH);
        DeviceSelfTest.connect(level, chest, Direction.SOUTH);

        // Takes the second disc out as soon as it burns, as a player would.
        AtomicBoolean sawBurning = new AtomicBoolean();
        Executor tick = CompletableFuture.delayedExecutor(50, TimeUnit.MILLISECONDS, server);
        Runnable[] watch = new Runnable[1];
        watch[0] = () -> {
            if (result.isDone()) return;
            DiscDriveBlockEntity be = (DiscDriveBlockEntity) level.getBlockEntity(drive);
            if (be != null && be.burning() && be.disc().is(Items.MUSIC_DISC_13)) {
                sawBurning.set(level.getBlockState(drive).getValue(DiscDriveBlock.LIGHT) == DriveLight.BURNING);
                be.take();
                return;
            }
            tick.execute(watch[0]);
        };
        tick.execute(watch[0]);

        ComputerBlockEntity be = (ComputerBlockEntity) level.getBlockEntity(computer);
        DeviceSelfTest.Started started = DeviceSelfTest.startProgram(computers, be, PROGRAM);
        started.ended().thenAccept(ignored -> server.execute(
            () -> result.complete(check(level, origin, started.dir(), sawBurning.get()))));
        return started.dir();
    }

    private static boolean check(ServerLevel level, BlockPos origin, Path dir, boolean sawBurning) {
        String got = DeviceSelfTest.result(dir);
        BlockPos drive = origin.east().north();
        List<ItemEntity> dropped = level.getEntitiesOfClass(ItemEntity.class, new AABB(drive.north()).inflate(2));
        ItemStack disc = dropped.size() == 1 ? dropped.get(0).getItem() : ItemStack.EMPTY;
        DiscData data = disc.is(ComputeContent.DATA_DISC.get()) ? DataDiscItem.data(disc) : null;
        String file;
        try {
            file = data == null ? "no disc" : Files.readString(ComputeCommon.programmers().discDir(data.id()).resolve("hello.txt"));
        } catch (IOException e) {
            file = "unreadable: " + e;
        }
        boolean item = data != null && "Backups".equals(DataDiscItem.label(disc))
            && ResourceLocation.withDefaultNamespace("music_disc_cat").equals(disc.get(ComputeContent.BURNED_FROM.get()));
        DriveLight light = level.getBlockState(drive).getValue(DiscDriveBlock.LIGHT);
        boolean ok = EXPECTED.equals(got) && item && "hello".equals(file) && sawBurning && light == DriveLight.OFF;
        Compute.LOGGER.info("[compute-smoke] drive: program wrote\n{}\nexpected\n{}\nejected {} holding '{}', light"
            + " amber while burning {}, light now {}", got, EXPECTED, disc, file, sawBurning, light);
        clear(level, origin);
        return ok;
    }

    /** Empties and removes everything the test builds, so nothing drops or stays behind. */
    private static void clear(ServerLevel level, BlockPos origin) {
        for (ItemEntity e : level.getEntitiesOfClass(ItemEntity.class, new AABB(origin).inflate(4))) e.discard();
        for (BlockPos pos : BlockPos.betweenClosed(origin.offset(-1, -1, -4), origin.offset(3, 1, 1))) {
            if (level.getBlockEntity(pos) instanceof Clearable c) c.clearContent();
            level.setBlockAndUpdate(pos, Blocks.AIR.defaultBlockState());
        }
    }
}
