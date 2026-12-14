package io.github.midori0.compute.fabric;

import io.github.midori0.compute.Compute;
import io.github.midori0.compute.ComputeCommon;
import io.github.midori0.compute.device.Energy;
import io.github.midori0.compute.device.FluidAccess;
import io.github.midori0.compute.device.ItemAccess;
import io.github.midori0.compute.platform.Platform;
import net.fabricmc.api.ModInitializer;
import net.fabricmc.fabric.api.command.v2.CommandRegistrationCallback;
import net.fabricmc.fabric.api.event.lifecycle.v1.ServerChunkEvents;
import net.fabricmc.fabric.api.event.lifecycle.v1.ServerEntityEvents;
import net.fabricmc.fabric.api.event.lifecycle.v1.ServerLifecycleEvents;
import net.fabricmc.fabric.api.event.lifecycle.v1.ServerTickEvents;
import net.fabricmc.fabric.api.event.player.PlayerBlockBreakEvents;
import net.fabricmc.fabric.api.itemgroup.v1.FabricItemGroup;
import net.fabricmc.fabric.api.networking.v1.PayloadTypeRegistry;
import net.fabricmc.fabric.api.networking.v1.ServerPlayConnectionEvents;
import net.fabricmc.fabric.api.networking.v1.ServerPlayNetworking;
import net.fabricmc.fabric.api.registry.CompostingChanceRegistry;
import net.fabricmc.fabric.api.registry.FuelRegistry;
import net.fabricmc.fabric.api.resource.IdentifiableResourceReloadListener;
import net.fabricmc.fabric.api.resource.ResourceManagerHelper;
import net.fabricmc.fabric.api.screenhandler.v1.ExtendedScreenHandlerFactory;
import net.fabricmc.fabric.api.screenhandler.v1.ExtendedScreenHandlerType;
import net.fabricmc.fabric.api.transfer.v1.fluid.FluidStorage;
import net.fabricmc.fabric.api.transfer.v1.fluid.FluidVariant;
import net.fabricmc.fabric.api.transfer.v1.item.ItemStorage;
import net.fabricmc.fabric.api.transfer.v1.item.ItemVariant;
import net.fabricmc.fabric.api.transfer.v1.storage.Storage;
import net.fabricmc.loader.api.FabricLoader;
import net.fabricmc.fabric.api.object.builder.v1.block.entity.FabricBlockEntityTypeBuilder;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.Registry;
import net.minecraft.network.RegistryFriendlyByteBuf;
import net.minecraft.network.chat.Component;
import net.minecraft.network.codec.StreamCodec;
import net.minecraft.network.protocol.common.custom.CustomPacketPayload;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.server.packs.PackType;
import net.minecraft.server.packs.resources.PreparableReloadListener;
import net.minecraft.server.packs.resources.ResourceManager;
import net.minecraft.util.profiling.ProfilerFiller;
import net.minecraft.world.MenuProvider;
import net.minecraft.world.entity.player.Inventory;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.inventory.AbstractContainerMenu;
import net.minecraft.world.inventory.MenuType;
import net.minecraft.world.item.CreativeModeTab;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.entity.BlockEntityType;
import net.minecraft.world.level.block.state.BlockState;

import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.Executor;
import java.util.function.BiConsumer;
import java.util.function.BiFunction;
import java.util.function.Consumer;
import java.util.function.Supplier;

public final class ComputeFabric implements ModInitializer, Platform {
    /** A clientbound payload and its handler, registered by the client entrypoint. */
    record Clientbound<P extends CustomPacketPayload>(CustomPacketPayload.Type<P> type, Consumer<P> handler) {
    }

    static final List<Clientbound<?>> CLIENTBOUND = new ArrayList<>();
    /** Whether a mod brought Team Reborn Energy, through which energy storage is read. */
    private static final boolean TEAM_REBORN_ENERGY = FabricLoader.getInstance().isModLoaded("team_reborn_energy");

    @Override
    public void onInitialize() {
        ComputeCommon.init(this);
        if (ComputeCommon.smokeTest() && TEAM_REBORN_ENERGY) TeamRebornEnergy.registerTestStorage();
        ServerLifecycleEvents.SERVER_STARTING.register(ComputeCommon::onServerStarting);
        CommandRegistrationCallback.EVENT.register((dispatcher, registries, selection) ->
            ComputeCommon.registerCommands(dispatcher));
        ServerLifecycleEvents.SERVER_STARTED.register(ComputeCommon::onServerStarted);
        ServerLifecycleEvents.SERVER_STOPPING.register(ComputeCommon::onServerStopping);
        ServerTickEvents.END_SERVER_TICK.register(ComputeCommon::onServerTick);
        ServerChunkEvents.CHUNK_LOAD.register((level, chunk) -> ComputeCommon.onChunkLoad(level, chunk.getPos()));
        ServerChunkEvents.CHUNK_UNLOAD.register((level, chunk) -> ComputeCommon.onChunkUnload(level, chunk.getPos()));
        PlayerBlockBreakEvents.BEFORE.register((level, player, pos, state, be) ->
            ComputeCommon.beforeBlockBreak(level, player, pos, state));
        ServerEntityEvents.ENTITY_LOAD.register((entity, level) -> ComputeCommon.onEntityChanged(level, entity));
        ServerEntityEvents.ENTITY_UNLOAD.register((entity, level) -> ComputeCommon.onEntityChanged(level, entity));
    }

