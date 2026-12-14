package io.github.midori0.compute.device;

import io.github.midori0.compute.ComputeCommon;
import io.github.midori0.compute.drive.DiscDriveBlockEntity;
import io.github.midori0.compute.monitor.MonitorBlockEntity;
import io.github.midori0.compute.redstone.RedstoneInterfaceBlockEntity;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.item.HoneycombItem;
import net.minecraft.world.level.block.AbstractCauldronBlock;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.CakeBlock;
import net.minecraft.world.level.block.CandleCakeBlock;
import net.minecraft.world.level.block.ComposterBlock;
import net.minecraft.world.level.block.CopperBulbBlock;
import net.minecraft.world.level.block.DetectorRailBlock;
import net.minecraft.world.level.block.EndPortalFrameBlock;
import net.minecraft.world.level.block.LightningRodBlock;
import net.minecraft.world.level.block.NoteBlock;
import net.minecraft.world.level.block.RespawnAnchorBlock;
import net.minecraft.world.level.block.WeatheringCopper;
import net.minecraft.world.level.block.entity.AbstractFurnaceBlockEntity;
import net.minecraft.world.level.block.entity.BeaconBlockEntity;
import net.minecraft.world.level.block.entity.BeehiveBlockEntity;
import net.minecraft.world.level.block.entity.BellBlockEntity;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.entity.BrewingStandBlockEntity;
import net.minecraft.world.level.block.entity.CampfireBlockEntity;
import net.minecraft.world.level.block.entity.ChiseledBookShelfBlockEntity;
import net.minecraft.world.level.block.entity.ConduitBlockEntity;
import net.minecraft.world.level.block.entity.CrafterBlockEntity;
import net.minecraft.world.level.block.entity.DaylightDetectorBlockEntity;
import net.minecraft.world.level.block.entity.DecoratedPotBlockEntity;
import net.minecraft.world.level.block.entity.DispenserBlockEntity;
import net.minecraft.world.level.block.entity.EnchantingTableBlockEntity;
import net.minecraft.world.level.block.entity.HopperBlockEntity;
import net.minecraft.world.level.block.entity.JukeboxBlockEntity;
import net.minecraft.world.level.block.entity.LecternBlockEntity;
import net.minecraft.world.level.block.entity.SculkSensorBlockEntity;
import net.minecraft.world.level.block.entity.SignBlockEntity;
import net.minecraft.world.level.block.entity.SpawnerBlockEntity;
import net.minecraft.world.level.block.entity.TrialSpawnerBlockEntity;
import net.minecraft.world.level.block.entity.vault.VaultBlockEntity;
import net.minecraft.world.level.block.state.BlockState;

import java.util.ArrayList;
import java.util.List;

/**
 * The device types a block has, seen from one of its faces. Only the blocks
 * listed here are devices, each with its own API; a connector facing any other block
 * attaches nothing. (Item frames, which are entities, are in {@link ItemFrames}.)
 */
