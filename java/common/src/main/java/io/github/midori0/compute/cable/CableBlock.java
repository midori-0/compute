package io.github.midori0.compute.cable;

import com.mojang.serialization.MapCodec;
import io.github.midori0.compute.ComputeContent;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.network.chat.Component;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.sounds.SoundSource;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.InteractionResult;
import net.minecraft.world.ItemInteractionResult;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.context.BlockPlaceContext;
import net.minecraft.world.level.BlockGetter;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.LevelAccessor;
import net.minecraft.world.level.block.BaseEntityBlock;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.RenderShape;
import net.minecraft.world.level.block.SoundType;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.state.StateDefinition;
import net.minecraft.world.level.block.state.properties.BooleanProperty;
import net.minecraft.world.level.block.state.properties.EnumProperty;
import net.minecraft.world.level.storage.loot.LootParams;
import net.minecraft.world.level.storage.loot.parameters.LootContextParams;
import net.minecraft.world.phys.AABB;
import net.minecraft.world.phys.BlockHitResult;
import net.minecraft.world.phys.Vec3;
import net.minecraft.world.phys.shapes.CollisionContext;
import net.minecraft.world.phys.shapes.Shapes;
import net.minecraft.world.phys.shapes.VoxelShape;

import java.util.ArrayList;
import java.util.EnumMap;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

/**
 * A cable block: a thin cable joining the cables on all six sides, carrying up to six
 * connectors, each a plate facing the block it attaches.
 *
 * <p>The block state says what each face shows, so the model needs no renderer; the
 * {@link CableBlockEntity} holds the connectors' settings and whether the block has a cable
 * in it at all: a connector placed on its own makes a block that only drops the connector.
 */
public final class CableBlock extends BaseEntityBlock {
    public static final MapCodec<CableBlock> CODEC = simpleCodec(CableBlock::new);
    public static final Map<Direction, EnumProperty<CableSide>> SIDES = new EnumMap<>(Direction.class);
    /** Whether the block holds a cable, not only connectors (see {@link CableBlockEntity#hasCable}). */
    public static final BooleanProperty CABLE = BooleanProperty.create("cable");

    static {
        for (Direction d : Direction.values()) SIDES.put(d, EnumProperty.create(d.getSerializedName(), CableSide.class));
    }

    private static final VoxelShape CORE = Block.box(5, 5, 5, 11, 11, 11);
    private static final Map<Direction, VoxelShape> ARMS = new EnumMap<>(Direction.class);
    /** Each face's plate, in block coordinates (0 to 1). */
    private static final Map<Direction, AABB> PLATES = new EnumMap<>(Direction.class);

    static {
        ARMS.put(Direction.NORTH, Block.box(5, 5, 0, 11, 11, 5));
        ARMS.put(Direction.SOUTH, Block.box(5, 5, 11, 11, 11, 16));
        ARMS.put(Direction.WEST, Block.box(0, 5, 5, 5, 11, 11));
        ARMS.put(Direction.EAST, Block.box(11, 5, 5, 16, 11, 11));
        ARMS.put(Direction.DOWN, Block.box(5, 0, 5, 11, 5, 11));
        ARMS.put(Direction.UP, Block.box(5, 11, 5, 11, 16, 11));
        PLATES.put(Direction.NORTH, Block.box(3, 3, 0, 13, 13, 2).bounds());
        PLATES.put(Direction.SOUTH, Block.box(3, 3, 14, 13, 13, 16).bounds());
        PLATES.put(Direction.WEST, Block.box(0, 3, 3, 2, 13, 13).bounds());
        PLATES.put(Direction.EAST, Block.box(14, 3, 3, 16, 13, 13).bounds());
        PLATES.put(Direction.DOWN, Block.box(3, 0, 3, 13, 2, 13).bounds());
        PLATES.put(Direction.UP, Block.box(3, 14, 3, 13, 16, 13).bounds());
    }

    private final Map<BlockState, VoxelShape> shapes = new HashMap<>();

    public CableBlock(Properties properties) {
        super(properties);
        BlockState state = stateDefinition.any().setValue(CABLE, true);
        for (EnumProperty<CableSide> p : SIDES.values()) state = state.setValue(p, CableSide.NONE);
        registerDefaultState(state);
        for (BlockState s : stateDefinition.getPossibleStates()) shapes.put(s, makeShape(s));
    }

