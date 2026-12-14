package io.github.midori0.compute.fabric;

import io.github.midori0.compute.Compute;
import io.github.midori0.compute.ComputeCommon;
import io.github.midori0.compute.ComputeContent;
import io.github.midori0.compute.client.ComputerScreen;
import io.github.midori0.compute.client.MonitorPictures;
import io.github.midori0.compute.client.PartsScreen;
import io.github.midori0.compute.client.editor.EditorScreen;
import io.github.midori0.compute.computer.ComputerBlock;
import io.github.midori0.compute.computer.ComputerBlockEntity;
import io.github.midori0.compute.computer.ComputerIds;
import io.github.midori0.compute.computer.ServerComputers;
import io.github.midori0.compute.disc.DiscData;
import io.github.midori0.compute.disc.DiscIds;
import io.github.midori0.compute.link.LinkCard;
import io.github.midori0.compute.link.LinkCardItem;
import io.github.midori0.compute.link.LinkCards;
import io.github.midori0.compute.monitor.MonitorBlock;
import io.github.midori0.compute.monitor.MonitorBlockEntity;
import io.github.midori0.compute.parts.DriveSize;
import io.github.midori0.compute.parts.PartLevel;
import io.github.midori0.compute.parts.Parts;
import io.github.midori0.compute.parts.PartsMenu;
import net.minecraft.Util;
import net.fabricmc.fabric.api.client.event.lifecycle.v1.ClientTickEvents;
import net.fabricmc.fabric.api.client.screen.v1.ScreenEvents;
import net.minecraft.client.Minecraft;
import net.minecraft.client.MouseHandler;
import net.minecraft.client.Screenshot;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.FrontAndTop;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.context.UseOnContext;
import net.minecraft.world.phys.BlockHitResult;
import net.minecraft.world.phys.Vec3;

import org.lwjgl.glfw.GLFW;

import java.io.IOException;
import java.lang.reflect.Method;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.concurrent.CompletableFuture;

/**
 * A development check of the whole path from block to screen, enabled by the environment
 * variable {@code COMPUTE_CLIENT_TEST=1} (see {@code runClientTest}), in a singleplayer
 * world:
 *
 * <ul>
 * <li>it places an Advanced Computer with a program on its disk, opens its screen (the
 *     built-in terminal), types the start of the program's name and saves a screenshot
 *     as {@code compute-client-test.png};
 * <li>it gives the player a Handheld Programmer holding a data disc with a few files,
 *     opens the editor, types a line with a mistake, waits for the language service to
 *     underline it, points at it, saves, checks the disc's file on the server, and saves
 *     a screenshot as {@code compute-editor-test.png};
 * <li>it types {@code link on} at the computer's terminal, links a Link Card to the
 *     computer as Shift+right-clicking does, opens the editor on the card, edits the
 *     computer's {@code hello.py}, presses Run, waits for the program's output in the
 *     editor's output panel, checks the computer's file, and saves a screenshot as
 *     {@code compute-link-test.png};
 * <li>it places an empty Computer and uses it: the screen says which parts it needs,
 *     saved as {@code compute-parts-missing.png}; then it opens the computer's parts with a
 *     Screwdriver, shift-clicks a hard drive, memory and a graphics card into their slots,
 *     checks the computer can now turn on, and saves {@code compute-parts-test.png};
 * <li>it runs a program on the first computer that counts in a file, and clicks the power
 *     button in its bezel: the computer turns off, its screen goes dark and the program
 *     counts no further; a second click turns it on again, booting afresh. Each stage is
 *     saved with the mouse over the button, as {@code compute-power-1-on.png},
 *     {@code compute-power-2-off.png} and {@code compute-power-3-on-again.png}.
 * </ul>
 *
 * then quits. Early on it also places computers from the hand in creative mode: one with an
 * ID must leave the hand, and one without stays. Then it opens the creative inventory on the
 * mod's tab, which must show its sections under header rows, saved as
 * {@code compute-creative-tab.png}. Last it builds a 3 by 2 monitor wall that a program
 * draws on, turns the player to it, waits for the picture to show, saves
 * {@code compute-monitor-test.png}, and touches the wall: the program must hear the touch at
 * the pixel touched. Then the player places two monitors looking down, which must face up
 * and join, and a program draws on them, saved as {@code compute-monitor-floor.png}, and
 * hears a touch; then the same looking up at a ceiling ({@code compute-monitor-ceiling.png}).
 * The log says {@code [compute-client-test] editor PASS}, {@code link PASS},
 * {@code parts PASS}, {@code power PASS}, {@code creative PASS}, {@code monitor PASS},
 * {@code monitor floor PASS} and {@code monitor ceiling PASS}, or why they failed.
 */
final class ClientSmokeTest {
    /** A program on the computer, found and suggested by the built-in terminal. */
    private static final String PROGRAM = """
        print("Hello from hello.py!")
        """;

    /** The data disc's files: a small program, the module it imports, and a folder. */
    private static final Map<String, String> DISC_FILES = Map.of(
        "main.py", """
            # Shows the garden's water level.
            import screen
            import time
            from util import bar

            def draw(level):
                screen.clear(0x101820)
                screen.text(4, 4, "Water")
                bar(4, 16, level)

            for i in range(3):
                draw(i * 40)
                time.sleep(1)
            """,
        "util.py", """
            import screen

            def bar(x, y, percent, color=0x3A7BD5):
                screen.rect(x, y, 100, 6, 0x303030)
                screen.rect(x, y, percent, 6, color)
            """,
        "data/levels.txt", "40\n80\n");
    /** Typed at the end of main.py's last line: the {@code if} lacks its colon. */
    private static final String TYPED = "\nif i == 2\nprint(\"done\")";
    private static final int MAIN_PY_LAST_LINE = 12;
    private static final int EDITOR_START = 240;
    /** How long to wait for each step of the editor's check. */
    private static final int STEP_TICKS = 400;

    private static int ticks;
    private static BlockPos pos;
    private static int discId = -1;
    private static int editorStep;
    private static int stepStarted;
    private static volatile Boolean savedOnServer;
    private static int editorFrames;
    private static int framesAtSaved;
    private static volatile Boolean linkingOn;
    private static volatile String linkFailure;
    private static volatile Boolean savedOnComputer;
    /** The computer the card linked to, read on the server thread when it linked. */
    private static volatile int linkedComputer = -1;
    /** The hard drive in the linked computer, whose files the editor opens. */
    private static volatile int linkedDrive = -1;
    /** What the test types into the computer's hello.py: a coloured bar and a few lines. */
    private static final String LINK_TOP = "import screen\nscreen.rect(0, 50, 192, 40, 0x2E6B4F)\n";
    private static final String LINK_END = "\nfor i in range(3):\nprint(\"Line\", i)";
    /** The empty computer of the parts check, and whether its parts made it whole. */
    private static BlockPos emptyPos;
    private static volatile Boolean partsComplete;
    /** Frames drawn by the computer and parts screens, so screenshots wait until they show. */
    private static int screenFrames;
    private static int framesAtScreen;
    private static final String NEEDS_ALL = "This computer needs a hard drive, memory and a graphics card to turn on.";
    /** What the server says about the first computer once its power button was pressed. */
    private static volatile Boolean blockOn;
    /** The counting program's file on the first computer's drive, and its count when the computer went off. */
    private static volatile Path countFile;
    private static int countAtOff;
    /** Counts in a file and on the screen, ten times a second, for ever. */
    private static final String COUNTER = """
        import time
        n = 0
        while True:
            n += 1
            with open("/count.txt", "w") as f:
                f.write(str(n))
            print("count", n)
            time.sleep(0.1)
        """;
    private static final int LAST_STEP = 52;
    /** The player's game mode before the creative tab's check. */
    private static volatile net.minecraft.world.level.GameType modeBeforeTab;

