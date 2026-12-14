package io.github.midori0.compute.fabric;

import io.github.midori0.compute.Compute;
import io.github.midori0.compute.ComputeContent;
import io.github.midori0.compute.client.ComputeClient;
import io.github.midori0.compute.client.ComputerScreen;
import io.github.midori0.compute.client.DiscModels;
import io.github.midori0.compute.client.MonitorPictures;
import io.github.midori0.compute.client.MonitorRenderer;
import io.github.midori0.compute.client.PartsScreen;
import io.github.midori0.compute.client.ProgrammerMenuScreen;
import io.github.midori0.compute.client.editor.EditorScreen;
import net.fabricmc.api.ClientModInitializer;
import net.fabricmc.fabric.api.client.event.lifecycle.v1.ClientTickEvents;
import net.fabricmc.fabric.api.client.rendering.v1.WorldRenderEvents;
import net.fabricmc.fabric.api.client.model.loading.v1.ModelLoadingPlugin;
import net.fabricmc.fabric.api.client.networking.v1.ClientPlayNetworking;
import net.fabricmc.fabric.api.resource.ResourceManagerHelper;
import net.fabricmc.fabric.api.resource.SimpleSynchronousResourceReloadListener;
import net.minecraft.client.gui.screens.MenuScreens;
import net.minecraft.client.renderer.blockentity.BlockEntityRenderers;
import net.minecraft.client.renderer.item.ItemProperties;
import net.minecraft.network.protocol.common.custom.CustomPacketPayload;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.server.packs.PackType;
import net.minecraft.server.packs.resources.ResourceManager;

public final class ComputeFabricClient implements ClientModInitializer {
    @Override
    public void onInitializeClient() {
        ComputeClient.init();
        MenuScreens.register(ComputeContent.COMPUTER_MENU.get(), ComputerScreen::new);
        MenuScreens.register(ComputeContent.PROGRAMMER_MENU.get(), ProgrammerMenuScreen::new);
        MenuScreens.register(ComputeContent.PARTS_MENU.get(), PartsScreen::new);
        // Fabric's transitive access wideners make this public.
        ItemProperties.register(ComputeContent.PROGRAMMER.get(), ComputeClient.HAS_DISC, ComputeClient.HAS_DISC_PROPERTY);
        ItemProperties.register(ComputeContent.LINK_CARD_ITEM.get(), ComputeClient.LINKED, ComputeClient.LINKED_PROPERTY);
        ItemProperties.register(ComputeContent.MEMORY.get(), ComputeClient.LEVEL, ComputeClient.LEVEL_PROPERTY);
        ItemProperties.register(ComputeContent.GRAPHICS_CARD.get(), ComputeClient.LEVEL, ComputeClient.LEVEL_PROPERTY);
        for (ComputeFabric.Clientbound<?> c : ComputeFabric.CLIENTBOUND) register(c);
        // Fabric's transitive access wideners make this public too.
        BlockEntityRenderers.register(ComputeContent.MONITOR_BLOCK_ENTITY.get(), MonitorRenderer::new);
        // Before the world is drawn, so walls show this frame's pictures.
        WorldRenderEvents.START.register(context -> MonitorPictures.prepare());
        ClientTickEvents.END_CLIENT_TICK.register(client -> MonitorPictures.tick());
        ModelLoadingPlugin.register(plugin -> plugin.modifyModelAfterBake().register(
            (model, context) -> model != null && DiscModels.wraps(context.topLevelId()) ? DiscModels.wrap(model, DiscOverrides::new) : model));
        ResourceManagerHelper.get(PackType.CLIENT_RESOURCES).registerReloadListener(new SimpleSynchronousResourceReloadListener() {
            private final ResourceLocation id = ResourceLocation.fromNamespaceAndPath(Compute.MOD_ID, "editor_font_cache");

            @Override
            public ResourceLocation getFabricId() {
                return id;
            }

            @Override
            public void onResourceManagerReload(ResourceManager manager) {
                EditorScreen.clearFontCache();
            }
        });
        ClientSmokeTest.register();
    }

    private static <P extends CustomPacketPayload> void register(ComputeFabric.Clientbound<P> c) {
        ClientPlayNetworking.registerGlobalReceiver(c.type(), (payload, context) -> c.handler().accept(payload));
    }
}
