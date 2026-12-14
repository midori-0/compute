package io.github.midori0.compute.computer;

import io.github.midori0.compute.Compute;
import io.github.midori0.compute.ComputeCommon;
import io.github.midori0.compute.ComputeContent;
import io.github.midori0.compute.disc.DiscData;
import io.github.midori0.compute.disc.DiscRegistry;
import io.github.midori0.compute.link.LinkCards;
import io.github.midori0.compute.parts.ComputerSpecs;
import io.github.midori0.compute.parts.DriveIds;
import io.github.midori0.compute.parts.GraphicsCardItem;
import io.github.midori0.compute.parts.HardDriveItem;
import io.github.midori0.compute.parts.MemoryItem;
import io.github.midori0.compute.parts.PartLevel;
import io.github.midori0.compute.parts.PartSlots;
import io.github.midori0.compute.parts.Parts;
import io.github.midori0.compute.redstone.RedstonePorts;
import io.github.midori0.compute.redstone.Side;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.GlobalPos;
import net.minecraft.core.HolderLookup;
import net.minecraft.core.NonNullList;
import net.minecraft.core.component.DataComponentMap;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.TickTask;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.Container;
import net.minecraft.world.ContainerHelper;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.component.ItemContainerContents;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.state.BlockState;

/**
 * A placed computer: its ID, label, parts and whether it is on. The ID, label and parts
 * travel with the item when the block is broken, so the computer keeps its specs, and its
 * hard drive its files.
 *
 * <p>A computer that was on starts again when its chunk loads, and stops when its chunk
 * unloads or the block is broken.
 */
public final class ComputerBlockEntity extends BlockEntity {
    /** Longest computer label, in Unicode characters (matches the VM). */
    public static final int MAX_LABEL = 32;
    /** Maximum UTF-16 code units for a {@link #MAX_LABEL}-character label. */
    public static final int MAX_LABEL_UTF16 = MAX_LABEL * 2;

    private int id = -1;
    private String label;
    private boolean on;
    /** Its parts, by slot ({@link Parts#HARD_DRIVE} and so on). */
    private final NonNullList<ItemStack> parts = NonNullList.withSize(Parts.SLOTS, ItemStack.EMPTY);
    private final Container partsContainer = new PartsContainer();
    /** Its sides' redstone, which only its program sets. Not saved: a program starts with every side off. */
    private final RedstonePorts redstone = new RedstonePorts();

    public ComputerBlockEntity(BlockPos pos, BlockState state) {
        super(ComputeContent.COMPUTER_BLOCK_ENTITY.get(), pos, state);
    }

    /** The computer's ID, or -1 if it has never been turned on. */
    public int computerId() {
        return id;
    }

    public String label() {
        return label;
    }

    public boolean isOn() {
        return on;
    }

    /** Its parts as a container, for the parts screen. Changes go through the computer. */
    public Container parts() {
        return partsContainer;
    }

    /** The ID of its hard drive, or -1 if it has none (or one never used). */
    public int driveId() {
        DiscData data = HardDriveItem.data(parts.get(Parts.HARD_DRIVE));
        return data == null ? -1 : data.id();
    }

    /** Its hard drive, or an empty stack. */
    public ItemStack drive() {
        return parts.get(Parts.HARD_DRIVE);
    }

    /** What its parts give it, or which are missing. */
    public ComputerSpecs.Check specs() {
        ItemStack drive = parts.get(Parts.HARD_DRIVE);
        ItemStack memory = parts.get(Parts.MEMORY);
        ItemStack graphics = parts.get(Parts.GRAPHICS_CARD);
        boolean hasDrive = drive.getItem() instanceof HardDriveItem && HardDriveItem.data(drive) != null;
        long driveCapacity = hasDrive
            ? (level instanceof ServerLevel ? HardDriveItem.serverCapacity(drive) : HardDriveItem.capacity(drive))
            : 0;
        return ComputerSpecs.of(hasDrive ? HardDriveItem.data(drive).id() : -1,
            driveCapacity,
            memory.getItem() instanceof MemoryItem ? PartLevel.of(memory) : 0,
            graphics.getItem() instanceof GraphicsCardItem ? PartLevel.of(graphics) : 0);
    }

    /**
     * Turns the computer on, giving it an ID first if it has none. A computer missing a part
     * stays off: the result says which. Server thread only.
     */
    public ComputerSpecs.Check turnOn() {
        ComputerSpecs.Check check = specs();
        if (!(level instanceof ServerLevel serverLevel) || !check.complete()) return check;
        if (id < 0) id = ComputerIds.issue(serverLevel, worldPosition);
        if (!on) {
            on = true;
            setChanged();
        }
        ServerComputers computers = ComputeCommon.computers();
        if (computers != null) computers.start(this);
        return check;
    }

