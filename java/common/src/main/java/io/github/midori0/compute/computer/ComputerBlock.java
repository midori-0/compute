package io.github.midori0.compute.computer;

import com.mojang.serialization.MapCodec;
import io.github.midori0.compute.ComputeCommon;
import io.github.midori0.compute.ComputeContent;
import io.github.midori0.compute.parts.ComputerSpecs;
import io.github.midori0.compute.parts.PartsMenu;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.network.chat.Component;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.InteractionResult;
import net.minecraft.world.ItemInteractionResult;
import net.minecraft.world.entity.item.ItemEntity;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.context.BlockPlaceContext;
import net.minecraft.world.level.BlockGetter;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.block.BaseEntityBlock;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.HorizontalDirectionalBlock;
import net.minecraft.world.level.block.RenderShape;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.state.StateDefinition;
import net.minecraft.world.level.block.state.properties.DirectionProperty;
import net.minecraft.world.phys.BlockHitResult;

/**
 * The computer block. Every computer is this one block; its parts set its
 * specs. Using it turns it on and opens its screen. Using a Screwdriver on it opens its
 * parts, while it is off.
 */
public final class ComputerBlock extends BaseEntityBlock {
    public static final DirectionProperty FACING = HorizontalDirectionalBlock.FACING;
    public static final MapCodec<ComputerBlock> CODEC = simpleCodec(ComputerBlock::new);

    public ComputerBlock(Properties properties) {
        super(properties);
        registerDefaultState(stateDefinition.any().setValue(FACING, Direction.NORTH));
    }

    @Override
    protected MapCodec<ComputerBlock> codec() {
        return CODEC;
    }

    @Override
    protected void createBlockStateDefinition(StateDefinition.Builder<Block, BlockState> builder) {
        builder.add(FACING);
    }

    @Override
    public BlockState getStateForPlacement(BlockPlaceContext context) {
        return defaultBlockState().setValue(FACING, context.getHorizontalDirection().getOpposite());
    }

    @Override
    protected RenderShape getRenderShape(BlockState state) {
        return RenderShape.MODEL;
    }

    /** Programs send redstone out of the computer's sides. */
    @Override
    protected boolean isSignalSource(BlockState state) {
        return true;
    }

    /** {@code direction} points from the block reading the signal toward the computer. */
    @Override
    protected int getSignal(BlockState state, BlockGetter level, BlockPos pos, Direction direction) {
        return level.getBlockEntity(pos) instanceof ComputerBlockEntity be ? be.redstone().output(direction.getOpposite()) : 0;
    }

    @Override
    protected void neighborChanged(BlockState state, Level level, BlockPos pos, Block block, BlockPos fromPos,
                                   boolean movedByPiston) {
        super.neighborChanged(state, level, pos, block, fromPos, movedByPiston);
        if (level instanceof ServerLevel && level.getBlockEntity(pos) instanceof ComputerBlockEntity be) be.inputsChanged();
    }

    @Override
    public BlockEntity newBlockEntity(BlockPos pos, BlockState state) {
        return new ComputerBlockEntity(pos, state);
    }

    @Override
    protected void onRemove(BlockState state, Level level, BlockPos pos, BlockState newState, boolean movedByPiston) {
        if (!state.is(newState.getBlock()) && level instanceof ServerLevel serverLevel
            && level.getBlockEntity(pos) instanceof ComputerBlockEntity be) {
            // Broken: the ID and the drive now travel with the dropped item, free to be placed elsewhere.
            if (be.computerId() >= 0) ComputerIds.release(serverLevel, pos, be.computerId());
            be.releaseDrive();
        }
        super.onRemove(state, level, pos, newState, movedByPiston);
    }

    /**
     * Breaking a computer in creative mode still drops it (with its ID, label and parts), so
     * its parts and files aren't lost.
     */
    @Override
    public BlockState playerWillDestroy(Level level, BlockPos pos, BlockState state, Player player) {
        if (!level.isClientSide && player.isCreative() && level.getBlockEntity(pos) instanceof ComputerBlockEntity be) {
            ItemStack stack = new ItemStack(this);
            stack.applyComponents(be.collectComponents());
            ItemEntity item = new ItemEntity(level, pos.getX() + 0.5, pos.getY() + 0.5, pos.getZ() + 0.5, stack);
            item.setDefaultPickUpDelay();
            level.addFreshEntity(item);
        }
        return super.playerWillDestroy(level, pos, state, player);
    }

    /** A Screwdriver opens the computer's parts, but only while it is off. */
    @Override
    protected ItemInteractionResult useItemOn(ItemStack stack, BlockState state, Level level, BlockPos pos,
                                              Player player, InteractionHand hand, BlockHitResult hit) {
        if (!stack.is(ComputeContent.SCREWDRIVER.get())) return super.useItemOn(stack, state, level, pos, player, hand, hit);
        if (level.isClientSide) return ItemInteractionResult.SUCCESS;
        if (level.getBlockEntity(pos) instanceof ComputerBlockEntity computer && player instanceof ServerPlayer serverPlayer) {
            if (computer.isOn()) {
                serverPlayer.displayClientMessage(Component.translatable("message.compute.turn_off_first"), true);
            } else {
                PartsMenu.open(serverPlayer, computer);
            }
        }
        return ItemInteractionResult.CONSUME;
    }

    @Override
    protected InteractionResult useWithoutItem(BlockState state, Level level, BlockPos pos, Player player,
                                               BlockHitResult hit) {
        if (level.isClientSide) return InteractionResult.SUCCESS;
        if (level.getBlockEntity(pos) instanceof ComputerBlockEntity computer
            && player instanceof ServerPlayer serverPlayer) {
            ServerComputers computers = ComputeCommon.computers();
            if (computers != null) {
                ComputerSpecs.Check check = computer.turnOn();
                if (check.complete()) computers.open(serverPlayer, computer);
                // Missing a part: the screen says which, and the computer stays off.
                else computers.openMissing(serverPlayer, computer, check.missing());
            }
        }
        return InteractionResult.CONSUME;
    }
}
