package io.github.midori0.compute.platform;

import io.github.midori0.compute.device.Energy;
import io.github.midori0.compute.device.FluidAccess;
import io.github.midori0.compute.device.ItemAccess;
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
import net.minecraft.world.entity.player.Inventory;
import net.minecraft.world.inventory.AbstractContainerMenu;
import net.minecraft.world.inventory.MenuType;
import net.minecraft.world.item.CreativeModeTab;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.entity.BlockEntityType;
import net.minecraft.world.level.block.state.BlockState;

import java.nio.file.Path;
import java.util.function.BiConsumer;
import java.util.function.BiFunction;
import java.util.function.Consumer;
import java.util.function.Supplier;

/** The few things common code needs from the mod loader. Each loader module implements it. */
public interface Platform {
    /** The loader's name, for logs, such as {@code "Fabric"}. */
    String loaderName();

    /** The game or server directory. */
    Path gameDir();

    /** This mod's version, as the loader reports it. */
    String modVersion();

    /** The directory config files go in. */
    Path configDir();

    /**
     * Registers a listener that runs whenever the server loads its data packs: at start
     * and on {@code /reload}. Its preparation runs off the server thread.
     */
    void serverReloadListener(String name, PreparableReloadListener listener);

    /** Calls {@code handler} on the server thread when a player has joined. */
    void onPlayerJoin(Consumer<ServerPlayer> handler);


    /**
     * Registers {@code factory}'s object as {@code compute:<name>} in {@code registry}. The
     * returned supplier gives the object once registration has happened.
     */
    <T> Supplier<T> register(Registry<? super T> registry, String name, Supplier<? extends T> factory);

    /** Creates a menu type whose menus are opened with extra data sent to the client. */
    <M extends AbstractContainerMenu, D> MenuType<M> menuType(MenuFactory<M, D> factory,
                                                               StreamCodec<? super RegistryFriendlyByteBuf, D> codec);

    /** Opens a menu of a type made by {@link #menuType}, sending {@code data} to the client. */
    <D> void openMenu(ServerPlayer player, MenuProvider provider, D data,
                      StreamCodec<? super RegistryFriendlyByteBuf, D> codec);

    /** Creates a block entity type for {@code blocks}. */
    <T extends BlockEntity> BlockEntityType<T> blockEntityType(BiFunction<BlockPos, BlockState, T> factory, Block... blocks);

    /** A builder for a creative-menu tab. */
    CreativeModeTab.Builder creativeTab();

    /** Registers a payload the client sends; {@code handler} runs on the server thread. */
    <P extends CustomPacketPayload> void serverbound(CustomPacketPayload.Type<P> type,
                                                     StreamCodec<? super RegistryFriendlyByteBuf, P> codec,
                                                     BiConsumer<P, ServerPlayer> handler);

    /**
     * Registers a payload the server sends; {@code handler} runs on the client thread. The
     * handler must not refer to client-only classes directly, since this also runs on
     * dedicated servers.
     */
    <P extends CustomPacketPayload> void clientbound(CustomPacketPayload.Type<P> type,
                                                     StreamCodec<? super RegistryFriendlyByteBuf, P> codec,
                                                     Consumer<P> handler);

    /**
     * The items of the block at {@code pos}, seen from its face {@code side}, through the
     * loader's item capability; null if it has none. The loaders also cover blocks that
     * only implement vanilla {@code Container}, and show a double chest as one inventory.
     * Server thread only; {@code pos} must be loaded.
     */
    ItemAccess items(ServerLevel level, BlockPos pos, Direction side);

    /**
     * The tanks of the block at {@code pos}, seen from its face {@code side}, through the
     * loader's fluid capability; null if it has none. Both loaders cover cauldrons. Server
     * thread only; {@code pos} must be loaded.
     */
    FluidAccess fluids(ServerLevel level, BlockPos pos, Direction side);

    /**
     * The energy stored in the block at {@code pos}, seen from its face {@code side}, through
     * the loader's energy API (on Fabric, Team Reborn Energy's, when a mod brings it); null if
     * it has none. Server thread only; {@code pos} must be loaded.
     */
    Energy energy(ServerLevel level, BlockPos pos, Direction side);

    /** How many ticks {@code stack} burns as furnace fuel, or 0 if it isn't fuel. */
    int burnTime(ItemStack stack);

    /** The chance from 0 to 1 that {@code stack} raises a composter's level, or 0 if it doesn't compost. */
    float compostChance(ItemStack stack);

    /** Builds a menu on the client from the data sent when it was opened. */
    @FunctionalInterface
    interface MenuFactory<M extends AbstractContainerMenu, D> {
        M create(int containerId, Inventory inventory, D data);
    }
}