    static void register() {
        if (!"1".equals(System.getenv("COMPUTE_CLIENT_TEST"))) return;
        ClientTickEvents.END_CLIENT_TICK.register(ClientSmokeTest::tick);
        ScreenEvents.AFTER_INIT.register((mc, screen, width, height) -> {
            if (screen instanceof EditorScreen) ScreenEvents.afterRender(screen).register((s, g, x, y, delta) -> editorFrames++);
            if (screen instanceof ComputerScreen || screen instanceof PartsScreen
                || screen instanceof net.minecraft.client.gui.screens.inventory.CreativeModeInventoryScreen) {
                ScreenEvents.afterRender(screen).register((s, g, x, y, delta) -> screenFrames++);
            }
        });
    }

    private static void tick(Minecraft mc) {
        MinecraftServer server = mc.getSingleplayerServer();
        if (mc.player == null || server == null) return;
        ticks++;
        if (ticks == 40) server.execute(() -> place(server));
        // Placing computers in creative mode, as a player's right-click does.
        if (ticks == 44) server.execute(() -> creativeSetUp(server, true));
        if (ticks == 50 || ticks == 62) useFromHand(mc);
        if (ticks == 56 || ticks == 68) {
            String client = held(mc.player.getMainHandItem());
            boolean last = ticks == 68;
            server.execute(() -> creativeCheck(server, client, last));
        }
        if (ticks == 80) server.execute(() -> open(server));
        if (ticks == 120 && mc.screen instanceof ComputerScreen screen) {
            // The terminal started before hello.py was written; an empty line makes it look
            // for programs again.
            screen.keyPressed(GLFW.GLFW_KEY_ENTER, 0, 0);
            screen.keyReleased(GLFW.GLFW_KEY_ENTER, 0, 0);
        }
        if (ticks == 140 && mc.screen instanceof ComputerScreen screen) {
            // Type "hel" as a player would: the terminal suggests "lo" in grey.
            for (char c : "hel".toCharArray()) screen.charTyped(c, 0);
        }
        if (ticks == 200) {
            Screenshot.grab(mc.gameDirectory, "compute-client-test.png", mc.getMainRenderTarget(),
                message -> Compute.LOGGER.info("[compute-client-test] {}", message.getString()));
        }
        // Closed as Esc closes it, so the server stops sending to it and sends the inventory again.
        if (ticks == 220) mc.player.closeContainer();
        if (ticks == 222) server.execute(() -> cables(server, true));
        if (ticks == 237) {
            Compute.LOGGER.info("[compute-client-test] cables: the hand holds {}", mc.player.getMainHandItem());
            Screenshot.grab(mc.gameDirectory, "compute-cables.png", mc.getMainRenderTarget(),
                message -> Compute.LOGGER.info("[compute-client-test] {}", message.getString()));
        }
        if (ticks == 238) server.execute(() -> cables(server, false));
        if (ticks == EDITOR_START) server.execute(() -> giveProgrammer(server));
        if (ticks > EDITOR_START) editor(mc, server);
    }

