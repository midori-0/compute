package io.github.midori0.compute;

import io.github.midori0.compute.cable.CableBlock;
import io.github.midori0.compute.computer.ComputerBlock;
import io.github.midori0.compute.computer.ComputerBlockEntity;
import io.github.midori0.compute.computer.ServerComputers;
import io.github.midori0.compute.redstone.RedstoneInterfaceBlock;
import io.github.midori0.compute.redstone.RedstoneInterfaceBlockEntity;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.component.DataComponents;
import net.minecraft.network.chat.Component;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.server.network.Filterable;
import net.minecraft.world.Clearable;
import net.minecraft.world.Container;
import net.minecraft.world.entity.decoration.ItemFrame;
import net.minecraft.world.item.DyeColor;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.Items;
import net.minecraft.world.item.alchemy.PotionContents;
import net.minecraft.world.item.alchemy.Potions;
import net.minecraft.world.item.component.WritableBookContent;
import net.minecraft.world.item.component.WrittenBookContent;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.DaylightDetectorBlock;
import net.minecraft.world.level.block.LayeredCauldronBlock;
import net.minecraft.world.level.block.LecternBlock;
import net.minecraft.world.level.block.NoteBlock;
import net.minecraft.world.level.block.entity.LecternBlockEntity;
import net.minecraft.world.level.block.entity.SignBlockEntity;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.phys.AABB;

import java.io.IOException;
import java.nio.file.Files;
import java.util.List;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.TimeUnit;

/**
 * The server smoke test's check of redstone and the vanilla block devices in a real world.
 * Beside the device test's blocks it builds a computer with a Redstone
 * Interface on its left, and along a cable a lodestone that the loaders give an energy
 * storage in the smoke test, a note block, a sign, a lectern, a daylight detector, a water
 * cauldron and an empty one, a chest, and an item frame. The program uses each and writes
 * what it saw, then the blocks are checked.
 *
 * <pre>
 *   above   iface computer
 *   north   lodestone     note  lectern  water     chest
 *   cable   [c]   [c]     [c]   [c]      [c]       [c]
 *   south                 sign  detector cauldron  frame (on stone)
 * </pre>
 */