public final class DeviceTypes {
    /** Any block the loader's item capability covers, and the few Compute adds (see {@link Inventories}). */
    public static final String INVENTORY = "inventory";
    /** Anything with the loader's fluid capability. */
    public static final String FLUID_TANK = "fluid_tank";
    /** Anything with the loader's energy API. */
    public static final String ENERGY_STORAGE = "energy_storage";
    /** Furnaces, blast furnaces and smokers. */
    public static final String FURNACE = "furnace";
    /** The Redstone Interface. */
    public static final String REDSTONE_INTERFACE = "redstone_interface";
    public static final String BREWING_STAND = "brewing_stand";
    public static final String NOTE_BLOCK = "note_block";
    public static final String JUKEBOX = "jukebox";
    /** Every sign and hanging sign. */
    public static final String SIGN = "sign";
    public static final String LECTERN = "lectern";
    public static final String BEACON = "beacon";
    public static final String CRAFTER = "crafter";
    /** Dispensers and droppers. */
    public static final String DISPENSER = "dispenser";
    public static final String HOPPER = "hopper";
    public static final String COMPOSTER = "composter";
    /** Every cauldron, empty or filled. */
    public static final String CAULDRON = "cauldron";
    /** Beehives and bee nests. */
    public static final String BEEHIVE = "beehive";
    /** Campfires and soul campfires. */
    public static final String CAMPFIRE = "campfire";
    /** Sculk sensors and calibrated sculk sensors. */
    public static final String SCULK_SENSOR = "sculk_sensor";
    public static final String DAYLIGHT_DETECTOR = "daylight_detector";
    public static final String BELL = "bell";
    public static final String CHISELED_BOOKSHELF = "chiseled_bookshelf";
    /** Monster spawners. */
    public static final String SPAWNER = "spawner";
    public static final String TRIAL_SPAWNER = "trial_spawner";
    public static final String VAULT = "vault";
    public static final String CONDUIT = "conduit";
    public static final String ENCHANTING_TABLE = "enchanting_table";
    public static final String DECORATED_POT = "decorated_pot";
    public static final String RESPAWN_ANCHOR = "respawn_anchor";
    public static final String END_PORTAL_FRAME = "end_portal_frame";
    public static final String LIGHTNING_ROD = "lightning_rod";
    /** Every copper block that ages, waxed or not. */
    public static final String COPPER = "copper";
    public static final String COPPER_BULB = "copper_bulb";
    /** Cakes, and cakes with a candle. */
    public static final String CAKE = "cake";
    public static final String DETECTOR_RAIL = "detector_rail";
    /** Item frames and glow item frames, which are entities (see {@link ItemFrames}). */
    public static final String ITEM_FRAME = "item_frame";
    /** Compute's disc drive. */
    public static final String DRIVE = "drive";
    /** A Compute monitor, which programs draw on. */
    public static final String MONITOR = "monitor";

    /** Whether a block, seen from one face, has a device type. */
    @FunctionalInterface
    private interface Test {
        boolean has(ServerLevel level, BlockPos pos, Direction side, BlockState state, BlockEntity be);
    }

    private record Kind(String type, Test test) {
    }

    /** Every type, in the order a device lists them: the generic ones first. */
    private static final List<Kind> KINDS = List.of(
        new Kind(INVENTORY, (level, pos, side, state, be) -> Inventories.has(level, pos, side, be)),
        new Kind(FLUID_TANK, (level, pos, side, state, be) -> ComputeCommon.platform().fluids(level, pos, side) != null),
        new Kind(ENERGY_STORAGE, (level, pos, side, state, be) -> ComputeCommon.platform().energy(level, pos, side) != null),
        new Kind(FURNACE, (level, pos, side, state, be) -> be instanceof AbstractFurnaceBlockEntity),
        new Kind(REDSTONE_INTERFACE, (level, pos, side, state, be) -> be instanceof RedstoneInterfaceBlockEntity),
        new Kind(DRIVE, (level, pos, side, state, be) -> be instanceof DiscDriveBlockEntity),
        new Kind(MONITOR, (level, pos, side, state, be) -> be instanceof MonitorBlockEntity),
        new Kind(BREWING_STAND, (level, pos, side, state, be) -> be instanceof BrewingStandBlockEntity),
        new Kind(NOTE_BLOCK, (level, pos, side, state, be) -> state.getBlock() instanceof NoteBlock),
        new Kind(JUKEBOX, (level, pos, side, state, be) -> be instanceof JukeboxBlockEntity),
        new Kind(SIGN, (level, pos, side, state, be) -> be instanceof SignBlockEntity),
        new Kind(LECTERN, (level, pos, side, state, be) -> be instanceof LecternBlockEntity),
        new Kind(BEACON, (level, pos, side, state, be) -> be instanceof BeaconBlockEntity),
        new Kind(CRAFTER, (level, pos, side, state, be) -> be instanceof CrafterBlockEntity),
        new Kind(DISPENSER, (level, pos, side, state, be) -> be instanceof DispenserBlockEntity),
        new Kind(HOPPER, (level, pos, side, state, be) -> be instanceof HopperBlockEntity),
        new Kind(COMPOSTER, (level, pos, side, state, be) -> state.getBlock() instanceof ComposterBlock),
        new Kind(CAULDRON, (level, pos, side, state, be) -> state.getBlock() instanceof AbstractCauldronBlock),
        new Kind(BEEHIVE, (level, pos, side, state, be) -> be instanceof BeehiveBlockEntity),
        new Kind(CAMPFIRE, (level, pos, side, state, be) -> be instanceof CampfireBlockEntity),
        new Kind(SCULK_SENSOR, (level, pos, side, state, be) -> be instanceof SculkSensorBlockEntity),
        new Kind(DAYLIGHT_DETECTOR, (level, pos, side, state, be) -> be instanceof DaylightDetectorBlockEntity),
        new Kind(BELL, (level, pos, side, state, be) -> be instanceof BellBlockEntity),
        new Kind(CHISELED_BOOKSHELF, (level, pos, side, state, be) -> be instanceof ChiseledBookShelfBlockEntity),
        new Kind(SPAWNER, (level, pos, side, state, be) -> be instanceof SpawnerBlockEntity),
        new Kind(TRIAL_SPAWNER, (level, pos, side, state, be) -> be instanceof TrialSpawnerBlockEntity),
        new Kind(VAULT, (level, pos, side, state, be) -> be instanceof VaultBlockEntity),
        new Kind(CONDUIT, (level, pos, side, state, be) -> be instanceof ConduitBlockEntity),
        new Kind(ENCHANTING_TABLE, (level, pos, side, state, be) -> be instanceof EnchantingTableBlockEntity),
        new Kind(DECORATED_POT, (level, pos, side, state, be) -> be instanceof DecoratedPotBlockEntity),
        new Kind(RESPAWN_ANCHOR, (level, pos, side, state, be) -> state.getBlock() instanceof RespawnAnchorBlock),
        new Kind(END_PORTAL_FRAME, (level, pos, side, state, be) -> state.getBlock() instanceof EndPortalFrameBlock),
        new Kind(LIGHTNING_ROD, (level, pos, side, state, be) -> state.getBlock() instanceof LightningRodBlock),
        new Kind(COPPER, (level, pos, side, state, be) -> isCopper(state.getBlock())),
        new Kind(COPPER_BULB, (level, pos, side, state, be) -> state.getBlock() instanceof CopperBulbBlock),
        new Kind(CAKE, (level, pos, side, state, be) ->
            state.getBlock() instanceof CakeBlock || state.getBlock() instanceof CandleCakeBlock),
        new Kind(DETECTOR_RAIL, (level, pos, side, state, be) -> state.getBlock() instanceof DetectorRailBlock));