    /** The editor's check, one step at a time, each waiting for what it needs. */
    private static void editor(Minecraft mc, MinecraftServer server) {
        EditorScreen editor = mc.screen instanceof EditorScreen e ? e : null;
        boolean done = switch (editorStep) {
            // The server opened the editor on the disc.
            case 0 -> editor != null;
            case 1 -> {
                editor.openForTest("/main.py");
                yield true;
            }
            // The file arrived from the server: type at the end of its last line.
            case 2 -> {
                if (editor.text() == null) yield false;
                for (int i = 0; i < MAIN_PY_LAST_LINE; i++) editor.keyPressed(GLFW.GLFW_KEY_DOWN, 0, 0);
                editor.keyPressed(GLFW.GLFW_KEY_END, 0, 0);
                editor.typeForTest(TYPED);
                yield true;
            }
            // The language service found the missing colon: point at it and save.
            case 3 -> {
                if (!editor.hasErrorForTest()) yield false;
                editor.hoverErrorForTest();
                editor.saveForTest();
                yield true;
            }
            // Saved: check the server has exactly the editor's text.
            case 4 -> {
                if (!editor.savedForTest()) yield false;
                String expected = editor.text();
                Path file = ComputeCommon.programmers().discDir(discId).resolve("main.py");
                CompletableFuture.runAsync(() -> {
                    try {
                        savedOnServer = Files.readString(file).equals(expected);
                    } catch (IOException e) {
                        savedOnServer = false;
                    }
                }, Util.ioPool());
                yield true;
            }
            case 5 -> {
                if (savedOnServer == null) yield false;
                framesAtSaved = editorFrames;
                yield true;
            }
            // A slow renderer runs several ticks per frame: let the saved state reach the screen.
            case 6 -> editorFrames >= framesAtSaved + 3;
            case 7 -> {
                Screenshot.grab(mc.gameDirectory, "compute-editor-test.png", mc.getMainRenderTarget(),
                    message -> Compute.LOGGER.info("[compute-client-test] {}", message.getString()));
                if (savedOnServer) {
                    Compute.LOGGER.info("[compute-client-test] editor PASS");
                } else {
                    Compute.LOGGER.error("[compute-client-test] editor FAIL: the disc's main.py differs from the editor's text");
                }
                yield true;
            }
            // ---- the Link Card ----
            // Open the computer's terminal, where "hel" is still typed.
            case 8 -> {
                mc.setScreen(null);
                server.execute(() -> open(server));
                yield true;
            }
            case 9 -> {
                if (!(mc.screen instanceof ComputerScreen screen)) yield false;
                for (int i = 0; i < 3; i++) press(screen, GLFW.GLFW_KEY_BACKSPACE);
                for (char c : "link on".toCharArray()) screen.charTyped(c, 0);
                press(screen, GLFW.GLFW_KEY_ENTER);
                yield true;
            }
            // The program told Minecraft, which keeps it with the world.
            case 10 -> {
                server.execute(() -> linkingOn = LinkCards.get(server).linkingOn(computerId()));
                yield Boolean.TRUE.equals(linkingOn);
            }
            case 11 -> {
                mc.setScreen(null);
                server.execute(() -> linkCard(server));
                yield true;
            }
            case 12 -> {
                if (linkFailure != null) {
                    Compute.LOGGER.error("[compute-client-test] link FAIL: {}", linkFailure);
                    editorStep = LAST_STEP - 1;
                    yield true;
                }
                if (editor == null || !editor.linkedForTest()) yield false;
                editor.openForTest("/hello.py");
                yield true;
            }
            // Edit the computer's own program, then Run it: it saves first.
            case 13 -> {
                if (editor.text() == null) yield false;
                editor.typeForTest(LINK_TOP);
                editor.keyPressed(GLFW.GLFW_KEY_END, 0, 0);
                editor.typeForTest(LINK_END);
                yield true;
            }
            case 14 -> editor.runForTest();
            // The program ran: its output is in the panel.
            case 15 -> editor.panelShowsForTest("Line 2");
            case 16 -> {
                String expected = editor.text();
                Path file = ComputeCommon.computers().driveDir(linkedDrive).resolve("hello.py");
                CompletableFuture.runAsync(() -> {
                    try {
                        savedOnComputer = Files.readString(file).equals(expected);
                    } catch (IOException e) {
                        savedOnComputer = false;
                    }
                }, Util.ioPool());
                framesAtSaved = editorFrames;
                yield true;
            }
            case 17 -> savedOnComputer != null && editorFrames >= framesAtSaved + 3;
            case 18 -> {
                Screenshot.grab(mc.gameDirectory, "compute-link-test.png", mc.getMainRenderTarget(),
                    message -> Compute.LOGGER.info("[compute-client-test] {}", message.getString()));
                if (savedOnComputer) {
                    Compute.LOGGER.info("[compute-client-test] link PASS");
                } else {
                    Compute.LOGGER.error("[compute-client-test] link FAIL: the computer's hello.py differs from the editor's text");
                }
                yield true;
            }
            // ---- the parts ----
            case 19 -> {
                mc.setScreen(null);
                server.execute(() -> useEmptyComputer(server));
                yield true;
            }
            case 20 -> {
                framesAtScreen = screenFrames;
                yield mc.screen instanceof ComputerScreen screen && screen.missingForTest() != null;
            }
            case 21 -> {
                if (screenFrames < framesAtScreen + 3) yield false;
                Screenshot.grab(mc.gameDirectory, "compute-parts-missing.png", mc.getMainRenderTarget(),
                    message -> Compute.LOGGER.info("[compute-client-test] {}", message.getString()));
                String said = ((ComputerScreen) mc.screen).missingForTest();
                if (!NEEDS_ALL.equals(said)) {
                    Compute.LOGGER.error("[compute-client-test] parts FAIL: the screen said '{}'", said);
                    editorStep = LAST_STEP - 1;
                }
                mc.setScreen(null);
                server.execute(() -> openParts(server));
                yield true;
            }
            case 22 -> {
                if (!(mc.screen instanceof PartsScreen)) yield false;
                server.execute(() -> fillParts(server));
                yield true;
            }
            case 23 -> {
                framesAtScreen = screenFrames;
                yield partsComplete != null;
            }
            case 24 -> {
                if (screenFrames < framesAtScreen + 3) yield false;
                Screenshot.grab(mc.gameDirectory, "compute-parts-test.png", mc.getMainRenderTarget(),
                    message -> Compute.LOGGER.info("[compute-client-test] {}", message.getString()));
                if (partsComplete) Compute.LOGGER.info("[compute-client-test] parts PASS");
                else Compute.LOGGER.error("[compute-client-test] parts FAIL: the computer still lacks parts");
                yield true;
            }
            // ---- the power button ----
            // A program counts in a file and on the screen while the computer runs. Each
            // stage is saved with the mouse over the button, so its tooltip shows.
            case 25 -> {
                mc.setScreen(null);
                server.execute(() -> {
                    open(server);
                    writeCounter(server);
                });
                yield true;
            }
            case 26 -> {
                if (!(mc.screen instanceof ComputerScreen screen) || !screen.onForTest() || countFile == null) yield false;
                // An empty line makes the terminal look for programs again, and find the new one.
                press(screen, GLFW.GLFW_KEY_ENTER);
                yield true;
            }
            case 27 -> {
                if (ticks - stepStarted < 10) yield false;
                ComputerScreen screen = (ComputerScreen) mc.screen;
                for (char c : "counter".toCharArray()) screen.charTyped(c, 0);
                press(screen, GLFW.GLFW_KEY_ENTER);
                yield true;
            }
            case 28 -> {
                if (count() < 5) yield false;
                hoverPower(mc, (ComputerScreen) mc.screen);
                framesAtScreen = screenFrames;
                yield true;
            }
            case 29 -> {
                if (screenFrames < framesAtScreen + 3) yield false;
                Screenshot.grab(mc.gameDirectory, "compute-power-1-on.png", mc.getMainRenderTarget(),
                    message -> Compute.LOGGER.info("[compute-client-test] {}", message.getString()));
                blockOn = null;
                ((ComputerScreen) mc.screen).pressPowerForTest();
                yield true;
            }
            // The screen goes dark, and the block is off.
            case 30 -> {
                if (!(mc.screen instanceof ComputerScreen screen) || screen.onForTest()) yield false;
                server.execute(() -> blockOn = server.overworld().getBlockEntity(pos) instanceof ComputerBlockEntity be
                    && be.isOn());
                countAtOff = count();
                yield true;
            }
            // Two seconds on, the program has counted no further: it stopped.
            case 31 -> {
                if (blockOn == null || ticks - stepStarted < 40) yield false;
                ComputerScreen screen = (ComputerScreen) mc.screen;
                int now = count();
                String failure = blockOn ? "the computer's block is still on"
                    : !screen.darkForTest() ? "the screen didn't go dark"
                    : now != countAtOff ? "its program kept counting, from " + countAtOff + " to " + now : null;
                if (failure != null) {
                    Compute.LOGGER.error("[compute-client-test] power FAIL: {}", failure);
                    editorStep = LAST_STEP - 1;
                    yield true;
                }
                hoverPower(mc, screen);
                framesAtScreen = screenFrames;
                yield true;
            }
            case 32 -> {
                if (screenFrames < framesAtScreen + 3) yield false;
                Screenshot.grab(mc.gameDirectory, "compute-power-2-off.png", mc.getMainRenderTarget(),
                    message -> Compute.LOGGER.info("[compute-client-test] {}", message.getString()));
                ((ComputerScreen) mc.screen).pressPowerForTest();
                yield true;
            }
            // It boots afresh: the terminal's banner, and none of what was on the screen before.
            case 33 -> mc.screen instanceof ComputerScreen screen && screen.onForTest() && !screen.darkForTest()
                && screen.textForTest().contains("ComputeOS") && !screen.textForTest().contains("count");
            case 34 -> {
                if (ticks - stepStarted < 20) yield false;
                ComputerScreen screen = (ComputerScreen) mc.screen;
                hoverPower(mc, screen);
                Screenshot.grab(mc.gameDirectory, "compute-power-3-on-again.png", mc.getMainRenderTarget(),
                    message -> Compute.LOGGER.info("[compute-client-test] {}", message.getString()));
                Compute.LOGGER.info("[compute-client-test] power PASS: the program stopped counting at {} when the"
                    + " button turned the computer off, and a second click booted it afresh ({})", countAtOff,
                    screen.textForTest().strip().replace('\n', '|'));
                yield true;
            }
            // ---- the creative tab in sections ----
            case 35 -> {
                mc.player.closeContainer();
                server.execute(() -> {
                    ServerPlayer player = server.getPlayerList().getPlayers().getFirst();
                    modeBeforeTab = player.gameMode.getGameModeForPlayer();
                    player.setGameMode(net.minecraft.world.level.GameType.CREATIVE);
                });
                yield true;
            }
            case 36 -> {
                if (!mc.player.isCreative()) yield false;
                var screen = new net.minecraft.client.gui.screens.inventory.CreativeModeInventoryScreen(mc.player,
                    mc.player.connection.enabledFeatures(), mc.options.operatorItemsTab().get());
                mc.setScreen(screen);
                // As a player clicks the tab, turning to its page of tabs first.
                ((net.fabricmc.fabric.api.client.itemgroup.v1.FabricCreativeInventoryScreen) screen)
                    .setSelectedItemGroup(ComputeContent.CREATIVE_TAB.get());
                framesAtScreen = screenFrames;
                yield true;
            }
            case 37 -> {
                if (screenFrames < framesAtScreen + 3) yield false;
                Screenshot.grab(mc.gameDirectory, "compute-creative-tab.png", mc.getMainRenderTarget(),
                    message -> Compute.LOGGER.info("[compute-client-test] {}", message.getString()));
                var menu = ((net.minecraft.client.gui.screens.inventory.CreativeModeInventoryScreen) mc.screen).getMenu();
                // Row 0 is the Devices header, row 1 the devices, row 2 the Parts header, row 3 parts.
                boolean headersHidden = !menu.slots.get(0).isActive() && !menu.slots.get(8).isActive()
                    && !menu.slots.get(18).isActive();
                boolean itemsShown = menu.slots.get(9).isActive() && menu.slots.get(9).getItem().is(ComputeContent.COMPUTER_ITEM.get())
                    && menu.slots.get(27).getItem().is(ComputeContent.HARD_DRIVE_CASING.get());
                if (headersHidden && itemsShown) {
                    Compute.LOGGER.info("[compute-client-test] creative tab PASS: Devices, then Parts, each under a header row");
                } else {
                    Compute.LOGGER.error("[compute-client-test] creative tab FAIL: header slots hidden {}, items under them {}"
                        + " (row 1 starts with {}, row 3 with {})", headersHidden, itemsShown,
                        menu.slots.get(9).getItem(), menu.slots.get(27).getItem());
                }
                mc.setScreen(null);
                server.execute(() -> server.getPlayerList().getPlayers().getFirst().setGameMode(modeBeforeTab));
                yield true;
            }
            // ---- a monitor wall ----
            // A wall in front of the player, which a program draws a dashboard on; then the
            // player touches it.
            case 38 -> {
                server.execute(() -> buildWall(server));
                yield true;
            }
            case 39 -> {
                if (wallOrigin == null || !Files.exists(wallDir.resolve("drawn.txt"))) yield false;
                // Looking at the wall, as a player walking up to it would.
                mc.player.setYRot(wallFacing.getOpposite().toYRot());
                mc.player.setXRot(10);
                yield true;
            }
            case 40 -> {
                if (!(mc.level.getBlockEntity(wallOrigin) instanceof MonitorBlockEntity be) || be.clientWall() == 0
                    || MonitorPictures.shownPixel(be.clientWall(), 0, 0) != 0x285A96) {
                    yield false;
                }
                Screenshot.grab(mc.gameDirectory, "compute-monitor-test.png", mc.getMainRenderTarget(),
                    message -> Compute.LOGGER.info("[compute-client-test] {}", message.getString()));
                // Right-clicks the middle of the bottom middle block, as a player would.
                BlockPos block = MonitorBlock.offset(wallOrigin, upright(wallFacing), 1, 1);
                mc.gameMode.useItemOn(mc.player, InteractionHand.MAIN_HAND, new BlockHitResult(
                    Vec3.atCenterOf(block).relative(wallFacing, 0.5), wallFacing, block, false));
                yield true;
            }
            case 41 -> {
                Path touched = wallDir.resolve("touched.txt");
                if (!written(touched) && ticks - stepStarted < STEP_TICKS - 20) yield false;
                String got;
                try {
                    got = Files.readString(touched);
                } catch (IOException e) {
                    got = e.toString();
                }
                // The middle of the bottom middle block of a 3 by 2 wall of 192 by 128 pixels,
                // inside its one texel bezel.
                String want = "monitor_0 96 98 " + mc.player.getGameProfile().getName();
                if (got.equals(want)) {
                    Compute.LOGGER.info("[compute-client-test] monitor PASS: the wall showed the program's picture,"
                        + " and a touch reached it as '{}'", got);
                } else {
                    Compute.LOGGER.error("[compute-client-test] monitor FAIL: the touch reached the program as '{}',"
                        + " expected '{}'", got, want);
                }
                server.execute(() -> clearWall(server));
                yield true;
            }
            // ---- monitors on the floor, then on the ceiling ----
            // The player places two monitors looking down, which must face up with their
            // pictures' tops away from the player; a computer beneath draws on them, and the
            // player touches them. Then the same looking up, where the tops are the edge
            // nearest the player.
            case 42, 47 -> {
                boolean ceiling = editorStep == 47;
                Direction ahead = wallFacing.getOpposite();
                server.execute(() -> flatSetUp(server, ahead, ceiling));
                mc.player.setYRot(ahead.toYRot());
                mc.player.setXRot(ceiling ? -70 : 70);
                yield true;
            }
            case 43, 48 -> {
                if (flatBlocks == null || !mc.player.getMainHandItem().is(ComputeContent.MONITOR_ITEM.get())
                    || ticks - stepStarted < 5) {
                    yield false;
                }
                Direction face = flatCeiling ? Direction.DOWN : Direction.UP;
                for (BlockPos against : flatBlocks) {
                    mc.gameMode.useItemOn(mc.player, InteractionHand.MAIN_HAND, new BlockHitResult(
                        Vec3.atCenterOf(against).relative(face, 0.5), face, against, false));
                }
                yield true;
            }
            case 44, 49 -> {
                if (ticks - stepStarted < 5) yield false;
                server.execute(() -> flatComputer(server));
                // Looking at the monitors' screens.
                mc.player.setXRot(flatCeiling ? -35 : 30);
                yield true;
            }
            case 45, 50 -> {
                if (flatDir == null || !Files.exists(flatDir.resolve("drawn.txt"))) yield false;
                Direction face = flatCeiling ? Direction.DOWN : Direction.UP;
                BlockPos first = flatBlocks.getFirst().relative(face);
                if (!(mc.level.getBlockEntity(first) instanceof MonitorBlockEntity be) || be.clientWall() == 0
                    || MonitorPictures.shownPixel(be.clientWall(), 0, 0) != 0x10301C) {
                    yield false;
                }
                Screenshot.grab(mc.gameDirectory, flatCeiling ? "compute-monitor-ceiling.png" : "compute-monitor-floor.png",
                    mc.getMainRenderTarget(), message -> Compute.LOGGER.info("[compute-client-test] {}", message.getString()));
                // The middle of the first monitor placed, the left one of the two.
                mc.gameMode.useItemOn(mc.player, InteractionHand.MAIN_HAND, new BlockHitResult(
                    Vec3.atCenterOf(first).relative(face, 0.5), face, first, false));
                yield true;
            }
            case 46, 51 -> {
                Path touched = flatDir.resolve("touched.txt");
                if (!written(touched) && ticks - stepStarted < STEP_TICKS - 20) yield false;
                String got;
                try {
                    got = Files.readString(touched);
                } catch (IOException e) {
                    got = e.toString();
                }
                // The middle of the left block of a 2 by 1 wall of 128 by 64 pixels.
                String want = "monitor_0 29 32 " + mc.player.getGameProfile().getName();
                Direction ahead = wallFacing.getOpposite();
                FrontAndTop orientation = flatCeiling ? FrontAndTop.fromFrontAndTop(Direction.DOWN, ahead.getOpposite())
                    : FrontAndTop.fromFrontAndTop(Direction.UP, ahead);
                String wantPlaced = orientation + ", 0,0 and 1,0 of 2x1";
                String where = flatCeiling ? "ceiling" : "floor";
                if (got.equals(want) && wantPlaced.equals(flatPlaced)) {
                    Compute.LOGGER.info("[compute-client-test] monitor {} PASS: placed looking {}, the monitors came out"
                        + " as {}, and a touch reached the program as '{}'", where, flatCeiling ? "up" : "down", flatPlaced, got);
                } else {
                    Compute.LOGGER.error("[compute-client-test] monitor {} FAIL: placed as {}, expected {}; the touch"
                        + " reached the program as '{}', expected '{}'", where, flatPlaced, wantPlaced, got, want);
                }
                server.execute(() -> clearFlat(server));
                mc.player.setXRot(0);
                yield true;
            }
            case LAST_STEP -> {
                mc.stop();
                yield true;
            }
            default -> false;
        };
        if (done) {
            editorStep++;
            stepStarted = ticks;
        } else if (ticks - stepStarted > STEP_TICKS && editorStep < LAST_STEP) {
            String part = editorStep < 8 ? "editor" : editorStep < 19 ? "link" : editorStep < 25 ? "parts"
                : editorStep < 35 ? "power" : editorStep < 38 ? "creative-tab" : editorStep < 42 ? "monitor"
                : editorStep < 47 ? "monitor-floor" : "monitor-ceiling";
            Compute.LOGGER.error("[compute-client-test] {} FAIL: stuck at step {}", part, editorStep);
            Screenshot.grab(mc.gameDirectory, "compute-" + part + "-test.png", mc.getMainRenderTarget(), message -> {
            });
            editorStep = LAST_STEP;
        }
    }

