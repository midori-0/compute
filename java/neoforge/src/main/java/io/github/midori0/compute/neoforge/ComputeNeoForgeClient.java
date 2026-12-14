package io.github.midori0.compute.neoforge;

import io.github.midori0.compute.Compute;
import io.github.midori0.compute.ComputeContent;
import io.github.midori0.compute.client.ComputeClient;
import io.github.midori0.compute.client.ComputerScreen;
import io.github.midori0.compute.client.CreativeSections;
import io.github.midori0.compute.client.DiscModels;
import io.github.midori0.compute.client.MonitorPictures;
import io.github.midori0.compute.client.MonitorRenderer;
import io.github.midori0.compute.client.PartsScreen;
import io.github.midori0.compute.client.ProgrammerMenuScreen;
import io.github.midori0.compute.client.editor.EditorScreen;
import net.neoforged.api.distmarker.Dist;
import net.neoforged.bus.api.IEventBus;
import net.neoforged.fml.common.Mod;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.screens.TitleScreen;
import net.minecraft.client.renderer.item.ItemProperties;
import net.minecraft.server.packs.resources.ResourceManagerReloadListener;
import net.minecraft.world.phys.AABB;
import io.github.midori0.compute.monitor.MonitorBlockEntity;
import net.neoforged.fml.event.lifecycle.FMLClientSetupEvent;
import net.neoforged.neoforge.client.event.ClientTickEvent;
import net.neoforged.neoforge.client.event.EntityRenderersEvent;
import net.neoforged.neoforge.client.event.ModelEvent;
import net.neoforged.neoforge.client.event.RegisterClientReloadListenersEvent;
import net.neoforged.neoforge.client.event.RenderFrameEvent;
import net.neoforged.neoforge.client.event.RegisterMenuScreensEvent;
import net.neoforged.neoforge.client.event.ScreenEvent;
import net.neoforged.neoforge.common.NeoForge;

@Mod(value = Compute.MOD_ID, dist = Dist.CLIENT)
public final class ComputeNeoForgeClient {
    public ComputeNeoForgeClient(IEventBus modBus) {
        ComputeClient.init();
        modBus.addListener(RegisterMenuScreensEvent.class,
            e -> {
                e.register(ComputeContent.COMPUTER_MENU.get(), ComputerScreen::new);
                e.register(ComputeContent.PROGRAMMER_MENU.get(), ProgrammerMenuScreen::new);
                e.register(ComputeContent.PARTS_MENU.get(), PartsScreen::new);
            });
        modBus.addListener(FMLClientSetupEvent.class, e -> e.enqueueWork(() -> {
            ItemProperties.register(ComputeContent.PROGRAMMER.get(), ComputeClient.HAS_DISC, ComputeClient.HAS_DISC_PROPERTY);
            ItemProperties.register(ComputeContent.LINK_CARD_ITEM.get(), ComputeClient.LINKED, ComputeClient.LINKED_PROPERTY);
            ItemProperties.register(ComputeContent.MEMORY.get(), ComputeClient.LEVEL, ComputeClient.LEVEL_PROPERTY);
            ItemProperties.register(ComputeContent.GRAPHICS_CARD.get(), ComputeClient.LEVEL, ComputeClient.LEVEL_PROPERTY);
        }));
        modBus.addListener(EntityRenderersEvent.RegisterRenderers.class,
            e -> e.registerBlockEntityRenderer(ComputeContent.MONITOR_BLOCK_ENTITY.get(), context -> new MonitorRenderer(context) {
                // The whole wall, which is drawn from its origin: culled by the origin's box, it
                // would vanish while the rest is in view.
                @Override
                public AABB getRenderBoundingBox(MonitorBlockEntity be) {
                    return MonitorRenderer.box(be);
                }
            }));
        // Before the frame is drawn, so walls show this frame's pictures.
        NeoForge.EVENT_BUS.addListener(RenderFrameEvent.Pre.class, e -> MonitorPictures.prepare());
        NeoForge.EVENT_BUS.addListener(ClientTickEvent.Post.class, e -> MonitorPictures.tick());
        modBus.addListener(ModelEvent.ModifyBakingResult.class,
            e -> e.getModels().replaceAll((id, model) -> DiscModels.wraps(id) ? DiscModels.wrap(model, DiscOverrides::new) : model));
        modBus.addListener(RegisterClientReloadListenersEvent.class,
            e -> e.registerReloadListener((ResourceManagerReloadListener) manager -> EditorScreen.clearFontCache()));
        if ("1".equals(System.getenv("COMPUTE_CLIENT_TEST"))) {
            // Development check of the client mixins, which the server smoke test never loads:
            // COMPUTE_CLIENT_TEST=1 ./gradlew :neoforge:runClient (headless, under xvfb-run).
            NeoForge.EVENT_BUS.addListener(ScreenEvent.Opening.class, e -> {
                if (!(e.getNewScreen() instanceof TitleScreen)) return;
                String wrong = CreativeSections.selfTest();
                if (wrong == null) Compute.LOGGER.info("[compute-client-test] creative tab mixins PASS on NeoForge");
                else Compute.LOGGER.error("[compute-client-test] creative tab mixins FAIL on NeoForge: {}", wrong);
                Minecraft.getInstance().stop();
            });
        }
    }
}