    /** Records the VM's report that the program ended or started. Server thread only. */
    void setOn(boolean on) {
        if (this.on != on) {
            this.on = on;
            setChanged();
        }
        if (!on) clearRedstone();
    }

    public RedstonePorts redstone() {
        return redstone;
    }

    /** The way its front faces. */
    public Direction facing() {
        return getBlockState().getValue(ComputerBlock.FACING);
    }

    /** Sends {@code level} out of {@code side}. Server thread only. */
    public void setRedstoneOutput(Side side, int level) {
        if (redstone.setOutput(side.direction(facing()), level)) updateRedstone();
    }

    /**
     * Turns every side's output off, and takes the inputs as they are now, so a program
     * starting hears only later changes. Server thread only.
     */
    void resetRedstone() {
        clearRedstone();
        if (level != null) redstone.refreshInputs(level, worldPosition);
    }

    private void clearRedstone() {
        if (redstone.clear()) updateRedstone();
    }

    private void updateRedstone() {
        if (level != null) level.updateNeighborsAt(worldPosition, getBlockState().getBlock());
    }

    /** A neighbour changed: tells the program about every side whose input changed. Server thread only. */
    void inputsChanged() {
        if (level == null || id < 0) return;
        ServerComputers computers = ComputeCommon.computers();
        for (Direction d : redstone.refreshInputs(level, worldPosition)) {
            if (computers != null) {
                computers.redstoneChanged(this, Side.of(d, facing()), redstone.lastInput(d));
            }
        }
    }

    /** Records a label the program set. Server thread only. */
    void setLabel(String label) {
        this.label = clampLabel(label);
        setChanged();
    }

    static String clampLabel(String label) {
        if (label == null) return null;
        if (label.codePointCount(0, label.length()) <= MAX_LABEL) return label;
        return label.substring(0, label.offsetByCodePoints(0, MAX_LABEL));
    }

    /**
     * Drops an ID this computer may not have: one the world never issued, or one another
     * computer still has (see {@link ComputerIds#claim}). It gets a new ID when it is next
     * turned on.
     */
    private void claimId() {
        if (id >= 0 && level instanceof ServerLevel serverLevel && !ComputerIds.claim(serverLevel, worldPosition, id)) {
            Compute.LOGGER.warn("Computer at {} had ID {}, which belongs to another computer or was never issued;"
                + " it will get a new ID", worldPosition, id);
            id = -1;
            on = false;
            // Marked changed in a task: this runs as the chunk loads, and marking it changed
            // now would wait for that very chunk, which waits for this.
            MinecraftServer server = serverLevel.getServer();
            server.tell(new TickTask(server.getTickCount(), () -> {
                if (!isRemoved()) setChanged();
            }));
        }
    }

    /**
     * Checks its hard drive like any use of a drive (see {@link DriveIds}): a drive with no
     * ID gets one, and a stale copy becomes a new, blank drive.
     */
    private void claimDrive() {
        claimDrive(false);
    }

    private void claimDrive(boolean deferSetChanged) {
        ItemStack drive = parts.get(Parts.HARD_DRIVE);
        if (!(drive.getItem() instanceof HardDriveItem) || !(level instanceof ServerLevel serverLevel)) return;
        DiscData before = HardDriveItem.data(drive);
        DiscRegistry.Claim claim = DriveIds.claim(serverLevel.getServer(), before,
            GlobalPos.of(serverLevel.dimension(), worldPosition));
        if (claim.data().equals(before)) return;
        if (claim.fresh()) {
            Compute.LOGGER.warn("Computer at {} held a copy of hard drive {}; it is now drive {}, blank",
                worldPosition, before, claim.data().id());
        }
        drive.set(ComputeContent.HARD_DRIVE.get(), claim.data());
        if (deferSetChanged) {
            MinecraftServer server = serverLevel.getServer();
            server.tell(new TickTask(server.getTickCount(), () -> {
                if (!isRemoved()) setChanged();
            }));
        } else {
            setChanged();
        }
        recordDrive();
    }

    /** Lets the drive go: it is leaving this computer, in a player's hand or in the broken computer's item. */
    void releaseDrive() {
        int drive = driveId();
        if (drive >= 0 && level instanceof ServerLevel serverLevel) {
            DriveIds.release(serverLevel.getServer(), drive, GlobalPos.of(serverLevel.dimension(), worldPosition));
        }
    }

    /**
     * Tells the Link Card records which drive the computer has, so a card reaches its files
     * even when the computer isn't loaded.
     */
    private void recordDrive() {
        if (id >= 0 && level instanceof ServerLevel serverLevel) {
            LinkCards.driveChanged(serverLevel.getServer(), id, drive());
        }
    }