    /** Writes the counting program to the first computer's drive, and notes where it counts. */
    private static void writeCounter(MinecraftServer server) {
        if (!(server.overworld().getBlockEntity(pos) instanceof ComputerBlockEntity be)) return;
        Path dir = ComputeCommon.computers().driveDir(be.driveId());
        try {
            Files.writeString(dir.resolve("counter.py"), COUNTER);
            Files.deleteIfExists(dir.resolve("count.txt"));
            countFile = dir.resolve("count.txt");
        } catch (IOException e) {
            Compute.LOGGER.error("[compute-client-test] cannot write the counting program", e);
        }
    }

    /** How far the counting program has counted, or 0 before it starts. */
    private static int count() {
        try {
            return Integer.parseInt(Files.readString(countFile).strip());
        } catch (IOException | NumberFormatException e) {
            return 0;
        }
    }

    /**
     * Moves the mouse over the power button through Minecraft's own mouse handler, as the
     * window system would, so the screen draws the button's hover state and tooltip.
     */
    private static void hoverPower(Minecraft mc, ComputerScreen screen) {
        double[] at = screen.powerButtonForTest();
        try {
            Method onMove = MouseHandler.class.getDeclaredMethod("onMove", long.class, double.class, double.class);
            onMove.setAccessible(true);
            onMove.invoke(mc.mouseHandler, mc.getWindow().getWindow(), at[0], at[1]);
        } catch (ReflectiveOperationException e) {
            Compute.LOGGER.warn("[compute-client-test] can't move the mouse over the power button", e);
        }
    }