final class VanillaSelfTest {
    private static final String PROGRAM = """
        import time
        import devices
        import events
        import recipes
        import redstone
        from devices import (find, batch, Cauldron, DaylightDetector, EnergyStorage, ItemFrame, Lectern,
                             NoteBlock, RedstoneInterface, Sign)
        out = []

        def check(name, *values):
            out.append(name + " " + " ".join([str(v) for v in values]))

        def chest():
            return find(lambda d: d.block == "minecraft:chest")

        def redstone_sides():
            iface = find(RedstoneInterface)
            redstone.left.output = 15
            seen = iface.right.input
            redstone.left.output = 0
            iface.right.output = 9
            heard = None
            deadline = time.monotonic() + 5
            while heard is None and time.monotonic() < deadline:
                e = events.poll()
                if e is None:
                    time.sleep(0.05)
                elif e.name == "redstone" and e.device is None:
                    heard = e
            check("redstone", seen, redstone.left.input, heard.side, heard.level)

        def note_block():
            note = find(NoteBlock)
            note.note = 5
            check("note", note.note, note.play())

        def sign():
            s = find(Sign)
            s.front.lines = ["hello", "world"]
            dyed = s.front.use(chest(), chest().find("minecraft:red_dye"))
            check("sign", s.front.lines, dyed, s.front.color)

        def lectern():
            book = find(Lectern)
            book.page = 2
            check("lectern", book.pages, book.page, book.text(), book.text(0))

        def daylight():
            d = find(DaylightDetector)
            d.inverted = True
            check("daylight", 0 <= d.light <= 15, d.dimension, 0 <= d.time < 24000, d.inverted)

        def cauldrons():
            found = [d for d in devices.list() if isinstance(d, Cauldron)]
            full = [c for c in found if c.contents == "water"][0]
            empty = [c for c in found if c.contents is None][0]
            before = (full.level, full[0].amount)
            device_events()
            moved = full.move(empty)
            # The handles follow the cauldrons as their blocks change, once Minecraft's
            # list of devices comes, and the devices neither leave nor arrive.
            deadline = time.monotonic() + 5
            while empty.block == "minecraft:cauldron" and time.monotonic() < deadline:
                time.sleep(0.05)
            kept = sorted([d.name for d in devices.list() if isinstance(d, Cauldron)]) == sorted([full.name, empty.name])
            check("cauldron", len(found), before[0], before[1], moved, empty.contents, empty.level, empty.block,
                  full.contents, full.block, kept, device_events())

        def device_events():
            n = 0
            e = events.poll()
            while e is not None:
                if e.name in ("device_added", "device_removed"):
                    n += 1
                e = events.poll()
            return n

        def frame():
            f = find(ItemFrame)
            moved = chest().move(chest().find("minecraft:diamond"), to=f)
            f.rotation = 3
            check("frame", moved, f.rotation, f[0].id, f.block)

        def items():
            c = chest()
            potion = c[c.find("minecraft:potion")]
            bread = c[c.find("minecraft:bread")]
            coal = c[c.find("minecraft:coal")]
            seeds = c[c.find("minecraft:wheat_seeds")]
            slot = c.find("minecraft:written_book")
            book = c[slot]
            e = potion.effects[0]
            check("items", e.id, e.level, e.seconds, bread.food.nutrition, bread.food.saturation, coal.burn_time,
                  seeds.compost_chance, book.title, book.author, c.pages(slot), bread.effects, bread.burn_time)

        def energy():
            cell = find(EnergyStorage)
            check("energy", cell.energy, cell.capacity, cell.can_insert, cell.can_extract, cell.block)

        def batched():
            c = chest()
            with batch():
                coal = c.count("minecraft:coal")
                bread = c.find("minecraft:bread")
                stone = c.count("minecraft:stone")
                light = find(DaylightDetector).light
                left = redstone.left.input
            check("batch", coal.value, bread.value, stone.value, 0 <= light.value <= 15, left.value)
            # Main-thread batching measured: the same reads one at a time, then together.
            d = find(DaylightDetector)
            start = time.monotonic()
            for i in range(100):
                d.light
            alone = time.monotonic() - start
            start = time.monotonic()
            with batch():
                reads = [d.light for i in range(100)]
            together = time.monotonic() - start
            with open("timing.txt", "w") as f:
                f.write(str(round(alone * 1000, 1)) + " ms one at a time, " + str(round(together * 1000, 1))
                        + " ms in one batch")

        def recipe_lookup():
            torch = sorted(set([(r.kind, r.count, r.shape) for r in recipes.making("minecraft:torch")]))
            iron = sorted(set([r.kind for r in recipes.making("minecraft:iron_ingot")]))
            swift = [r.base for r in recipes.making("minecraft:swiftness") if r.kind == "brewing"]
            check("recipes", torch, iron, swift)

        tests = [("redstone", redstone_sides), ("note", note_block), ("sign", sign), ("lectern", lectern),
                 ("daylight", daylight), ("cauldron", cauldrons), ("frame", frame), ("items", items),
                 ("batch", batched),
                 ("recipes", recipe_lookup), ("energy", energy)]
        for name, test in tests:
            try:
                test()
            except Exception as e:
                out.append(name + " error " + repr(e))
        with open("result.txt", "w") as f:
            f.write("\\n".join(out))
        """;
    /** What the program sees, one line per block (see the program above). */
    private static final String EXPECTED = String.join("\n",
        "redstone 15 9 left 9",
        "note 5 True",
        "sign ['hello', 'world', '', ''] True red",
        "lectern 3 2 three one",
        "daylight True minecraft:overworld True True",
        "cauldron 2 3 1000 1000 water 3 minecraft:water_cauldron None minecraft:cauldron True 0",
        "frame 1 3 minecraft:diamond minecraft:item_frame",
        "items minecraft:speed 1 180.0 5 6.0 80.0 0.3 Notes Steve ['Hello'] [] None",
        "batch 1 3 0 True 9",
        "recipes [('crafting', 4, (1, 2))] ['blasting', 'crafting', 'smelting'] ['minecraft:awkward']",
        "energy " + ComputeCommon.TEST_ENERGY_STORED + " " + ComputeCommon.TEST_ENERGY_CAPACITY
            + " True False minecraft:lodestone");

    private VanillaSelfTest() {
    }

    static CompletableFuture<Boolean> run(MinecraftServer server, ServerComputers computers) {
        CompletableFuture<Boolean> result = new CompletableFuture<>();
        server.execute(() -> {
            try {
                build(server, computers, result);
            } catch (RuntimeException | IOException e) {
                Compute.LOGGER.error("[compute-smoke] the vanilla device test failed to set up", e);
                result.complete(false);
            }
        });
        return result.completeOnTimeout(false, 60, TimeUnit.SECONDS);
    }

