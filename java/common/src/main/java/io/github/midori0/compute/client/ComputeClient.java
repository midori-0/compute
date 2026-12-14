package io.github.midori0.compute.client;

import io.github.midori0.compute.Compute;
import io.github.midori0.compute.ComputeContent;
import io.github.midori0.compute.client.editor.EditorScreen;
import io.github.midori0.compute.config.DiscSettings;
import io.github.midori0.compute.config.DriveSettings;
import io.github.midori0.compute.config.MonitorSettings;
import io.github.midori0.compute.disc.DataDiscItem;
import io.github.midori0.compute.disc.RomDiscInfo;
import io.github.midori0.compute.disc.SharedDiscData;
import io.github.midori0.compute.link.LinkCard;
import io.github.midori0.compute.link.LinkCardItem;
import io.github.midori0.compute.parts.PartLevel;
import io.github.midori0.compute.programmer.HandheldProgrammerItem;
import io.github.midori0.compute.network.ClientDispatch;
import io.github.midori0.compute.network.ServerDataPayload;
import net.minecraft.client.Minecraft;
import net.minecraft.client.renderer.item.ClampedItemPropertyFunction;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.world.item.CreativeModeTab;

import java.util.LinkedHashMap;
import java.util.Map;

/** Client setup. Each loader's client entrypoint calls {@link #init()} and registers the screen. */
public final class ComputeClient {
    private ComputeClient() {
    }

    public static void init() {
        ClientDispatch.screen = p -> {
            if (Minecraft.getInstance().screen instanceof ComputerScreen screen && screen.computer() == p.computer()) {
                screen.applyUpdate(p.data());
            } else if (Minecraft.getInstance().screen instanceof EditorScreen editor) {
                editor.screenUpdate(p.computer(), p.data());
            }
        };
        ClientDispatch.state = p -> {
            if (Minecraft.getInstance().screen instanceof ComputerScreen screen && screen.computer() == p.computer()) {
                screen.setPowerState(p.state(), p.message());
            }
        };
        ClientDispatch.openRename = p -> Minecraft.getInstance().setScreen(new RenameDeviceScreen(p));
        ClientDispatch.monitor = MonitorPictures::update;
        ClientDispatch.serverData = ComputeClient::serverData;
        ClientDispatch.programmerOpen = ProgrammerClient::onOpen;
        ClientDispatch.programmerReply = ProgrammerClient::onReply;
        ClientDispatch.programmerStatus = ProgrammerClient::onStatus;
        ProgrammerClient.opener = EditorScreen::open;
    }

    /**
     * The Programmer's model property {@link #HAS_DISC}: its screen lights up while it holds
     * a disc. Vanilla keeps property registration private, so each loader registers it.
     */
    public static final ResourceLocation HAS_DISC = ResourceLocation.fromNamespaceAndPath(Compute.MOD_ID, "has_disc");

    public static final ClampedItemPropertyFunction HAS_DISC_PROPERTY =
        (stack, level, entity, seed) -> HandheldProgrammerItem.disc(stack).isEmpty() ? 0 : 1;

    /** The Link Card's model property {@link #LINKED}: its ender pearl glows once the card is linked. */
    public static final ResourceLocation LINKED = ResourceLocation.fromNamespaceAndPath(Compute.MOD_ID, "linked");

    /**
     * A memory module's or graphics card's level, for their item models, in tenths (level 2
     * is 0.2): item properties are clamped between 0 and 1.
     */
    public static final ResourceLocation LEVEL = ResourceLocation.fromNamespaceAndPath(Compute.MOD_ID, "level");
    public static final ClampedItemPropertyFunction LEVEL_PROPERTY = (stack, level, entity, seed) -> PartLevel.of(stack) / 10f;

    public static final ClampedItemPropertyFunction LINKED_PROPERTY = (stack, level, entity, seed) -> {
        LinkCard card = LinkCardItem.card(stack);
        return card != null && card.linked() ? 1 : 0;
    };

    /** The server's disc and drive settings and ROM discs. Values no server could have are ignored. */
    static void serverData(ServerDataPayload p) {
        long limit = 1L << 30;
        DiscSettings settings = SharedDiscData.settings();
        if (p.baseCapacity() >= 0 && p.capacityPerRedstone() >= 0 && p.maxCapacity() >= p.baseCapacity()
            && p.maxCapacity() <= limit && p.capacityPerRedstone() <= limit) {
            settings = new DiscSettings(p.baseCapacity(), p.capacityPerRedstone(), p.maxCapacity(), settings.burnSeconds());
        }
        DriveSettings drives = p.driveMaxCapacity() > 0 && p.driveMaxCapacity() <= limit
            ? new DriveSettings(p.driveMaxCapacity()) : SharedDiscData.drives();
        Map<net.minecraft.resources.ResourceLocation, RomDiscInfo> roms = new LinkedHashMap<>();
        for (RomDiscInfo info : p.romDiscs()) {
            if (!info.label().isBlank() && info.label().length() <= DataDiscItem.MAX_LABEL) roms.put(info.id(), info);
        }
        SharedDiscData.set(settings, drives, roms);
        if (p.monitorViewDistance() >= MonitorSettings.MIN_VIEW_DISTANCE
            && p.monitorViewDistance() <= MonitorSettings.MAX_VIEW_DISTANCE) {
            MonitorPictures.setViewDistance(p.monitorViewDistance());
        }
        // The creative tab lists the ROM discs, so it is built again with the new ones.
        Minecraft mc = Minecraft.getInstance();
        if (mc.player != null && mc.level != null) {
            boolean ops = mc.options.operatorItemsTab().get() && mc.player.canUseGameMasterBlocks();
            ComputeContent.CREATIVE_TAB.get().buildContents(new CreativeModeTab.ItemDisplayParameters(
                mc.player.connection.enabledFeatures(), ops, mc.level.registryAccess()));
        }
    }
}