    /** Places a computer with no parts above the first one and uses it, as a player would. */
    private static void useEmptyComputer(MinecraftServer server) {
        ServerPlayer player = server.getPlayerList().getPlayers().getFirst();
        emptyPos = pos.above();
        // A computer left there by an earlier run would keep its parts.
        player.serverLevel().setBlockAndUpdate(emptyPos, net.minecraft.world.level.block.Blocks.AIR.defaultBlockState());
        player.serverLevel().setBlockAndUpdate(emptyPos, ComputeContent.COMPUTER.get().defaultBlockState()
            .setValue(ComputerBlock.FACING, player.getDirection().getOpposite()));
        player.serverLevel().getBlockState(emptyPos).useWithoutItem(player.serverLevel(), player,
            new BlockHitResult(Vec3.atCenterOf(emptyPos), Direction.UP, emptyPos, false));
    }

    /** Uses a Screwdriver on the empty computer, which is off: its parts open. */
    private static void openParts(MinecraftServer server) {
        ServerPlayer player = server.getPlayerList().getPlayers().getFirst();
        ItemStack screwdriver = new ItemStack(ComputeContent.SCREWDRIVER.get());
        player.setItemInHand(InteractionHand.MAIN_HAND, screwdriver);
        player.serverLevel().getBlockState(emptyPos).useItemOn(screwdriver, player.serverLevel(), player,
            InteractionHand.MAIN_HAND, new BlockHitResult(Vec3.atCenterOf(emptyPos), Direction.UP, emptyPos, false));
    }

    /** Shift-clicks one of each part from the inventory into the open parts screen. */
    private static void fillParts(MinecraftServer server) {
        ServerPlayer player = server.getPlayerList().getPlayers().getFirst();
        if (!(player.containerMenu instanceof PartsMenu menu)) return;
        ItemStack drive = new ItemStack(ComputeContent.HARD_DRIVE_ITEM.get());
        drive.set(ComputeContent.DRIVE_SIZE.get(), new DriveSize(2, 5));
        ItemStack[] parts = {drive, PartLevel.stack(ComputeContent.MEMORY.get(), 2),
            PartLevel.stack(ComputeContent.GRAPHICS_CARD.get(), 4)};
        // Inventory slots 9, 10 and 11: the first row above the hotbar.
        for (int i = 0; i < parts.length; i++) {
            player.getInventory().setItem(9 + i, parts[i]);
            menu.quickMoveStack(player, Parts.SLOTS + i);
        }
        partsComplete = player.serverLevel().getBlockEntity(emptyPos) instanceof ComputerBlockEntity be
            && be.specs().complete();
    }

    private static void press(ComputerScreen screen, int key) {
        screen.keyPressed(key, 0, 0);
        screen.keyReleased(key, 0, 0);
    }

    /** The test computer's ID. Server thread only: a server level has no block entities for other threads. */
    private static int computerId() {
        return pos != null && ComputeCommon.computers() != null
            && serverLevel().getBlockEntity(pos) instanceof ComputerBlockEntity be ? be.computerId() : -1;
    }

    private static net.minecraft.server.level.ServerLevel serverLevel() {
        return Minecraft.getInstance().getSingleplayerServer().getPlayerList().getPlayers().getFirst().serverLevel();
    }

    /**
     * Shift+right-clicks the computer with a new Link Card, as a player would, then puts the
     * card in a Programmer and opens the editor on it.
     */
    private static void linkCard(MinecraftServer server) {
        ServerPlayer player = server.getPlayerList().getPlayers().getFirst();
        ItemStack card = new ItemStack(ComputeContent.LINK_CARD_ITEM.get());
        player.setItemInHand(InteractionHand.MAIN_HAND, card);
        player.setShiftKeyDown(true);
        card.useOn(new UseOnContext(player, InteractionHand.MAIN_HAND,
            new BlockHitResult(Vec3.atCenterOf(pos), Direction.UP, pos, false)));
        player.setShiftKeyDown(false);
        LinkCard linked = LinkCardItem.card(card);
        if (linked == null || linked.computer() != computerId()) {
            linkFailure = "the card didn't link to computer " + computerId() + ": " + linked;
            return;
        }
        linkedComputer = linked.computer();
        if (player.serverLevel().getBlockEntity(pos) instanceof ComputerBlockEntity be) linkedDrive = be.driveId();
        ItemStack programmer = new ItemStack(ComputeContent.PROGRAMMER.get());
        programmer.set(ComputeContent.PROGRAMMER_DISC.get(), card.copy());
        player.setItemInHand(InteractionHand.MAIN_HAND, programmer);
        ComputeCommon.programmers().open(player, InteractionHand.MAIN_HAND);
    }

