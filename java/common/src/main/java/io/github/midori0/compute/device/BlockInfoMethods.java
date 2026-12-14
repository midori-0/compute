package io.github.midori0.compute.device;

import net.minecraft.core.BlockPos;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.nbt.Tag;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.item.HoneycombItem;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.Items;
import net.minecraft.world.level.block.AbstractCauldronBlock;
import net.minecraft.world.level.block.BeehiveBlock;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.CakeBlock;
import net.minecraft.world.level.block.CandleCakeBlock;
import net.minecraft.world.level.block.CopperBulbBlock;
import net.minecraft.world.level.block.EndPortalFrameBlock;
import net.minecraft.world.level.block.LayeredCauldronBlock;
import net.minecraft.world.level.block.RespawnAnchorBlock;
import net.minecraft.world.level.block.TrialSpawnerBlock;
import net.minecraft.world.level.block.VaultBlock;
import net.minecraft.world.level.block.WeatheringCopper;
import net.minecraft.world.level.block.entity.BeehiveBlockEntity;
import net.minecraft.world.level.block.entity.ChiseledBookShelfBlockEntity;
import net.minecraft.world.level.block.entity.ConduitBlockEntity;
import net.minecraft.world.level.block.entity.DecoratedPotBlockEntity;
import net.minecraft.world.level.block.entity.PotDecorations;
import net.minecraft.world.level.block.entity.SpawnerBlockEntity;
import net.minecraft.world.level.block.entity.TrialSpawnerBlockEntity;
import net.minecraft.world.level.block.state.BlockState;

import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Optional;

/**
 * Device types for blocks whose state programs read: beehives, cauldrons, cakes,
 * chiseled bookshelves, decorated pots, spawners, trial spawners, vaults, conduits, respawn
 * anchors, end portal frames, and copper.
 */
final class BlockInfoMethods {
    /** The blocks a conduit's frame is built of, as vanilla's conduit counts them. */
    private static final List<Block> CONDUIT_FRAME = List.of(Blocks.PRISMARINE, Blocks.PRISMARINE_BRICKS,
        Blocks.SEA_LANTERN, Blocks.DARK_PRISMARINE);

    private BlockInfoMethods() {
    }

