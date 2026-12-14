package io.github.midori0.compute.redstone;

import io.github.midori0.compute.ComputeContent;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.state.BlockState;

/**
 * A placed Redstone Interface: what each side sends out, which only programs set. Nothing
 * is saved: outputs go back to 0 when the last computer on its network stops, and so
 * also across a restart, when every program starts again.
 */
public final class RedstoneInterfaceBlockEntity extends BlockEntity {
    private final RedstonePorts redstone = new RedstonePorts();
    /** Whether its inputs have been read, so the first reading isn't taken for a change. */
    private boolean inputsKnown;

    public RedstoneInterfaceBlockEntity(BlockPos pos, BlockState state) {
        super(ComputeContent.REDSTONE_INTERFACE_BLOCK_ENTITY.get(), pos, state);
    }

    public RedstonePorts redstone() {
        return redstone;
    }

    /** The way its front faces. */
    public Direction facing() {
        return getBlockState().getValue(RedstoneInterfaceBlock.FACING);
    }

    /** Sends {@code level} out of {@code side}. Server thread only. */
    public void setOutput(Side side, int level) {
        if (redstone.setOutput(side.direction(facing()), level)) update();
    }

    /** Turns every output off. Server thread only. */
    public void clearOutputs() {
        if (redstone.clear()) update();
    }

    private void update() {
        if (level != null) level.updateNeighborsAt(worldPosition, getBlockState().getBlock());
    }

    /**
     * Takes its inputs as they are, without telling anyone: a connector has just attached it,
     * at the end of a tick, when its neighbours can be read. Later changes are then events.
     */
    public void primeInputs(ServerLevel level) {
        if (inputsKnown) return;
        redstone.refreshInputs(level, worldPosition);
        inputsKnown = true;
    }

    /** A neighbour changed: tells the programs on its networks about every side whose input changed. */
    void inputsChanged(ServerLevel level) {
        if (!inputsKnown) {
            primeInputs(level);
            return;
        }
        for (Direction d : redstone.refreshInputs(level, worldPosition)) {
            RedstoneInterfaces.inputChanged(level, worldPosition, Side.of(d, facing()), redstone.lastInput(d));
        }
    }
}
