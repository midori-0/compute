package io.github.midori0.compute.monitor;

import io.github.midori0.compute.ComputeCommon;
import io.github.midori0.compute.ComputeContent;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.FrontAndTop;
import net.minecraft.core.HolderLookup;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.network.protocol.Packet;
import net.minecraft.network.protocol.game.ClientGamePacketListener;
import net.minecraft.network.protocol.game.ClientboundBlockEntityDataPacket;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.state.BlockState;

/**
 * A monitor's place in its wall: its column from the left and row from the top of the
 * picture, and the wall's size in blocks. Saved with the world, so walls keep
 * their shape, and sent to players, whose game draws a wall's picture on its top left
 * block (the wall's origin).
 */
public final class MonitorBlockEntity extends BlockEntity {
    private int col, row;
    private int width = 1, height = 1;
    /**
     * On players' games, the ID the server gave the wall this origin starts, which names its
     * picture; 0 for other blocks, and until the server says.
     */
    private int clientWall;

    public MonitorBlockEntity(BlockPos pos, BlockState state) {
        super(ComputeContent.MONITOR_BLOCK_ENTITY.get(), pos, state);
    }

    public int col() {
        return col;
    }

    public int row() {
        return row;
    }

    public int width() {
        return width;
    }

    public int height() {
        return height;
    }

    public boolean isOrigin() {
        return col == 0 && row == 0;
    }

    /** The way its screen faces, and the way the top of its picture points. */
    public FrontAndTop orientation() {
        return getBlockState().getValue(MonitorBlock.ORIENTATION);
    }

    /** The way its screen faces. */
    public Direction front() {
        return orientation().front();
    }

    /** The wall's top left block. */
    public BlockPos origin() {
        return MonitorBlock.offset(getBlockPos(), orientation(), -col, -row);
    }

    /** On players' games: the wall's ID, if this is its origin and the server has said. */
    public int clientWall() {
        return clientWall;
    }

    /** Makes this block part of a wall; the server sends the change to players. */
    void setWall(int col, int row, int width, int height) {
        this.col = col;
        this.row = row;
        this.width = width;
        this.height = height;
        setChanged();
        if (level != null) level.sendBlockUpdated(worldPosition, getBlockState(), getBlockState(), 3);
    }

    @Override
    protected void loadAdditional(CompoundTag tag, HolderLookup.Provider registries) {
        super.loadAdditional(tag, registries);
        int[] wall = tag.getIntArray("Wall");
        if (wall.length == 4 && wall[0] >= 0 && wall[1] >= 0 && wall[0] < wall[2] && wall[1] < wall[3]) {
            col = wall[0];
            row = wall[1];
            width = wall[2];
            height = wall[3];
        }
        clientWall = tag.getInt("Id");
    }

    @Override
    protected void saveAdditional(CompoundTag tag, HolderLookup.Provider registries) {
        super.saveAdditional(tag, registries);
        tag.putIntArray("Wall", new int[]{col, row, width, height});
    }

    @Override
    public CompoundTag getUpdateTag(HolderLookup.Provider registries) {
        CompoundTag tag = new CompoundTag();
        tag.putIntArray("Wall", new int[]{col, row, width, height});
        ServerMonitors monitors = ComputeCommon.monitors();
        if (isOrigin() && monitors != null && level instanceof ServerLevel serverLevel) {
            tag.putInt("Id", monitors.wall(serverLevel, this).id());
        }
        return tag;
    }

    @Override
    public Packet<ClientGamePacketListener> getUpdatePacket() {
        return ClientboundBlockEntityDataPacket.create(this);
    }
}