    static void register() {
        String t = DeviceTypes.BEEHIVE;
        DeviceCalls.add(t, "honey", c -> (long) WorkstationMethods.state(c, BeehiveBlock.class, "a beehive")
            .getValue(BeehiveBlock.HONEY_LEVEL));
        DeviceCalls.add(t, "bees", c -> (long) beehive(c).getOccupantCount());
        DeviceCalls.add(t, "smoked", c -> beehive(c).isSedated());

        t = DeviceTypes.CAULDRON;
        DeviceCalls.add(t, "contents", c -> {
            Block block = WorkstationMethods.state(c, AbstractCauldronBlock.class, "a cauldron").getBlock();
            if (block == Blocks.WATER_CAULDRON) return "water";
            if (block == Blocks.LAVA_CAULDRON) return "lava";
            if (block == Blocks.POWDER_SNOW_CAULDRON) return "powder_snow";
            return block == Blocks.CAULDRON ? null : BuiltInRegistries.BLOCK.getKey(block).getPath().replace("_cauldron", "");
        });
        DeviceCalls.add(t, "level", c -> {
            BlockState state = WorkstationMethods.state(c, AbstractCauldronBlock.class, "a cauldron");
            if (state.hasProperty(LayeredCauldronBlock.LEVEL)) return (long) state.getValue(LayeredCauldronBlock.LEVEL);
            // Lava (and any other unlayered filling) fills the cauldron at once.
            return state.is(Blocks.CAULDRON) ? 0L : (long) LayeredCauldronBlock.MAX_FILL_LEVEL;
        });

        t = DeviceTypes.CAKE;
        DeviceCalls.add(t, "slices", c -> {
            BlockState state = cake(c);
            return state.getBlock() instanceof CakeBlock ? (long) (CakeBlock.MAX_BITES + 1 - state.getValue(CakeBlock.BITES))
                : (long) (CakeBlock.MAX_BITES + 1);
        });
        DeviceCalls.add(t, "candle", c -> {
            BlockState state = cake(c);
            if (!(state.getBlock() instanceof CandleCakeBlock)) return null;
            // A candle cake's ID is its candle's with "_cake" after it.
            String id = BuiltInRegistries.BLOCK.getKey(state.getBlock()).toString();
            return id.endsWith("_cake") ? id.substring(0, id.length() - "_cake".length()) : null;
        });
        DeviceCalls.add(t, "lit", c -> {
            BlockState state = cake(c);
            return state.getBlock() instanceof CandleCakeBlock && state.getValue(CandleCakeBlock.LIT);
        });

        DeviceCalls.add(DeviceTypes.CHISELED_BOOKSHELF, "last_slot", c -> {
            int slot = c.blockEntity(ChiseledBookShelfBlockEntity.class, "a chiseled bookshelf").getLastInteractedSlot();
            return slot < 0 ? null : (Object) (long) slot;
        });
        DeviceCalls.add(DeviceTypes.DECORATED_POT, "sherds", c -> {
            PotDecorations d = c.blockEntity(DecoratedPotBlockEntity.class, "a decorated pot").getDecorations();
            Map<String, Object> sherds = new LinkedHashMap<>();
            sherds.put("back", sherd(d.back()));
            sherds.put("left", sherd(d.left()));
            sherds.put("right", sherd(d.right()));
            sherds.put("front", sherd(d.front()));
            return sherds;
        });

        t = DeviceTypes.SPAWNER;
        DeviceCalls.add(t, "entity", c -> {
            String id = spawner(c).getCompound("SpawnData").getCompound("entity").getString("id");
            return id.isEmpty() ? null : id;
        });
        DeviceCalls.add(t, "delay", c -> spawner(c).getShort("Delay") / 20.0);
        DeviceCalls.add(t, "count", c -> (long) spawner(c).getShort("SpawnCount"));
        DeviceCalls.add(t, "range", c -> (long) spawner(c).getShort("SpawnRange"));
        DeviceCalls.add(t, "player_range", c -> (long) spawner(c).getShort("RequiredPlayerRange"));

        t = DeviceTypes.TRIAL_SPAWNER;
        DeviceCalls.add(t, "state", c -> trialSpawner(c).getState().getSerializedName());
        DeviceCalls.add(t, "ominous", c -> c.state().hasProperty(TrialSpawnerBlock.OMINOUS)
            && c.state().getValue(TrialSpawnerBlock.OMINOUS));
        DeviceCalls.add(t, "players", c -> {
            CompoundTag tag = trialSpawner(c).saveCustomOnly(c.level().registryAccess());
            return (long) tag.getList("registered_players", Tag.TAG_INT_ARRAY).size();
        });

        t = DeviceTypes.VAULT;
        DeviceCalls.add(t, "state", c -> WorkstationMethods.state(c, VaultBlock.class, "a vault").getValue(VaultBlock.STATE)
            .getSerializedName());
        DeviceCalls.add(t, "ominous", c -> WorkstationMethods.state(c, VaultBlock.class, "a vault").getValue(VaultBlock.OMINOUS));

        t = DeviceTypes.CONDUIT;
        DeviceCalls.add(t, "active", c -> conduit(c).isActive());
        DeviceCalls.add(t, "hunting", c -> conduit(c).isHunting());
        DeviceCalls.add(t, "frame", c -> {
            conduit(c);
            return (long) frameBlocks(c.level(), c.pos());
        });

        DeviceCalls.add(DeviceTypes.RESPAWN_ANCHOR, "charges", c -> (long) WorkstationMethods
            .state(c, RespawnAnchorBlock.class, "a respawn anchor").getValue(RespawnAnchorBlock.CHARGE));
        DeviceCalls.add(DeviceTypes.END_PORTAL_FRAME, "eye", c -> WorkstationMethods
            .state(c, EndPortalFrameBlock.class, "an end portal frame").getValue(EndPortalFrameBlock.HAS_EYE));

        t = DeviceTypes.COPPER;
        DeviceCalls.add(t, "oxidation", c -> {
            Block block = copper(c);
            Block unwaxed = HoneycombItem.WAX_OFF_BY_BLOCK.get().getOrDefault(block, block);
            return unwaxed instanceof WeatheringCopper w ? w.getAge().getSerializedName() : null;
        });
        DeviceCalls.add(t, "waxed", c -> HoneycombItem.WAX_OFF_BY_BLOCK.get().containsKey(copper(c)));
        t = DeviceTypes.COPPER_BULB;
        DeviceCalls.add(t, "lit", c -> WorkstationMethods.state(c, CopperBulbBlock.class, "a copper bulb").getValue(CopperBulbBlock.LIT));
        DeviceCalls.add(t, "powered", c -> WorkstationMethods.state(c, CopperBulbBlock.class, "a copper bulb")
            .getValue(CopperBulbBlock.POWERED));
    }