    /**
     * Whether the block shows a cable through its middle: it holds one, a cable joins it, or
     * two connectors are linked through it. A connector on its own is only its plate. The
     * block state model follows the same rule.
     */
    static boolean showsCore(BlockState state) {
        if (state.getValue(CABLE)) return true;
        int connectors = 0;
        for (Direction d : Direction.values()) {
            CableSide side = state.getValue(SIDES.get(d));
            if (side == CableSide.CABLE) return true;
            if (side.isConnector()) connectors++;
        }
        return connectors > 1;
    }

    private static VoxelShape makeShape(BlockState state) {
        boolean core = showsCore(state);
        VoxelShape shape = core ? CORE : Shapes.empty();
        for (Direction d : Direction.values()) {
            CableSide side = state.getValue(SIDES.get(d));
            // A connector's plate joins the core with a short piece of cable.
            if (side == CableSide.CABLE || side.isConnector() && core) shape = Shapes.or(shape, ARMS.get(d));
            if (side.isConnector()) shape = Shapes.or(shape, Shapes.create(PLATES.get(d)));
        }
        return shape.optimize();
    }

    @Override
    protected MapCodec<CableBlock> codec() {
        return CODEC;
    }

    @Override
    protected void createBlockStateDefinition(StateDefinition.Builder<Block, BlockState> builder) {
        SIDES.values().forEach(builder::add);
        builder.add(CABLE);
    }

    @Override
    protected RenderShape getRenderShape(BlockState state) {
        return RenderShape.MODEL;
    }

    @Override
    public BlockEntity newBlockEntity(BlockPos pos, BlockState state) {
        return new CableBlockEntity(pos, state);
    }

    @Override
    protected VoxelShape getShape(BlockState state, BlockGetter level, BlockPos pos, CollisionContext context) {
        return shapes.get(state);
    }

    /** {@code state} with arms toward the cables around {@code pos}, keeping its connectors. */
    public static BlockState withArms(BlockState state, BlockGetter level, BlockPos pos) {
        for (Direction d : Direction.values()) {
            if (state.getValue(SIDES.get(d)).isConnector()) continue;
            boolean cable = level.getBlockState(pos.relative(d)).getBlock() instanceof CableBlock;
            state = state.setValue(SIDES.get(d), cable ? CableSide.CABLE : CableSide.NONE);
        }
        return state;
    }

    @Override
    public BlockState getStateForPlacement(BlockPlaceContext context) {
        BlockPos pos = context.getClickedPos();
        if (context.getLevel() instanceof ServerLevel level
            && LevelCables.of(level).networks().cablesIfAdded(pos.asLong()) > CableNetworks.MAX_CABLES) {
            if (context.getPlayer() != null) networkFull(context.getPlayer());
            return null;
        }
        return withArms(defaultBlockState(), context.getLevel(), pos);
    }

    static void networkFull(Player player) {
        player.displayClientMessage(Component.translatable("message.compute.network_full", CableNetworks.MAX_CABLES), true);
    }

    @Override
    protected BlockState updateShape(BlockState state, Direction direction, BlockState neighbor, LevelAccessor level,
                                     BlockPos pos, BlockPos neighborPos) {
        EnumProperty<CableSide> side = SIDES.get(direction);
        if (state.getValue(side).isConnector()) return state;
        return state.setValue(side, neighbor.getBlock() instanceof CableBlock ? CableSide.CABLE : CableSide.NONE);
    }

    @Override
    protected void neighborChanged(BlockState state, Level level, BlockPos pos, Block block, BlockPos fromPos,
                                   boolean movedByPiston) {
        super.neighborChanged(state, level, pos, block, fromPos, movedByPiston);
        if (level instanceof ServerLevel serverLevel) LevelCables.of(serverLevel).neighborChanged(pos, fromPos);
    }

    // ---- connectors: finding, toggling, removing ----

    /** The face whose plate contains {@code hit} (a point in the world), or null. */
    public static Direction plateAt(BlockState state, BlockPos pos, Vec3 hit) {
        Vec3 local = hit.subtract(pos.getX(), pos.getY(), pos.getZ());
        for (Direction d : Direction.values()) {
            if (state.getValue(SIDES.get(d)).isConnector() && PLATES.get(d).inflate(1.0e-4).contains(local)) return d;
        }
        return null;
    }

    /** The face whose plate {@code player} is looking at, or null if not at a plate. */
    public Direction plateAimedAt(BlockState state, BlockPos pos, Player player) {
        Vec3 eye = player.getEyePosition();
        Vec3 end = eye.add(player.getViewVector(1).scale(player.blockInteractionRange() + 1));
        BlockHitResult hit = shapes.get(state).clip(eye, end, pos);
        return hit == null ? null : plateAt(state, pos, hit.getLocation());
    }