    private DeviceTypes() {
    }

    /** The types of the block at {@code pos} seen from {@code side}; empty if it is no device. */
    public static List<String> of(ServerLevel level, BlockPos pos, Direction side, BlockEntity be) {
        BlockState state = level.getBlockState(pos);
        List<String> types = new ArrayList<>(2);
        for (Kind k : KINDS) {
            if (k.test().has(level, pos, side, state, be)) types.add(k.type());
        }
        return List.copyOf(types);
    }

    /**
     * The types of the item frame hanging in the space at {@code pos}, seen from the side
     * {@code side} of that space, or empty if none hangs there.
     */
    public static List<String> ofFrame(ServerLevel level, BlockPos pos, Direction side) {
        return ItemFrames.at(level, pos, side) == null ? List.of() : List.of(INVENTORY, ITEM_FRAME);
    }

    /** The entity ID of the item frame in the space at {@code pos}, such as {@code minecraft:item_frame}, or null. */
    public static String frameId(ServerLevel level, BlockPos pos, Direction side) {
        var frame = ItemFrames.at(level, pos, side);
        return frame == null ? null : BuiltInRegistries.ENTITY_TYPE.getKey(frame.getType()).toString();
    }

    /**
     * The form of {@code block} its device is named after. Cauldrons, copper and cakes change
     * block as they fill and empty, age or are waxed, or take a candle, but stay the same
     * device with the same API, so they are named after their plain form: an empty
     * cauldron, unwaxed copper as new, and a cake.
     */
    public static Block baseForm(Block block) {
        if (block instanceof AbstractCauldronBlock) return Blocks.CAULDRON;
        if (block instanceof CandleCakeBlock) return Blocks.CAKE;
        Block unwaxed = HoneycombItem.WAX_OFF_BY_BLOCK.get().getOrDefault(block, block);
        return WeatheringCopper.getFirst(unwaxed);
    }

    /** Whether {@code block} is copper that ages, or the waxed form of such a block. */
    static boolean isCopper(Block block) {
        return block instanceof WeatheringCopper || HoneycombItem.WAX_OFF_BY_BLOCK.get().containsKey(block);
    }
}