    /**
     * Puts a Handheld Programmer with a labelled data disc in the player's hand, writes the
     * disc's files (off the server thread), then opens the editor as right-clicking does.
     */
    private static void giveProgrammer(MinecraftServer server) {
        ServerPlayer player = server.getPlayerList().getPlayers().getFirst();
        DiscData data = DiscIds.claim(server, null, null).data();
        discId = data.id();
        ItemStack disc = new ItemStack(ComputeContent.DATA_DISC.get());
        disc.set(ComputeContent.DISC.get(), data);
        disc.set(ComputeContent.DISC_LABEL.get(), "Garden");
        disc.set(ComputeContent.BURNED_FROM.get(), ResourceLocation.withDefaultNamespace("music_disc_cat"));
        ItemStack programmer = new ItemStack(ComputeContent.PROGRAMMER.get());
        programmer.set(ComputeContent.PROGRAMMER_DISC.get(), disc);
        player.setItemInHand(InteractionHand.MAIN_HAND, programmer);
        Path dir = ComputeCommon.programmers().discDir(discId);
        CompletableFuture.runAsync(() -> {
            try {
                for (Map.Entry<String, String> f : DISC_FILES.entrySet()) {
                    Path file = dir.resolve(f.getKey());
                    Files.createDirectories(file.getParent());
                    Files.writeString(file, f.getValue());
                }
            } catch (IOException e) {
                Compute.LOGGER.error("[compute-client-test] cannot write the disc's files", e);
            }
        }, Util.ioPool()).thenRunAsync(() -> ComputeCommon.programmers().open(player, InteractionHand.MAIN_HAND), server);
    }

    private static void place(MinecraftServer server) {
        ServerPlayer player = server.getPlayerList().getPlayers().getFirst();
        pos = player.blockPosition().relative(player.getDirection(), 2);
        ComputerBlock block = ComputeContent.COMPUTER.get();
        // A computer left there by an earlier run would keep running on its old drive.
        player.serverLevel().setBlockAndUpdate(pos, net.minecraft.world.level.block.Blocks.AIR.defaultBlockState());
        player.serverLevel().setBlockAndUpdate(pos,
            block.defaultBlockState().setValue(ComputerBlock.FACING, player.getDirection().getOpposite()));
        if (player.serverLevel().getBlockEntity(pos) instanceof ComputerBlockEntity be) {
            // The parts a player would put in with a Screwdriver: 192 by 108, as the screenshots expect.
            ItemStack drive = new ItemStack(ComputeContent.HARD_DRIVE_ITEM.get());
            drive.set(ComputeContent.DRIVE_SIZE.get(), new DriveSize(4, 0));
            be.parts().setItem(Parts.HARD_DRIVE, drive);
            be.parts().setItem(Parts.MEMORY, PartLevel.stack(ComputeContent.MEMORY.get(), 3));
            be.parts().setItem(Parts.GRAPHICS_CARD, PartLevel.stack(ComputeContent.GRAPHICS_CARD.get(), 2));
            be.turnOn();
            try {
                Path dir = ComputeCommon.computers().driveDir(be.driveId());
                Files.createDirectories(dir);
                Files.writeString(dir.resolve("hello.py"), PROGRAM);
            } catch (IOException e) {
                Compute.LOGGER.error("[compute-client-test] cannot write the test program", e);
            }
        }
    }

    /** Where the creative check places computers, the player's game mode before it, and what the first placement did. */
    private static BlockPos creativeAt;
    private static net.minecraft.world.level.GameType modeBefore;
    private static String creativeWithId;

    /**
     * Puts a computer in the player's hand in creative mode, with an ID or without, and a
     * floor beside the first computer to place it on.
     */
    private static void creativeSetUp(MinecraftServer server, boolean withId) {
        ServerPlayer player = server.getPlayerList().getPlayers().getFirst();
        net.minecraft.server.level.ServerLevel level = player.serverLevel();
        if (withId) {
            modeBefore = player.gameMode.getGameModeForPlayer();
            player.setGameMode(net.minecraft.world.level.GameType.CREATIVE);
            creativeAt = pos.relative(player.getDirection().getClockWise(), 2);
            level.setBlockAndUpdate(creativeAt.below(), net.minecraft.world.level.block.Blocks.STONE.defaultBlockState());
        }
        level.setBlockAndUpdate(creativeAt, net.minecraft.world.level.block.Blocks.AIR.defaultBlockState());
        ItemStack computer = new ItemStack(ComputeContent.COMPUTER_ITEM.get());
        if (withId) computer.set(ComputeContent.COMPUTER_ID.get(), ComputerIds.issue(level, creativeAt));
        player.setItemInHand(InteractionHand.MAIN_HAND, computer);
    }

    /** Right-clicks the top of the floor with what the player holds, through the client's game mode. */
    private static void useFromHand(Minecraft mc) {
        BlockPos below = creativeAt.below();
        mc.gameMode.useItemOn(mc.player, InteractionHand.MAIN_HAND,
            new BlockHitResult(Vec3.atCenterOf(below).relative(Direction.UP, 0.5), Direction.UP, below, false));
    }

    /**
     * Notes what a placement did, on the server and in the client's hand. After the second,
     * it says whether the computer with an ID left the hand and the one without stayed, and
     * puts things back.
     */
    private static void creativeCheck(MinecraftServer server, String client, boolean last) {
        ServerPlayer player = server.getPlayerList().getPlayers().getFirst();
        net.minecraft.server.level.ServerLevel level = player.serverLevel();
        boolean placed = level.getBlockEntity(creativeAt) instanceof ComputerBlockEntity;
        String said = (placed ? "placed" : "not placed") + ", the hand holds " + held(player.getMainHandItem())
            + " (the client's " + client + ")";
        if (!last) {
            creativeWithId = said;
            creativeSetUp(server, false);
            return;
        }
        player.setGameMode(modeBefore);
        player.setItemInHand(InteractionHand.MAIN_HAND, ItemStack.EMPTY);
        level.setBlockAndUpdate(creativeAt, net.minecraft.world.level.block.Blocks.AIR.defaultBlockState());
        level.setBlockAndUpdate(creativeAt.below(), net.minecraft.world.level.block.Blocks.AIR.defaultBlockState());
        for (var drop : level.getEntitiesOfClass(net.minecraft.world.entity.item.ItemEntity.class,
            new net.minecraft.world.phys.AABB(creativeAt).inflate(1))) {
            drop.discard();
        }
        if (creativeWithId.equals("placed, the hand holds nothing (the client's nothing)")
            && said.equals("placed, the hand holds 1 compute:computer (the client's 1 compute:computer)")) {
            Compute.LOGGER.info("[compute-client-test] creative PASS: a computer with an ID left the hand, one"
                + " without stayed");
        } else {
            Compute.LOGGER.error("[compute-client-test] creative FAIL: with an ID {}; without {}", creativeWithId, said);
        }
    }