    @Override
    public String loaderName() {
        return "Fabric";
    }

    @Override
    public Path gameDir() {
        return FabricLoader.getInstance().getGameDir();
    }

    @Override
    public String modVersion() {
        return FabricLoader.getInstance().getModContainer(Compute.MOD_ID)
            .map(c -> c.getMetadata().getVersion().getFriendlyString()).orElse("unknown");
    }

    @Override
    public Path configDir() {
        return FabricLoader.getInstance().getConfigDir();
    }

    @Override
    public void serverReloadListener(String name, PreparableReloadListener listener) {
        ResourceLocation id = ResourceLocation.fromNamespaceAndPath(Compute.MOD_ID, name);
        ResourceManagerHelper.get(PackType.SERVER_DATA).registerReloadListener(new IdentifiableResourceReloadListener() {
            @Override
            public ResourceLocation getFabricId() {
                return id;
            }

            @Override
            public CompletableFuture<Void> reload(PreparationBarrier barrier, ResourceManager manager,
                                                  ProfilerFiller prepareProfiler, ProfilerFiller applyProfiler,
                                                  Executor background, Executor game) {
                return listener.reload(barrier, manager, prepareProfiler, applyProfiler, background, game);
            }
        });
    }

    @Override
    public void onPlayerJoin(Consumer<ServerPlayer> handler) {
        ServerPlayConnectionEvents.JOIN.register((listener, sender, server) -> handler.accept(listener.player));
    }


    @Override
    public <T> Supplier<T> register(Registry<? super T> registry, String name, Supplier<? extends T> factory) {
        T value = Registry.register(registry, ResourceLocation.fromNamespaceAndPath(Compute.MOD_ID, name), factory.get());
        return () -> value;
    }

    @Override
    public <M extends AbstractContainerMenu, D> MenuType<M> menuType(MenuFactory<M, D> factory,
                                                                      StreamCodec<? super RegistryFriendlyByteBuf, D> codec) {
        return new ExtendedScreenHandlerType<>(factory::create, codec);
    }

    @Override
    public <D> void openMenu(ServerPlayer player, MenuProvider provider, D data,
                             StreamCodec<? super RegistryFriendlyByteBuf, D> codec) {
        player.openMenu(new ExtendedScreenHandlerFactory<D>() {
            @Override
            public D getScreenOpeningData(ServerPlayer p) {
                return data;
            }

            @Override
            public Component getDisplayName() {
                return provider.getDisplayName();
            }

            @Override
            public AbstractContainerMenu createMenu(int id, Inventory inventory, Player p) {
                return provider.createMenu(id, inventory, p);
            }
        });
    }

    @Override
    @SuppressWarnings("deprecation")
    public <T extends BlockEntity> BlockEntityType<T> blockEntityType(BiFunction<BlockPos, BlockState, T> factory,
                                                                      Block... blocks) {
        return FabricBlockEntityTypeBuilder.create(factory::apply, blocks).build();
    }

    @Override
    public CreativeModeTab.Builder creativeTab() {
        return FabricItemGroup.builder();
    }

    @Override
    public ItemAccess items(ServerLevel level, BlockPos pos, Direction side) {
        Storage<ItemVariant> storage = ItemStorage.SIDED.find(level, pos, side);
        return storage == null ? null : new StorageItemAccess(storage);
    }

    @Override
    public int burnTime(ItemStack stack) {
        Integer ticks = FuelRegistry.INSTANCE.get(stack.getItem());
        return ticks == null ? 0 : ticks;
    }

    @Override
    public float compostChance(ItemStack stack) {
        Float chance = CompostingChanceRegistry.INSTANCE.get(stack.getItem());
        return chance == null ? 0 : chance;
    }

    @Override
    public Energy energy(ServerLevel level, BlockPos pos, Direction side) {
        return TEAM_REBORN_ENERGY ? TeamRebornEnergy.find(level, pos, side) : null;
    }

    @Override
    public FluidAccess fluids(ServerLevel level, BlockPos pos, Direction side) {
        Storage<FluidVariant> storage = FluidStorage.SIDED.find(level, pos, side);
        return storage == null ? null : new StorageFluidAccess(storage);
    }

    @Override
    public <P extends CustomPacketPayload> void serverbound(CustomPacketPayload.Type<P> type,
                                                            StreamCodec<? super RegistryFriendlyByteBuf, P> codec,
                                                            BiConsumer<P, ServerPlayer> handler) {
        PayloadTypeRegistry.playC2S().register(type, codec);
        ServerPlayNetworking.registerGlobalReceiver(type, (payload, context) -> handler.accept(payload, context.player()));
    }

    @Override
    public <P extends CustomPacketPayload> void clientbound(CustomPacketPayload.Type<P> type,
                                                            StreamCodec<? super RegistryFriendlyByteBuf, P> codec,
                                                            Consumer<P> handler) {
        PayloadTypeRegistry.playS2C().register(type, codec);
        CLIENTBOUND.add(new Clientbound<>(type, handler));
    }
}
