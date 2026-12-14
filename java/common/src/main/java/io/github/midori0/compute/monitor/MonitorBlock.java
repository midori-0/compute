package io.github.midori0.compute.monitor;

import com.mojang.serialization.MapCodec;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.FrontAndTop;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.InteractionResult;
import net.minecraft.world.ItemInteractionResult;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.context.BlockPlaceContext;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.block.BaseEntityBlock;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.RenderShape;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.state.StateDefinition;
import net.minecraft.world.level.block.state.properties.BlockStateProperties;
import net.minecraft.world.level.block.state.properties.BooleanProperty;
import net.minecraft.world.level.block.state.properties.EnumProperty;
import net.minecraft.world.phys.BlockHitResult;
import net.minecraft.world.phys.Vec3;

/**
 * A monitor: a screen that programs draw on, through a connector like any
 * device. Monitors side by side that face the same way join into walls, which are one
 * screen (see {@link MonitorWalls}). Right-clicking the screen touches it.
 *
 * <p>A monitor faces the player who places it: on a wall, on the floor or on the ceiling.
 * Its orientation is the way its screen faces and the way the top of its picture points,
 * which on the floor and the ceiling is a way across them. The four edge properties say
 * which sides of the picture are its wall's edge, where the bezel runs: a wall has one
 * bezel round the outside and none between its blocks.
 */
public final class MonitorBlock extends BaseEntityBlock {
    public static final EnumProperty<FrontAndTop> ORIENTATION = BlockStateProperties.ORIENTATION;
    public static final BooleanProperty TOP = BooleanProperty.create("top");
    public static final BooleanProperty BOTTOM = BooleanProperty.create("bottom");
    public static final BooleanProperty LEFT = BooleanProperty.create("left");
    public static final BooleanProperty RIGHT = BooleanProperty.create("right");
    public static final MapCodec<MonitorBlock> CODEC = simpleCodec(MonitorBlock::new);
    /** The bezel's width, in blocks: one texel. */
    public static final double BEZEL = 1 / 16.0;

    public MonitorBlock(Properties properties) {
        super(properties);
        registerDefaultState(stateDefinition.any().setValue(ORIENTATION, FrontAndTop.NORTH_UP)
            .setValue(TOP, true).setValue(BOTTOM, true).setValue(LEFT, true).setValue(RIGHT, true));
    }

    @Override
    protected MapCodec<MonitorBlock> codec() {
        return CODEC;
    }

    @Override
    protected void createBlockStateDefinition(StateDefinition.Builder<Block, BlockState> builder) {
        builder.add(ORIENTATION, TOP, BOTTOM, LEFT, RIGHT);
    }

    @Override
    public BlockState getStateForPlacement(BlockPlaceContext context) {
        Direction front = context.getNearestLookingDirection().getOpposite();
        Direction away = context.getHorizontalDirection();
        // The picture reads the right way up from where the player stands: on the floor its
        // top is the edge furthest from them, and on the ceiling, which they tilt their head
        // back to look at, the edge nearest them.
        Direction top = front == Direction.UP ? away : front == Direction.DOWN ? away.getOpposite() : Direction.UP;
        return defaultBlockState().setValue(ORIENTATION, FrontAndTop.fromFrontAndTop(front, top));
    }

    @Override
    protected RenderShape getRenderShape(BlockState state) {
        return RenderShape.MODEL;
    }

    @Override
    public BlockEntity newBlockEntity(BlockPos pos, BlockState state) {
        return new MonitorBlockEntity(pos, state);
    }

    /** The way right across the picture of a monitor with orientation {@code o}, as a player looking at it sees it. */
    public static Direction right(FrontAndTop o) {
        return switch (o.front()) {
            case UP -> o.top().getClockWise();
            case DOWN -> o.top().getCounterClockWise();
            default -> o.front().getCounterClockWise();
        };
    }

    /** The way down the picture of a monitor with orientation {@code o}. */
    public static Direction down(FrontAndTop o) {
        return o.top().getOpposite();
    }

    /** The block {@code cols} to the right of and {@code rows} below {@code pos}, as a player looking at the picture sees it. */
    public static BlockPos offset(BlockPos pos, FrontAndTop o, int cols, int rows) {
        return pos.relative(right(o), cols).relative(down(o), rows);
    }

    /** How far along {@code d} a point {@code local} within a block is, from 0 to 1. */
    private static double along(Vec3 local, Direction d) {
        double c = local.get(d.getAxis());
        return d.getAxisDirection() == Direction.AxisDirection.POSITIVE ? c : 1 - c;
    }

    // ---- placing and breaking ----

    @Override
    protected void onPlace(BlockState state, Level level, BlockPos pos, BlockState oldState, boolean movedByPiston) {
        super.onPlace(state, level, pos, oldState, movedByPiston);
        // A change of edges is the wall forming, not a monitor arriving.
        if (!oldState.is(this) && level instanceof ServerLevel serverLevel) MonitorWalls.of(serverLevel).placed(pos);
    }

    @Override
    protected void onRemove(BlockState state, Level level, BlockPos pos, BlockState newState, boolean movedByPiston) {
        if (!state.is(newState.getBlock()) && level instanceof ServerLevel serverLevel
            && level.getBlockEntity(pos) instanceof MonitorBlockEntity be) {
            MonitorWalls.of(serverLevel).broken(be);
        }
        super.onRemove(state, level, pos, newState, movedByPiston);
    }

    // ---- touch ----

    @Override
    protected ItemInteractionResult useItemOn(ItemStack stack, BlockState state, Level level, BlockPos pos, Player player,
                                              InteractionHand hand, BlockHitResult hit) {
        if (!touches(state, player, hit)) return ItemInteractionResult.PASS_TO_DEFAULT_BLOCK_INTERACTION;
        touch(level, pos, player, hit);
        return ItemInteractionResult.sidedSuccess(level.isClientSide);
    }

    @Override
    protected InteractionResult useWithoutItem(BlockState state, Level level, BlockPos pos, Player player, BlockHitResult hit) {
        if (!touches(state, player, hit)) return InteractionResult.PASS;
        touch(level, pos, player, hit);
        return InteractionResult.sidedSuccess(level.isClientSide);
    }

    /** Whether a click is a touch: on the screen, and not sneaking, which places blocks against it as usual. */
    private static boolean touches(BlockState state, Player player, BlockHitResult hit) {
        return !player.isSecondaryUseActive() && hit.getDirection() == state.getValue(ORIENTATION).front();
    }

    private static void touch(Level level, BlockPos pos, Player player, BlockHitResult hit) {
        if (!(level instanceof ServerLevel serverLevel) || !(player instanceof ServerPlayer serverPlayer)
            || !(level.getBlockEntity(pos) instanceof MonitorBlockEntity be)) {
            return;
        }
        FrontAndTop o = be.orientation();
        Vec3 local = hit.getLocation().subtract(Vec3.atLowerCornerOf(pos));
        double u = be.col() + along(local, right(o));
        double v = be.row() + along(local, down(o));
        MonitorWalls.of(serverLevel).touched(be, u, v, serverPlayer);
    }
}