    /**
     * Whether a program has written {@code file}. Opening a file to write makes it, empty,
     * before the write lands, which may be a host call or two later.
     */
    private static boolean written(Path file) {
        try {
            return Files.size(file) > 0;
        } catch (IOException e) {
            return false;
        }
    }

    private static String held(ItemStack stack) {
        return stack.isEmpty() ? "nothing" : stack.getCount() + " " + BuiltInRegistries.ITEM.getKey(stack.getItem());
    }

    /**
     * Builds, or takes away, two connectors on stone above the first computer, facing the
     * player: one on its own, which is only its plate, and one a cable joins from the side,
     * which shows the cable through it. The player holds a cable meanwhile.
     */
    private static void cables(MinecraftServer server, boolean build) {
        ServerPlayer player = server.getPlayerList().getPlayers().getFirst();
        net.minecraft.server.level.ServerLevel level = player.serverLevel();
        Direction facing = player.getDirection();
        BlockPos left = pos.above().relative(facing).relative(facing.getCounterClockWise());
        BlockPos right = pos.above().relative(facing).relative(facing.getClockWise());
        BlockPos joined = right.relative(facing.getOpposite());
        BlockPos cable = joined.relative(facing.getClockWise());
        // The empty computer of an earlier run would stand in the way; the parts check puts it back.
        List<BlockPos> all = List.of(pos.above(), left.relative(facing.getOpposite()), joined, cable, left, right);
        for (BlockPos p : all) level.setBlockAndUpdate(p, net.minecraft.world.level.block.Blocks.AIR.defaultBlockState());
        if (!build) {
            player.setItemInHand(InteractionHand.MAIN_HAND, ItemStack.EMPTY);
            return;
        }
        level.setBlockAndUpdate(left, net.minecraft.world.level.block.Blocks.STONE.defaultBlockState());
        level.setBlockAndUpdate(right, net.minecraft.world.level.block.Blocks.STONE.defaultBlockState());
        connect(level, left, facing.getOpposite());
        connect(level, right, facing.getOpposite());
        level.setBlockAndUpdate(cable, io.github.midori0.compute.cable.CableBlock.withArms(
            ComputeContent.CABLE.get().defaultBlockState(), level, cable));
        player.setItemInHand(InteractionHand.MAIN_HAND, new ItemStack(ComputeContent.CABLE_ITEM.get()));
        var alone = level.getBlockState(left.relative(facing.getOpposite()));
        var withCable = level.getBlockState(joined);
        Compute.LOGGER.info("[compute-client-test] cables: the lone connector is {}, the joined one {}", alone, withCable);
    }

    /** Uses a connector on {@code face} of the block at {@code pos}, as a player would. */
    private static void connect(net.minecraft.server.level.ServerLevel level, BlockPos pos, Direction face) {
        ItemStack stack = new ItemStack(ComputeContent.CONNECTOR.get());
        BlockHitResult hit = new BlockHitResult(Vec3.atCenterOf(pos).relative(face, 0.5), face, pos, false);
        stack.useOn(new UseOnContext(level, null, InteractionHand.MAIN_HAND, stack, hit) {
        });
    }

    private static final String MONITOR_PROGRAM = """
        from devices import find, Monitor
        from events import events
        mon = find(Monitor)
        mon.clear(0x0C1018)
        mon.rect(0, 0, mon.width, 11, 0x285A96)
        mon.set_text_color(0xF0F4FA)
        mon.text(2, 1, "Storage")
        rows = [("Iron", 0.64, 0xC8C8CD), ("Coal", 0.30, 0x5A5A60), ("Gold", 0.82, 0xF0C83C),
                ("Redstone", 0.45, 0xD23228), ("Lapis", 0.20, 0x3250C8), ("Copper", 0.72, 0xDC7850),
                ("Quartz", 0.12, 0xE6E1D7), ("Emerald", 0.55, 0x3CC86E)]
        width = max([mon.measure(name) for name, part, color in rows]) + 4
        y = 14
        for name, part, color in rows:
            if y + 9 > mon.height - 10:
                break
            mon.set_text_color(0xD2D7E1)
            mon.text(2, y, name)
            bar = mon.width - 4 - width
            mon.rect(2 + width, y + 1, bar, 6, 0x242832)
            mon.rect(2 + width, y + 1, max(1, int(bar * part)), 6, color)
            y += 10
        mon.set_text_color(0x50DC50)
        mon.text(2, mon.height - 9, "Touch the screen")
        with open("drawn.txt", "w") as f:
            f.write("drawn")
        for e in events():
            if e.name == "monitor_touched":
                mon.rect(e.x - 2, e.y - 2, 5, 5, 0xFFFFFF)
                with open("touched.txt", "w") as f:
                    f.write(" ".join([e.device.name, str(e.x), str(e.y), e.player]))
        """;
    /** The monitor wall's top left block, the way it faces, its computer, and that computer's drive. */
    private static volatile BlockPos wallOrigin;
    private static volatile Direction wallFacing;
    private static volatile BlockPos wallComputer;
    private static volatile Path wallDir;

    /**
     * Builds a 3 by 2 monitor wall four blocks to the player's left, facing the player once
     * they turn to it, with a computer behind it running {@link #MONITOR_PROGRAM}.
     */
    private static void buildWall(MinecraftServer server) {
        ServerPlayer player = server.getPlayerList().getPlayers().getFirst();
        net.minecraft.server.level.ServerLevel level = player.serverLevel();
        Direction toWall = player.getDirection().getCounterClockWise();
        Direction facing = toWall.getOpposite();
        BlockPos feet = player.blockPosition();
        BlockPos middle = feet.relative(toWall, 4);
        Direction right = MonitorBlock.right(upright(facing));
        // A clear view to it.
        for (int d = 1; d <= 6; d++) {
            for (int side = -2; side <= 2; side++) {
                for (int up = 0; up <= 2; up++) {
                    level.setBlockAndUpdate(feet.relative(toWall, d).relative(right, side).above(up),
                        net.minecraft.world.level.block.Blocks.AIR.defaultBlockState());
                }
            }
        }
        var monitor = ComputeContent.MONITOR.get().defaultBlockState().setValue(MonitorBlock.ORIENTATION, upright(facing));
        for (int side = -1; side <= 1; side++) {
            for (int up = 0; up <= 1; up++) level.setBlockAndUpdate(middle.relative(right, side).above(up), monitor);
        }
        BlockPos cable = middle.relative(toWall);
        BlockPos computer = cable.relative(toWall);
        level.setBlockAndUpdate(cable, io.github.midori0.compute.cable.CableBlock.withArms(
            ComputeContent.CABLE.get().defaultBlockState(), level, cable));
        level.setBlockAndUpdate(computer, ComputeContent.COMPUTER.get().defaultBlockState()
            .setValue(ComputerBlock.FACING, facing));
        connect(level, middle, toWall);
        connect(level, computer, facing);
        wallDir = startComputer(level, computer, MONITOR_PROGRAM);
        wallFacing = facing;
        wallComputer = computer;
        // The top left block, as a player facing the wall sees it.
        wallOrigin = middle.relative(right, -1).above();
    }

    /** The orientation of a monitor on a wall, facing {@code facing}. */
    private static FrontAndTop upright(Direction facing) {
        return FrontAndTop.fromFrontAndTop(facing, Direction.UP);
    }

