package io.github.midori0.compute.neoforge;

import io.github.midori0.compute.Compute;
import io.github.midori0.compute.ComputeCommon;
import io.github.midori0.compute.ComputeContent;
import io.github.midori0.compute.device.Energy;
import io.github.midori0.compute.device.FluidAccess;
import io.github.midori0.compute.device.ItemAccess;
import io.github.midori0.compute.platform.Platform;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.Registry;
import net.minecraft.network.RegistryFriendlyByteBuf;
import net.minecraft.network.codec.StreamCodec;
import net.minecraft.network.protocol.common.custom.CustomPacketPayload;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.server.packs.resources.PreparableReloadListener;
import net.minecraft.world.MenuProvider;
import net.minecraft.world.inventory.AbstractContainerMenu;
import net.minecraft.world.inventory.MenuType;
import net.minecraft.world.item.CreativeModeTab;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.entity.BlockEntityType;
import net.minecraft.world.level.block.state.BlockState;
import net.neoforged.bus.api.IEventBus;
import net.neoforged.fml.ModList;
import net.neoforged.fml.common.Mod;
import net.neoforged.fml.loading.FMLPaths;
import net.neoforged.neoforge.capabilities.Capabilities;
import net.neoforged.neoforge.capabilities.RegisterCapabilitiesEvent;
import net.neoforged.neoforge.common.NeoForge;
import net.neoforged.neoforge.common.extensions.IMenuTypeExtension;
import net.neoforged.neoforge.energy.EnergyStorage;
import net.neoforged.neoforge.energy.IEnergyStorage;
import net.neoforged.neoforge.event.AddReloadListenerEvent;
import net.neoforged.neoforge.event.RegisterCommandsEvent;
import net.neoforged.neoforge.event.entity.EntityJoinLevelEvent;
import net.neoforged.neoforge.event.entity.EntityLeaveLevelEvent;
import net.neoforged.neoforge.event.entity.player.PlayerEvent;
import net.minecraft.world.level.Level;
import net.neoforged.neoforge.event.level.BlockEvent;
import net.neoforged.neoforge.event.level.ChunkEvent;
import net.neoforged.neoforge.event.server.ServerAboutToStartEvent;
import net.neoforged.neoforge.event.server.ServerStartedEvent;
import net.neoforged.neoforge.event.server.ServerStoppingEvent;
import net.neoforged.neoforge.event.tick.ServerTickEvent;
import net.neoforged.neoforge.fluids.capability.IFluidHandler;
import net.neoforged.neoforge.items.IItemHandler;
import net.neoforged.neoforge.items.wrapper.InvWrapper;
import net.neoforged.neoforge.items.wrapper.SidedInvWrapper;
import net.neoforged.neoforge.network.event.RegisterPayloadHandlersEvent;
import net.neoforged.neoforge.network.registration.PayloadRegistrar;
import net.neoforged.neoforge.registries.datamaps.builtin.Compostable;
import net.neoforged.neoforge.registries.datamaps.builtin.NeoForgeDataMaps;
import net.neoforged.neoforge.registries.DeferredRegister;

import java.nio.file.Path;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.function.BiConsumer;
import java.util.function.BiFunction;
import java.util.function.Consumer;
import java.util.function.Supplier;

@Mod(Compute.MOD_ID)
public final class ComputeNeoForge implements Platform {
    private final IEventBus modBus;
    private final Map<Registry<?>, DeferredRegister<?>> registers = new LinkedHashMap<>();
    /** Payload registrations, applied when NeoForge asks for them. */
    private final List<Consumer<PayloadRegistrar>> payloads = new ArrayList<>();

    public ComputeNeoForge(IEventBus modBus) {
        this.modBus = modBus;
        ComputeCommon.init(this);
        if (ComputeCommon.smokeTest()) {
            // The smoke test's storage on lodestones (see ComputeCommon.TEST_ENERGY_STORED).
            EnergyStorage storage = new EnergyStorage((int) ComputeCommon.TEST_ENERGY_CAPACITY, 100, 0,
                (int) ComputeCommon.TEST_ENERGY_STORED);
            modBus.addListener(RegisterCapabilitiesEvent.class, e -> e.registerBlock(Capabilities.EnergyStorage.BLOCK,
                (level, pos, state, be, side) -> storage, Blocks.LODESTONE));
        }
        // The disc drive is a container, which NeoForge's item capability doesn't cover by itself.
        modBus.addListener(RegisterCapabilitiesEvent.class, e -> e.registerBlockEntity(Capabilities.ItemHandler.BLOCK,
            ComputeContent.DISC_DRIVE_BLOCK_ENTITY.get(),
            (drive, side) -> side == null ? new InvWrapper(drive) : new SidedInvWrapper(drive, side)));
        modBus.addListener(RegisterPayloadHandlersEvent.class, e -> {
            PayloadRegistrar registrar = e.registrar("1");
            payloads.forEach(p -> p.accept(registrar));
        });
        // Before the worlds load, so computers in spawn chunks find the VM running.
        NeoForge.EVENT_BUS.addListener(ServerAboutToStartEvent.class, e -> ComputeCommon.onServerStarting(e.getServer()));
        NeoForge.EVENT_BUS.addListener(RegisterCommandsEvent.class, e -> ComputeCommon.registerCommands(e.getDispatcher()));
        NeoForge.EVENT_BUS.addListener(ServerStartedEvent.class, e -> ComputeCommon.onServerStarted(e.getServer()));
        NeoForge.EVENT_BUS.addListener(ServerStoppingEvent.class, e -> ComputeCommon.onServerStopping(e.getServer()));
        NeoForge.EVENT_BUS.addListener(ServerTickEvent.Post.class, e -> ComputeCommon.onServerTick(e.getServer()));
        NeoForge.EVENT_BUS.addListener(ChunkEvent.Load.class, e -> {
            if (e.getLevel() instanceof ServerLevel level) ComputeCommon.onChunkLoad(level, e.getChunk().getPos());
        });
        NeoForge.EVENT_BUS.addListener(ChunkEvent.Unload.class, e -> {
            if (e.getLevel() instanceof ServerLevel level) ComputeCommon.onChunkUnload(level, e.getChunk().getPos());
        });
        NeoForge.EVENT_BUS.addListener(EntityJoinLevelEvent.class, e -> {
            if (e.getLevel() instanceof ServerLevel level) ComputeCommon.onEntityChanged(level, e.getEntity());
        });
        NeoForge.EVENT_BUS.addListener(EntityLeaveLevelEvent.class, e -> {
            if (e.getLevel() instanceof ServerLevel level) ComputeCommon.onEntityChanged(level, e.getEntity());
        });
        NeoForge.EVENT_BUS.addListener(BlockEvent.BreakEvent.class, e -> {
            if (e.getLevel() instanceof Level level
                && !ComputeCommon.beforeBlockBreak(level, e.getPlayer(), e.getPos(), e.getState())) {
                e.setCanceled(true);
            }
        });
    }

