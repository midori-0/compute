package io.github.midori0.compute.cable;

import io.github.midori0.compute.ComputeContent;
import io.github.midori0.compute.computer.ComputerBlockEntity;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.sounds.SoundSource;
import net.minecraft.world.InteractionResult;
import net.minecraft.world.entity.decoration.ItemFrame;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.context.UseOnContext;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.SoundType;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.gameevent.GameEvent;
import net.minecraft.world.phys.AABB;

/**
 * A connector. Used on a block, it puts a plate facing that block on the cable block in
 * front of the face clicked, adding a block for it if there is no cable there; used on a
 * cable block, it puts the plate on the face clicked.
 */
public final class ConnectorItem extends Item {
    public ConnectorItem(Properties properties) {
        super(properties);
    }

    @Override
    public InteractionResult useOn(UseOnContext context) {
        Level level = context.getLevel();
        BlockPos clicked = context.getClickedPos();
        Direction face = context.getClickedFace();
        boolean onCable = level.getBlockState(clicked).getBlock() instanceof CableBlock;
        BlockPos cablePos = onCable ? clicked : clicked.relative(face);
        Direction plate = onCable ? face : face.getOpposite();
        BlockPos target = cablePos.relative(plate);

        BlockState targetState = level.getBlockState(target);
        if (targetState.getBlock() instanceof CableBlock) return InteractionResult.FAIL;
        // Empty space is worth a connector only where an item frame hangs in it.
        if (targetState.isAir() && !hasItemFrame(level, target)) return InteractionResult.FAIL;
        BlockState cableState = level.getBlockState(cablePos);
        boolean existing = cableState.getBlock() instanceof CableBlock;
        if (existing ? cableState.getValue(CableBlock.SIDES.get(plate)).isConnector() : !cableState.canBeReplaced()) {
            return InteractionResult.FAIL;
        }
        ItemStack stack = context.getItemInHand();
        Player player = context.getPlayer();
        if (player != null && !player.mayUseItemAt(cablePos, face, stack)) return InteractionResult.FAIL;
        if (!(level instanceof ServerLevel serverLevel)) return InteractionResult.SUCCESS;

        CableNetworks networks = LevelCables.of(serverLevel).networks();
        boolean computer = level.getBlockEntity(target) instanceof ComputerBlockEntity;
        int size;
        if (existing) {
            size = computer ? networks.cablesIfLinked(cablePos.asLong(), target.asLong()) : 0;
        } else {
            size = computer ? networks.cablesIfAdded(cablePos.asLong(), target.asLong())
                : networks.cablesIfAdded(cablePos.asLong());
        }
        if (size > CableNetworks.MAX_CABLES) {
            if (player != null) CableBlock.networkFull(player);
            return InteractionResult.FAIL;
        }

        // A connector placed on its own makes a block holding no cable.
        BlockState state = existing ? cableState
            : CableBlock.withArms(ComputeContent.CABLE.get().defaultBlockState(), level, cablePos)
                .setValue(CableBlock.CABLE, false);
        level.setBlock(cablePos, state.setValue(CableBlock.SIDES.get(plate), CableSide.CONNECTOR), Block.UPDATE_ALL);
        if (!(level.getBlockEntity(cablePos) instanceof CableBlockEntity be)) return InteractionResult.FAIL;
        if (!existing) be.setHasCable(false);
        be.addConnector(plate);

        SoundType sound = state.getSoundType();
        level.playSound(null, cablePos, sound.getPlaceSound(), SoundSource.BLOCKS, (sound.getVolume() + 1) / 2,
            sound.getPitch() * 0.8f);
        level.gameEvent(GameEvent.BLOCK_PLACE, cablePos, GameEvent.Context.of(player, state));
        stack.consume(1, player);
        return InteractionResult.CONSUME;
    }

    private static boolean hasItemFrame(Level level, BlockPos pos) {
        return !level.getEntitiesOfClass(ItemFrame.class, new AABB(pos), f -> f.isAlive() && f.getPos().equals(pos)).isEmpty();
    }
}