    private static BeehiveBlockEntity beehive(DeviceCall c) throws DeviceException {
        return c.blockEntity(BeehiveBlockEntity.class, "a beehive");
    }

    private static BlockState cake(DeviceCall c) throws DeviceException {
        BlockState state = c.state();
        if (!(state.getBlock() instanceof CakeBlock || state.getBlock() instanceof CandleCakeBlock)) {
            throw DeviceException.device("'" + c.device().name() + "' is no longer a cake");
        }
        return state;
    }

    /** A spawner's saved form, which holds what it spawns and its timing. */
    private static CompoundTag spawner(DeviceCall c) throws DeviceException {
        return c.blockEntity(SpawnerBlockEntity.class, "a spawner").getSpawner().save(new CompoundTag());
    }

    private static TrialSpawnerBlockEntity trialSpawner(DeviceCall c) throws DeviceException {
        return c.blockEntity(TrialSpawnerBlockEntity.class, "a trial spawner");
    }

    private static ConduitBlockEntity conduit(DeviceCall c) throws DeviceException {
        return c.blockEntity(ConduitBlockEntity.class, "a conduit");
    }

    private static Block copper(DeviceCall c) throws DeviceException {
        Block block = c.state().getBlock();
        if (!DeviceTypes.isCopper(block)) throw DeviceException.device("'" + c.device().name() + "' is no longer copper");
        return block;
    }

    private static Object sherd(Optional<Item> item) {
        return BuiltInRegistries.ITEM.getKey(item.orElse(Items.BRICK)).toString();
    }

    /**
     * How many frame blocks a conduit has: the blocks counted on the three rings of the 5×5×5
     * shape around it, as vanilla's conduit counts them. Blocks in unloaded chunks don't count.
     */
    static int frameBlocks(ServerLevel level, BlockPos pos) {
        int n = 0;
        for (int x = -2; x <= 2; x++) {
            for (int y = -2; y <= 2; y++) {
                for (int z = -2; z <= 2; z++) {
                    int ax = Math.abs(x), ay = Math.abs(y), az = Math.abs(z);
                    boolean ring = (ax > 1 || ay > 1 || az > 1)
                        && (x == 0 && (ay == 2 || az == 2) || y == 0 && (ax == 2 || az == 2) || z == 0 && (ax == 2 || ay == 2));
                    if (!ring) continue;
                    BlockPos p = pos.offset(x, y, z);
                    if (!level.isLoaded(p)) continue;
                    BlockState state = level.getBlockState(p);
                    for (Block block : CONDUIT_FRAME) {
                        if (state.is(block)) {
                            n++;
                            break;
                        }
                    }
                }
            }
        }
        return n;
    }
}