    @Override
    protected ItemInteractionResult useItemOn(ItemStack stack, BlockState state, Level level, BlockPos pos,
                                              Player player, InteractionHand hand, BlockHitResult hit) {
        if (stack.isEmpty()) return ItemInteractionResult.PASS_TO_DEFAULT_BLOCK_INTERACTION;
        // A cable used on a block that only holds connectors puts a cable in it.
        if (stack.is(ComputeContent.CABLE_ITEM.get()) && level.getBlockEntity(pos) instanceof CableBlockEntity be
            && !be.hasCable()) {
            if (!level.isClientSide) {
                be.setHasCable(true);
                stack.consume(1, player);
                SoundType sound = state.getSoundType();
                level.playSound(null, pos, sound.getPlaceSound(), SoundSource.BLOCKS, sound.getVolume(), sound.getPitch());
            }
            return ItemInteractionResult.sidedSuccess(level.isClientSide);
        }
        // Anything else in hand is used as usual (connectors add a plate); only an empty
        // hand toggles connectors.
        return ItemInteractionResult.SKIP_DEFAULT_BLOCK_INTERACTION;
    }

    @Override
    protected InteractionResult useWithoutItem(BlockState state, Level level, BlockPos pos, Player player,
                                               BlockHitResult hit) {
        Direction face = plateAt(state, pos, hit.getLocation());
        if (face == null) return InteractionResult.PASS;
        if (level.isClientSide) return InteractionResult.SUCCESS;
        if (!(level.getBlockEntity(pos) instanceof CableBlockEntity be) || !(player instanceof ServerPlayer serverPlayer)) {
            return InteractionResult.PASS;
        }
        Connector c = be.connector(face);
        if (c == null) return InteractionResult.PASS;
        if (player.isSecondaryUseActive()) {
            Renaming.open(serverPlayer, be, c);
        } else {
            toggle((ServerLevel) level, be, c, player);
        }
        return InteractionResult.CONSUME;
    }

    private static void toggle(ServerLevel level, CableBlockEntity be, Connector c, Player player) {
        if (!c.enabled && c.target == Connector.Target.COMPUTER
            && LevelCables.of(level).networks().cablesIfLinked(c.cable, c.targetPos()) > CableNetworks.MAX_CABLES) {
            networkFull(player);
            return;
        }
        c.enabled = !c.enabled;
        be.connectorChanged(c);
        String key = c.enabled ? "message.compute.connector.on" : "message.compute.connector.off";
        Component message = c.target == Connector.Target.DEVICE && c.name != null
            ? Component.translatable(key + "_named", c.name)
            : Component.translatable(key);
        player.displayClientMessage(message, true);
    }

    /**
     * Mining a cable block while aiming at one of its plates removes only that plate.
     * Returns whether the block should break as usual.
     */
    public boolean beforeBreak(ServerLevel level, BlockPos pos, BlockState state, Player player) {
        Direction face = plateAimedAt(state, pos, player);
        if (face == null || !(level.getBlockEntity(pos) instanceof CableBlockEntity be)) return true;
        // A plate on its own is the whole block.
        if (!be.hasCable() && be.connectors().size() == 1) return true;
        be.removeConnector(face);
        boolean cable = level.getBlockState(pos.relative(face)).getBlock() instanceof CableBlock;
        level.setBlock(pos, state.setValue(SIDES.get(face), cable ? CableSide.CABLE : CableSide.NONE), Block.UPDATE_ALL);
        if (!player.isCreative()) {
            popResourceFromFace(level, pos, face, new ItemStack(ComputeContent.CONNECTOR.get()));
        }
        SoundType sound = state.getSoundType();
        level.playSound(null, pos, sound.getBreakSound(), SoundSource.BLOCKS, sound.getVolume(), sound.getPitch());
        return false;
    }

    @Override
    protected List<ItemStack> getDrops(BlockState state, LootParams.Builder params) {
        List<ItemStack> drops = new ArrayList<>();
        BlockEntity be = params.getOptionalParameter(LootContextParams.BLOCK_ENTITY);
        boolean cable = !(be instanceof CableBlockEntity c) || c.hasCable();
        if (cable) drops.add(new ItemStack(ComputeContent.CABLE_ITEM.get()));
        int connectors = be instanceof CableBlockEntity c ? c.connectors().size() : 0;
        if (connectors > 0) drops.add(new ItemStack(ComputeContent.CONNECTOR.get(), connectors));
        return drops;
    }
}