    @Override
    public String loaderName() {
        return "NeoForge";
    }

    @Override
    public Path gameDir() {
        return FMLPaths.GAMEDIR.get();
    }

    @Override
    public String modVersion() {
        return ModList.get().getModContainerById(Compute.MOD_ID)
            .map(c -> c.getModInfo().getVersion().toString()).orElse("unknown");
    }

    @Override
    public Path configDir() {
        return FMLPaths.CONFIGDIR.get();
    }

    @Override
    public void serverReloadListener(String name, PreparableReloadListener listener) {
        NeoForge.EVENT_BUS.addListener(AddReloadListenerEvent.class, e -> e.addListener(listener));
    }

    @Override
    public void onPlayerJoin(Consumer<ServerPlayer> handler) {
        NeoForge.EVENT_BUS.addListener(PlayerEvent.PlayerLoggedInEvent.class, e -> {
            if (e.getEntity() instanceof ServerPlayer player) handler.accept(player);
        });
    }


    @Override
    @SuppressWarnings("unchecked")
    public <T> Supplier<T> register(Registry<? super T> registry, String name, Supplier<? extends T> factory) {
        DeferredRegister<Object> register = (DeferredRegister<Object>) registers.computeIfAbsent(registry, r -> {
            DeferredRegister<?> created = DeferredRegister.create((Registry<Object>) r, Compute.MOD_ID);
            created.register(modBus);
            return created;
        });
        return (Supplier<T>) register.register(name, factory);
    }

    @Override
    public <M extends AbstractContainerMenu, D> MenuType<M> menuType(MenuFactory<M, D> factory,
                                                                      StreamCodec<? super RegistryFriendlyByteBuf, D> codec) {
        return IMenuTypeExtension.create((id, inventory, buf) -> factory.create(id, inventory, codec.decode(buf)));
    }

    @Override
    public <D> void openMenu(ServerPlayer player, MenuProvider provider, D data,
                             StreamCodec<? super RegistryFriendlyByteBuf, D> codec) {
        player.openMenu(provider, buf -> codec.encode(buf, data));
    }

    @Override
    public <T extends BlockEntity> BlockEntityType<T> blockEntityType(BiFunction<BlockPos, BlockState, T> factory,
                                                                      Block... blocks) {
        return BlockEntityType.Builder.of(factory::apply, blocks).build(null);
    }

    @Override
    public CreativeModeTab.Builder creativeTab() {
        return CreativeModeTab.builder();
    }

    @Override
    public ItemAccess items(ServerLevel level, BlockPos pos, Direction side) {
        IItemHandler handler = level.getCapability(Capabilities.ItemHandler.BLOCK, pos, side);
        return handler == null ? null : new HandlerItemAccess(handler);
    }

    @Override
    public int burnTime(ItemStack stack) {
        return Math.max(0, stack.getBurnTime(null));
    }

    @Override
    public float compostChance(ItemStack stack) {
        Compostable compostable = stack.getItemHolder().getData(NeoForgeDataMaps.COMPOSTABLES);
        return compostable == null ? 0 : compostable.chance();
    }

    @Override
    public Energy energy(ServerLevel level, BlockPos pos, Direction side) {
        IEnergyStorage storage = level.getCapability(Capabilities.EnergyStorage.BLOCK, pos, side);
        return storage == null ? null : new Energy(storage.getEnergyStored(), storage.getMaxEnergyStored(),
            storage.canReceive(), storage.canExtract());
    }

    @Override
    public FluidAccess fluids(ServerLevel level, BlockPos pos, Direction side) {
        IFluidHandler handler = level.getCapability(Capabilities.FluidHandler.BLOCK, pos, side);
        return handler == null ? null : new HandlerFluidAccess(handler);
    }

    @Override
    public <P extends CustomPacketPayload> void serverbound(CustomPacketPayload.Type<P> type,
                                                            StreamCodec<? super RegistryFriendlyByteBuf, P> codec,
                                                            BiConsumer<P, ServerPlayer> handler) {
        payloads.add(r -> r.playToServer(type, codec, (payload, context) -> {
            if (context.player() instanceof ServerPlayer player) handler.accept(payload, player);
        }));
    }

    @Override
    public <P extends CustomPacketPayload> void clientbound(CustomPacketPayload.Type<P> type,
                                                            StreamCodec<? super RegistryFriendlyByteBuf, P> codec,
                                                            Consumer<P> handler) {
        payloads.add(r -> r.playToClient(type, codec, (payload, context) -> handler.accept(payload)));
    }
}