    private static void build(MinecraftServer server, ServerComputers computers, CompletableFuture<Boolean> result)
        throws IOException {
        ServerLevel level = server.overworld();
        BlockPos spawn = level.getSharedSpawnPos();
        // South of the device test's blocks, clear of them.
        BlockPos origin = new BlockPos(spawn.getX() + 2, level.getMaxBuildHeight() - 4, spawn.getZ() + 6);
        clear(level, origin);

        for (int x = -1; x <= 4; x++) {
            BlockPos pos = origin.east(x);
            level.setBlockAndUpdate(pos, CableBlock.withArms(ComputeContent.CABLE.get().defaultBlockState(), level, pos));
        }
        BlockPos computer = origin.above();
        BlockPos iface = computer.west();
        level.setBlockAndUpdate(computer, ComputeContent.COMPUTER.get()
            .defaultBlockState().setValue(ComputerBlock.FACING, Direction.NORTH));
        // Facing north like the computer, so its right side touches the computer's left.
        level.setBlockAndUpdate(iface, ComputeContent.REDSTONE_INTERFACE.get()
            .defaultBlockState().setValue(RedstoneInterfaceBlock.FACING, Direction.NORTH));
        DeviceSelfTest.connect(level, computer, Direction.DOWN);
        DeviceSelfTest.connect(level, iface, Direction.DOWN);
        BlockPos lodestone = origin.west().north();
        level.setBlockAndUpdate(lodestone, Blocks.LODESTONE.defaultBlockState());
        DeviceSelfTest.connect(level, lodestone, Direction.SOUTH);

        BlockPos note = origin.east().north();
        BlockPos sign = origin.east().south();
        level.setBlockAndUpdate(note, Blocks.NOTE_BLOCK.defaultBlockState());
        level.setBlockAndUpdate(sign.below(), Blocks.STONE.defaultBlockState());
        level.setBlockAndUpdate(sign, Blocks.OAK_SIGN.defaultBlockState());

        BlockPos lectern = origin.east(2).north();
        BlockPos detector = origin.east(2).south();
        level.setBlockAndUpdate(lectern, Blocks.LECTERN.defaultBlockState().setValue(LecternBlock.HAS_BOOK, true));
        ItemStack book = new ItemStack(Items.WRITABLE_BOOK);
        book.set(DataComponents.WRITABLE_BOOK_CONTENT, new WritableBookContent(List.of(
            Filterable.passThrough("one"), Filterable.passThrough("two"), Filterable.passThrough("three"))));
        ((LecternBlockEntity) level.getBlockEntity(lectern)).setBook(book);
        level.setBlockAndUpdate(detector, Blocks.DAYLIGHT_DETECTOR.defaultBlockState());

        BlockPos water = origin.east(3).north();
        BlockPos empty = origin.east(3).south();
        level.setBlockAndUpdate(water, Blocks.WATER_CAULDRON.defaultBlockState().setValue(LayeredCauldronBlock.LEVEL, 3));
        level.setBlockAndUpdate(empty, Blocks.CAULDRON.defaultBlockState());

        BlockPos chest = origin.east(4).north();
        BlockPos frame = origin.east(4).south();
        level.setBlockAndUpdate(chest, Blocks.CHEST.defaultBlockState());
        Container items = (Container) level.getBlockEntity(chest);
        items.setItem(0, new ItemStack(Items.RED_DYE, 2));
        items.setItem(1, new ItemStack(Items.DIAMOND));
        items.setItem(2, PotionContents.createItemStack(Items.POTION, Potions.SWIFTNESS));
        items.setItem(3, new ItemStack(Items.BREAD));
        items.setItem(4, new ItemStack(Items.COAL));
        items.setItem(5, new ItemStack(Items.WHEAT_SEEDS));
        ItemStack written = new ItemStack(Items.WRITTEN_BOOK);
        written.set(DataComponents.WRITTEN_BOOK_CONTENT, new WrittenBookContent(Filterable.passThrough("Notes"), "Steve",
            0, List.of(Filterable.passThrough(Component.literal("Hello"))), true));
        items.setItem(6, written);
        level.setBlockAndUpdate(frame.south(), Blocks.STONE.defaultBlockState());
        level.addFreshEntity(new ItemFrame(level, frame, Direction.NORTH));

        DeviceSelfTest.connect(level, note, Direction.SOUTH);
        DeviceSelfTest.connect(level, sign, Direction.NORTH);
        DeviceSelfTest.connect(level, lectern, Direction.SOUTH);
        DeviceSelfTest.connect(level, detector, Direction.NORTH);
        DeviceSelfTest.connect(level, water, Direction.SOUTH);
        DeviceSelfTest.connect(level, empty, Direction.NORTH);
        DeviceSelfTest.connect(level, chest, Direction.SOUTH);
        // A frame hangs in empty space: the connector goes on the cable, facing it.
        DeviceSelfTest.connect(level, origin.east(4), Direction.SOUTH);

        ComputerBlockEntity be = (ComputerBlockEntity) level.getBlockEntity(computer);
        DeviceSelfTest.Started started = DeviceSelfTest.startProgram(computers, be, PROGRAM);
        // The outputs are turned off in a task the end's report queues after this one, so
        // the check queues itself again to come after it.
        started.ended().thenAccept(ignored -> server.execute(() -> server.execute(
            () -> result.complete(check(level, origin, started)))));
    }