    /**
     * Gives the computer at {@code pos} parts, writes {@code program} as its startup.py,
     * and turns it on. Returns its drive's directory, where the program writes what it saw.
     */
    private static Path startComputer(net.minecraft.server.level.ServerLevel level, BlockPos pos, String program) {
        if (!(level.getBlockEntity(pos) instanceof ComputerBlockEntity be)) return null;
        ItemStack drive = new ItemStack(ComputeContent.HARD_DRIVE_ITEM.get());
        drive.set(ComputeContent.DRIVE_SIZE.get(), new DriveSize(1, 0));
        be.parts().setItem(Parts.HARD_DRIVE, drive);
        be.parts().setItem(Parts.MEMORY, PartLevel.stack(ComputeContent.MEMORY.get(), 3));
        be.parts().setItem(Parts.GRAPHICS_CARD, PartLevel.stack(ComputeContent.GRAPHICS_CARD.get(), 2));
        Path dir = null;
        try {
            dir = ComputeCommon.computers().driveDir(be.driveId());
            Files.createDirectories(dir);
            Files.deleteIfExists(dir.resolve("drawn.txt"));
            Files.deleteIfExists(dir.resolve("touched.txt"));
            Files.writeString(dir.resolve("startup.py"), program);
        } catch (IOException e) {
            Compute.LOGGER.error("[compute-client-test] cannot write the monitor program", e);
        }
        be.turnOn();
        return dir;
    }

    private static final String FLAT_PROGRAM = """
        from devices import find, Monitor
        from events import events
        mon = find(Monitor)
        mon.clear(0x10301C)
        mon.set_text_color(0xFFFFFF)
        mon.text(4, 4, "Top left")
        mon.rect(0, mon.height - 8, mon.width, 8, 0xC03030)
        with open("drawn.txt", "w") as f:
            f.write("drawn")
        for e in events():
            if e.name == "monitor_touched":
                with open("touched.txt", "w") as f:
                    f.write(" ".join([e.device.name, str(e.x), str(e.y), e.player]))
        """;
    /**
     * The two blocks the player places monitors against, left then right, whether they are a
     * ceiling, how the monitors came out, and the computer's drive.
     */
    private static volatile List<BlockPos> flatBlocks;
    private static volatile boolean flatCeiling;
    private static volatile String flatPlaced;
    private static volatile Path flatDir;

    /**
     * Puts two stone blocks to place monitors against, two blocks {@code ahead} of the
     * player: in the ground, or overhead as a ceiling, with stone beyond them for the
     * computer to replace. Puts two monitors in the player's hand.
     */
    private static void flatSetUp(MinecraftServer server, Direction ahead, boolean ceiling) {
        ServerPlayer player = server.getPlayerList().getPlayers().getFirst();
        net.minecraft.server.level.ServerLevel level = player.serverLevel();
        BlockPos near = player.blockPosition().relative(ahead, 2);
        BlockPos left = ceiling ? near.above(4) : near.below();
        Direction out = ceiling ? Direction.DOWN : Direction.UP;
        List<BlockPos> blocks = List.of(left, left.relative(ahead.getClockWise()));
        for (BlockPos p : blocks) {
            level.setBlockAndUpdate(p, net.minecraft.world.level.block.Blocks.STONE.defaultBlockState());
            level.setBlockAndUpdate(p.relative(out.getOpposite()), net.minecraft.world.level.block.Blocks.STONE.defaultBlockState());
            // Room for the monitor, and on the ceiling a clear view up to it.
            for (int i = 1; i <= (ceiling ? 4 : 1); i++) {
                level.setBlockAndUpdate(p.relative(out, i), net.minecraft.world.level.block.Blocks.AIR.defaultBlockState());
            }
        }
        player.setItemInHand(InteractionHand.MAIN_HAND, new ItemStack(ComputeContent.MONITOR_ITEM.get(), 2));
        flatCeiling = ceiling;
        flatDir = null;
        flatBlocks = blocks;
    }

    /**
     * Notes how the monitors came out, then puts a cable behind the left one, in place of
     * the stone it went against, and a computer beyond that, running {@link #FLAT_PROGRAM}.
     */
    private static void flatComputer(MinecraftServer server) {
        net.minecraft.server.level.ServerLevel level = serverLevel();
        Direction out = flatCeiling ? Direction.DOWN : Direction.UP;
        List<String> placed = new ArrayList<>();
        for (BlockPos p : flatBlocks) {
            if (level.getBlockEntity(p.relative(out)) instanceof MonitorBlockEntity m) {
                placed.add(m.col() + "," + m.row() + (placed.isEmpty() ? "" : " of " + m.width() + "x" + m.height()));
            } else {
                placed.add("nothing");
            }
        }
        var first = level.getBlockState(flatBlocks.getFirst().relative(out));
        String orientation = first.hasProperty(MonitorBlock.ORIENTATION) ? first.getValue(MonitorBlock.ORIENTATION).toString()
            : first.toString();
        flatPlaced = orientation + ", " + String.join(" and ", placed);
        BlockPos cable = flatBlocks.getFirst();
        BlockPos computer = cable.relative(out.getOpposite());
        level.setBlockAndUpdate(cable, io.github.midori0.compute.cable.CableBlock.withArms(
            ComputeContent.CABLE.get().defaultBlockState(), level, cable));
        level.setBlockAndUpdate(computer, ComputeContent.COMPUTER.get().defaultBlockState());
        connect(level, cable.relative(out), out.getOpposite());
        connect(level, computer, out);
        flatDir = startComputer(level, computer, FLAT_PROGRAM);
    }

    private static void clearFlat(MinecraftServer server) {
        net.minecraft.server.level.ServerLevel level = serverLevel();
        Direction out = flatCeiling ? Direction.DOWN : Direction.UP;
        for (BlockPos p : flatBlocks) {
            for (BlockPos q : List.of(p.relative(out), p, p.relative(out.getOpposite()))) {
                level.setBlockAndUpdate(q, net.minecraft.world.level.block.Blocks.AIR.defaultBlockState());
            }
        }
        server.getPlayerList().getPlayers().getFirst().setItemInHand(InteractionHand.MAIN_HAND, ItemStack.EMPTY);
    }

    private static void clearWall(MinecraftServer server) {
        net.minecraft.server.level.ServerLevel level = serverLevel();
        BlockPos middle = MonitorBlock.offset(wallOrigin, upright(wallFacing), 1, 1);
        Direction toWall = wallFacing.getOpposite();
        for (BlockPos p : List.of(wallComputer, middle.relative(toWall))) {
            level.setBlockAndUpdate(p, net.minecraft.world.level.block.Blocks.AIR.defaultBlockState());
        }
        for (int col = 0; col < 3; col++) {
            for (int row = 0; row < 2; row++) {
                level.setBlockAndUpdate(MonitorBlock.offset(wallOrigin, upright(wallFacing), col, row),
                    net.minecraft.world.level.block.Blocks.AIR.defaultBlockState());
            }
        }
    }

    private static void open(MinecraftServer server) {
        ServerPlayer player = server.getPlayerList().getPlayers().getFirst();
        ServerComputers computers = ComputeCommon.computers();
        if (computers != null && player.serverLevel().getBlockEntity(pos) instanceof ComputerBlockEntity be) {
            computers.open(player, be);
        }
    }
}