    /** Puts a part in a slot, or takes one out (with an empty stack). */
    private void setPart(int slot, ItemStack stack) {
        boolean driveSlot = slot == Parts.HARD_DRIVE;
        if (driveSlot && !ItemStack.isSameItemSameComponents(parts.get(slot), stack)) releaseDrive();
        parts.set(slot, stack);
        setChanged();
        if (driveSlot) {
            if (stack.isEmpty()) recordDrive();
            else claimDrive();
        }
    }

    @Override
    public void clearRemoved() {
        super.clearRemoved();
        claimId();
        if (level instanceof ServerLevel) {
            claimDrive(true);
            if (on && id >= 0 && specs().complete()) {
                ServerComputers computers = ComputeCommon.computers();
                if (computers != null) computers.start(this);
            }
        }
    }

    @Override
    public void setRemoved() {
        super.setRemoved();
        if (id >= 0 && level instanceof ServerLevel) {
            ServerComputers computers = ComputeCommon.computers();
            if (computers != null) computers.stop(id, worldPosition);
        }
    }

    @Override
    protected void loadAdditional(CompoundTag tag, HolderLookup.Provider registries) {
        super.loadAdditional(tag, registries);
        id = tag.contains("ComputerId") ? tag.getInt("ComputerId") : -1;
        label = tag.contains("Label") ? clampLabel(tag.getString("Label")) : null;
        on = tag.getBoolean("On");
        for (int i = 0; i < parts.size(); i++) parts.set(i, ItemStack.EMPTY);
        ContainerHelper.loadAllItems(tag, parts, registries);
    }

    @Override
    protected void saveAdditional(CompoundTag tag, HolderLookup.Provider registries) {
        super.saveAdditional(tag, registries);
        if (id >= 0) tag.putInt("ComputerId", id);
        if (label != null) tag.putString("Label", label);
        tag.putBoolean("On", on);
        ContainerHelper.saveAllItems(tag, parts, true, registries);
    }

    @Override
    protected void applyImplicitComponents(DataComponentInput input) {
        super.applyImplicitComponents(input);
        id = input.getOrDefault(ComputeContent.COMPUTER_ID.get(), -1);
        label = clampLabel(input.get(ComputeContent.COMPUTER_LABEL.get()));
        input.getOrDefault(ComputeContent.COMPUTER_PARTS.get(), ItemContainerContents.EMPTY).copyInto(parts);
        // The item can carry any ID: creative players can copy or edit it.
        claimId();
        claimDrive();
    }

    @Override
    protected void collectImplicitComponents(DataComponentMap.Builder builder) {
        super.collectImplicitComponents(builder);
        if (id >= 0) builder.set(ComputeContent.COMPUTER_ID.get(), id);
        if (label != null) builder.set(ComputeContent.COMPUTER_LABEL.get(), label);
        builder.set(ComputeContent.COMPUTER_PARTS.get(), ItemContainerContents.fromItems(parts));
    }

    @Override
    public void removeComponentsFromTag(CompoundTag tag) {
        super.removeComponentsFromTag(tag);
        tag.remove("ComputerId");
        tag.remove("Label");
        tag.remove("Items");
    }

    /** The parts as the parts screen sees them: one item per slot, each slot its own kind. */
    private final class PartsContainer implements Container {
        @Override
        public int getContainerSize() {
            return Parts.SLOTS;
        }

        @Override
        public boolean isEmpty() {
            return parts.stream().allMatch(ItemStack::isEmpty);
        }

        @Override
        public ItemStack getItem(int slot) {
            return parts.get(slot);
        }

        @Override
        public ItemStack removeItem(int slot, int amount) {
            ItemStack stack = parts.get(slot);
            if (stack.isEmpty() || amount <= 0) return ItemStack.EMPTY;
            ItemStack taken = stack.copy();
            setPart(slot, ItemStack.EMPTY);
            return taken;
        }

        @Override
        public ItemStack removeItemNoUpdate(int slot) {
            return removeItem(slot, 1);
        }

        @Override
        public void setItem(int slot, ItemStack stack) {
            setPart(slot, stack);
        }

        @Override
        public int getMaxStackSize() {
            return 1;
        }

        @Override
        public boolean canPlaceItem(int slot, ItemStack stack) {
            return PartSlots.accepts(slot, stack);
        }

        @Override
        public void setChanged() {
            ComputerBlockEntity.this.setChanged();
        }

        @Override
        public boolean stillValid(Player player) {
            return !isRemoved() && !on;
        }

        @Override
        public void clearContent() {
            for (int i = 0; i < Parts.SLOTS; i++) setPart(i, ItemStack.EMPTY);
        }
    }
}