    private static boolean check(ServerLevel level, BlockPos origin, DeviceSelfTest.Started started) {
        String got = DeviceSelfTest.result(started.dir());
        BlockPos computer = origin.above();
        BlockState note = level.getBlockState(origin.east().north());
        SignBlockEntity sign = (SignBlockEntity) level.getBlockEntity(origin.east().south());
        LecternBlockEntity lectern = (LecternBlockEntity) level.getBlockEntity(origin.east(2).north());
        BlockState detector = level.getBlockState(origin.east(2).south());
        BlockState water = level.getBlockState(origin.east(3).north());
        BlockState empty = level.getBlockState(origin.east(3).south());
        Container chest = (Container) level.getBlockEntity(origin.east(4).north());
        ItemFrame frame = frame(level, origin);
        ComputerBlockEntity be = (ComputerBlockEntity) level.getBlockEntity(computer);
        RedstoneInterfaceBlockEntity iface = (RedstoneInterfaceBlockEntity) level.getBlockEntity(computer.west());
        boolean outputsOff = true;
        for (Direction d : Direction.values()) {
            outputsOff &= be.redstone().output(d) == 0 && iface.redstone().output(d) == 0;
        }
        boolean blocks = note.getValue(NoteBlock.NOTE) == 5
            && sign.getFrontText().getMessage(0, false).getString().equals("hello")
            && sign.getFrontText().getColor() == DyeColor.RED
            && chest.getItem(0).is(Items.RED_DYE) && chest.getItem(0).getCount() == 1
            && lectern.getPage() == 2
            && detector.getValue(DaylightDetectorBlock.INVERTED)
            && water.is(Blocks.CAULDRON)
            && empty.is(Blocks.WATER_CAULDRON) && empty.getValue(LayeredCauldronBlock.LEVEL) == 3
            && frame != null && frame.getItem().is(Items.DIAMOND) && frame.getRotation() == 3
            && chest.getItem(1).isEmpty();
        boolean ok = EXPECTED.equals(got) && blocks && outputsOff;
        Compute.LOGGER.info("[compute-smoke] vanilla devices: program wrote\n{}\nexpected\n{}\nblocks as expected {},"
            + " redstone outputs off {}", got, EXPECTED, blocks, outputsOff);
        String timing;
        try {
            timing = Files.readString(started.dir().resolve("timing.txt"));
        } catch (IOException e) {
            timing = "not measured (" + e + ")";
        }
        Compute.LOGGER.info("[compute-smoke] 100 device reads took {}", timing);
        clear(level, origin);
        return ok;
    }

    private static ItemFrame frame(ServerLevel level, BlockPos origin) {
        List<ItemFrame> frames = level.getEntitiesOfClass(ItemFrame.class, new AABB(origin.east(4).south()));
        return frames.isEmpty() ? null : frames.get(0);
    }

    /** Empties and removes everything the test builds, so nothing drops or stays behind. */
    private static void clear(ServerLevel level, BlockPos origin) {
        for (ItemFrame f : level.getEntitiesOfClass(ItemFrame.class, new AABB(origin).inflate(8))) f.discard();
        for (BlockPos pos : BlockPos.betweenClosed(origin.offset(-2, -1, -2), origin.offset(5, 1, 2))) {
            BlockState state = level.getBlockState(pos);
            // A lectern with a book drops it when removed.
            if (state.hasProperty(LecternBlock.HAS_BOOK)) {
                level.setBlock(pos, state.setValue(LecternBlock.HAS_BOOK, false), 0);
            }
            if (level.getBlockEntity(pos) instanceof Clearable c) c.clearContent();
            level.setBlockAndUpdate(pos, Blocks.AIR.defaultBlockState());
        }
    }
}
