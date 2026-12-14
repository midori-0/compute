package io.github.midori0.compute.cable;

import io.github.midori0.compute.ComputeContent;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.HolderLookup;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.nbt.ListTag;
import net.minecraft.nbt.Tag;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.TickTask;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.state.BlockState;

import java.util.EnumMap;
import java.util.List;
import java.util.Map;

/**
 * A cable block's connectors and their settings (on or off, and the device's name), and
 * whether the block holds a cable or only connectors. It registers the cable with its
 * level's {@link LevelCables} while it is loaded.
 */
public final class CableBlockEntity extends BlockEntity {
    private boolean hasCable = true;
    private final Map<Direction, Connector> connectors = new EnumMap<>(Direction.class);

    public CableBlockEntity(BlockPos pos, BlockState state) {
        super(ComputeContent.CABLE_BLOCK_ENTITY.get(), pos, state);
    }

    /** Whether the block holds a cable (and drops one), not only connectors. */
    public boolean hasCable() {
        return hasCable;
    }

    void setHasCable(boolean hasCable) {
        this.hasCable = hasCable;
        setChanged();
        if (level != null) showCable(level);
    }

    /** Puts whether the block holds a cable in its block state, which its model and shape follow. */
    private void showCable(Level level) {
        BlockState state = level.getBlockState(worldPosition);
        if (state.getBlock() instanceof CableBlock && state.getValue(CableBlock.CABLE) != hasCable) {
            level.setBlock(worldPosition, state.setValue(CableBlock.CABLE, hasCable), Block.UPDATE_ALL);
        }
    }

    public Connector connector(Direction face) {
        return connectors.get(face);
    }

    public List<Connector> connectors() {
        return List.copyOf(connectors.values());
    }

    void addConnector(Direction face) {
        Connector c = new Connector(worldPosition.asLong(), face);
        connectors.put(face, c);
        setChanged();
        if (level instanceof ServerLevel serverLevel) LevelCables.of(serverLevel).connectorAdded(this, c);
    }

    void removeConnector(Direction face) {
        Connector c = connectors.remove(face);
        if (c == null) return;
        setChanged();
        if (level instanceof ServerLevel serverLevel) LevelCables.of(serverLevel).connectorRemoved(this, c);
    }

    /** A connector was turned on or off. */
    void connectorChanged(Connector c) {
        setChanged();
        if (level instanceof ServerLevel serverLevel) LevelCables.of(serverLevel).lookAgain(c);
    }

    @Override
    public void clearRemoved() {
        super.clearRemoved();
        if (!(level instanceof ServerLevel serverLevel)) return;
        LevelCables.of(serverLevel).loaded(this);
        // A block saved before its state said whether it holds a cable says so now: in a task,
        // as the chunk may still be loading, and changing a block would wait for it.
        if (getBlockState().getValue(CableBlock.CABLE) != hasCable) {
            MinecraftServer server = serverLevel.getServer();
            server.tell(new TickTask(server.getTickCount(), () -> {
                if (!isRemoved()) showCable(serverLevel);
            }));
        }
    }

    @Override
    public void setRemoved() {
        super.setRemoved();
        if (level instanceof ServerLevel serverLevel) LevelCables.of(serverLevel).removed(this);
    }

    @Override
    protected void loadAdditional(CompoundTag tag, HolderLookup.Provider registries) {
        super.loadAdditional(tag, registries);
        hasCable = !tag.contains("Cable") || tag.getBoolean("Cable");
        connectors.clear();
        ListTag list = tag.getList("Connectors", Tag.TAG_COMPOUND);
        for (int i = 0; i < list.size(); i++) {
            CompoundTag t = list.getCompound(i);
            Direction face = Direction.byName(t.getString("Face"));
            if (face == null) continue;
            Connector c = new Connector(worldPosition.asLong(), face);
            c.enabled = !t.contains("On") || t.getBoolean("On");
            c.name = t.contains("Name") ? t.getString("Name") : null;
            c.customName = t.getBoolean("Custom");
            connectors.put(face, c);
        }
    }

    @Override
    protected void saveAdditional(CompoundTag tag, HolderLookup.Provider registries) {
        super.saveAdditional(tag, registries);
        tag.putBoolean("Cable", hasCable);
        ListTag list = new ListTag();
        for (Connector c : connectors.values()) {
            CompoundTag t = new CompoundTag();
            t.putString("Face", c.face.getSerializedName());
            t.putBoolean("On", c.enabled);
            if (c.name != null) t.putString("Name", c.name);
            if (c.customName) t.putBoolean("Custom", true);
            list.add(t);
        }
        tag.put("Connectors", list);
    }
}
