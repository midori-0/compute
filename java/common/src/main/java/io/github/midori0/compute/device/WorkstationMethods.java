package io.github.midori0.compute.device;

import io.github.midori0.compute.cable.Connector;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Holder;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.tags.ItemTags;
import net.minecraft.world.effect.MobEffect;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.crafting.CraftingInput;
import net.minecraft.world.level.block.ComposterBlock;
import net.minecraft.world.level.block.CrafterBlock;
import net.minecraft.world.level.block.EnchantingTableBlock;
import net.minecraft.world.level.block.HopperBlock;
import net.minecraft.world.level.block.CampfireBlock;
import net.minecraft.world.level.block.entity.BeaconBlockEntity;
import net.minecraft.world.level.block.entity.BrewingStandBlockEntity;
import net.minecraft.world.level.block.entity.CampfireBlockEntity;
import net.minecraft.world.level.block.entity.CrafterBlockEntity;
import net.minecraft.world.level.block.entity.DispenserBlockEntity;
import net.minecraft.world.level.block.state.BlockState;

import java.util.ArrayList;
import java.util.List;

/**
 * Device types for blocks that work items: brewing stands, crafters,
 * dispensers and droppers, hoppers, composters, campfires, beacons and enchanting tables.
 * Their items are their inventories; these are what an inventory can't say or do.
 */
final class WorkstationMethods {
    /** How long a brew takes, in ticks: a brewing stand counts down from this. */
    private static final int BREW_TICKS = 400;
    /** How long a dispenser, dropper or crafter waits after a redstone pulse before acting, in ticks. */
    private static final int PULSE_DELAY = 4;

    private WorkstationMethods() {
    }

    static void register() {
        String t = DeviceTypes.BREWING_STAND;
        DeviceCalls.add(t, "progress", c -> {
            int left = saved(c, BrewingStandBlockEntity.class, "a brewing stand").getShort("BrewTime");
            return left <= 0 ? 0.0 : (BREW_TICKS - left) / (double) BREW_TICKS;
        });
        DeviceCalls.add(t, "fuel_left", c -> (long) saved(c, BrewingStandBlockEntity.class, "a brewing stand").getByte("Fuel"));

        t = DeviceTypes.CRAFTER;
        DeviceCalls.add(t, "locked", c -> {
            CrafterBlockEntity crafter = crafter(c);
            List<Object> locked = new ArrayList<>();
            for (int i = 0; i < crafter.getContainerSize(); i++) {
                if (crafter.isSlotDisabled(i)) locked.add((long) i);
            }
            return locked;
        });
        DeviceCalls.add(t, "lock", c -> setLocked(c, true));
        DeviceCalls.add(t, "unlock", c -> setLocked(c, false));
        DeviceCalls.add(t, "result", c -> {
            CrafterBlockEntity crafter = crafter(c);
            CraftingInput input = crafter.asCraftInput();
            ItemStack result = CrafterBlock.getPotentialResults(c.level(), input)
                .map(r -> r.value().assemble(input, c.level().registryAccess()))
                .orElse(ItemStack.EMPTY);
            return result.isEmpty() ? null : List.of(InventoryMethods.describe(result), InventoryMethods.tags(result.getItem()));
        });
        DeviceCalls.add(t, "craft", c -> {
            crafter(c);
            pulse(c);
            return null;
        });

        DeviceCalls.add(DeviceTypes.DISPENSER, "fire", c -> {
            c.blockEntity(DispenserBlockEntity.class, "a dispenser or dropper");
            pulse(c);
            return null;
        });
        DeviceCalls.add(DeviceTypes.HOPPER, "enabled", c -> state(c, HopperBlock.class, "a hopper").getValue(HopperBlock.ENABLED));
        DeviceCalls.add(DeviceTypes.COMPOSTER, "level",
            c -> (long) state(c, ComposterBlock.class, "a composter").getValue(ComposterBlock.LEVEL));

        t = DeviceTypes.CAMPFIRE;
        DeviceCalls.add(t, "lit", c -> state(c, CampfireBlock.class, "a campfire").getValue(CampfireBlock.LIT));
        DeviceCalls.add(t, "signal", c -> state(c, CampfireBlock.class, "a campfire").getValue(CampfireBlock.SIGNAL_FIRE));
        DeviceCalls.add(t, "progress", c -> {
            CampfireBlockEntity campfire = c.blockEntity(CampfireBlockEntity.class, "a campfire");
            CompoundTag tag = campfire.saveCustomOnly(c.level().registryAccess());
            int[] times = tag.getIntArray("CookingTimes");
            int[] totals = tag.getIntArray("CookingTotalTimes");
            List<Object> progress = new ArrayList<>();
            for (int i = 0; i < campfire.getItems().size(); i++) {
                if (campfire.getItems().get(i).isEmpty() || i >= times.length || i >= totals.length) {
                    progress.add(null);
                } else {
                    progress.add(totals[i] <= 0 ? 0.0 : Math.min(1.0, times[i] / (double) totals[i]));
                }
            }
            return progress;
        });

        t = DeviceTypes.BEACON;
        DeviceCalls.add(t, "level", c -> (long) saved(c, BeaconBlockEntity.class, "a beacon").getInt("Levels"));
        DeviceCalls.add(t, "active", c -> {
            BeaconBlockEntity beacon = c.blockEntity(BeaconBlockEntity.class, "a beacon");
            return !beacon.getBeamSections().isEmpty()
                && beacon.saveCustomOnly(c.level().registryAccess()).getInt("Levels") > 0;
        });
        DeviceCalls.add(t, "primary", c -> effect(saved(c, BeaconBlockEntity.class, "a beacon"), "primary_effect"));
        DeviceCalls.add(t, "secondary", c -> effect(saved(c, BeaconBlockEntity.class, "a beacon"), "secondary_effect"));
        DeviceCalls.add(t, "set_effects", WorkstationMethods::setEffects);

        DeviceCalls.add(DeviceTypes.ENCHANTING_TABLE, "bookshelves", c -> {
            long n = 0;
            for (BlockPos offset : EnchantingTableBlock.BOOKSHELF_OFFSETS) {
                if (EnchantingTableBlock.isValidBookShelf(c.level(), c.pos(), offset)) n++;
            }
            // The table's power stops growing at 15 bookshelves.
            return Math.min(n, 15L);
        });
    }

    /** A block entity's saved form, where vanilla keeps what it doesn't otherwise show. */
    private static CompoundTag saved(DeviceCall c, Class<? extends net.minecraft.world.level.block.entity.BlockEntity> type,
                                     String what) throws DeviceException {
        return c.blockEntity(type, what).saveCustomOnly(c.level().registryAccess());
    }

    /** The device's block state, which must be of a {@code type} block. */
    static BlockState state(DeviceCall c, Class<?> type, String what) throws DeviceException {
        BlockState state = c.state();
        if (!type.isInstance(state.getBlock())) throw DeviceException.device("'" + c.device().name() + "' is no longer " + what);
        return state;
    }

    private static CrafterBlockEntity crafter(DeviceCall c) throws DeviceException {
        return c.blockEntity(CrafterBlockEntity.class, "a crafter");
    }

    /** Locks or unlocks a crafter slot, which must be empty, as in its screen. */
    private static Object setLocked(DeviceCall c, boolean lock) throws DeviceException {
        CrafterBlockEntity crafter = crafter(c);
        long slot = c.integer(0);
        if (slot < 0 || slot >= crafter.getContainerSize()) {
            throw new DeviceException("IndexError", "a crafter's slots are 0 to " + (crafter.getContainerSize() - 1));
        }
        if (!crafter.getItem((int) slot).isEmpty()) {
            throw DeviceException.device("slot " + slot + " holds an item, and only an empty slot can be "
                + (lock ? "locked" : "unlocked"));
        }
        crafter.setSlotState((int) slot, !lock);
        return null;
    }

    /** Acts as a redstone pulse would: the block acts after its usual delay. */
    private static void pulse(DeviceCall c) {
        ServerLevel level = c.level();
        BlockState state = c.state();
        if (!level.getBlockTicks().hasScheduledTick(c.pos(), state.getBlock())) {
            level.scheduleTick(c.pos(), state.getBlock(), PULSE_DELAY);
        }
    }

    /** An effect a beacon saved under {@code key}, as an ID, or null. */
    private static Object effect(CompoundTag beacon, String key) {
        return beacon.contains(key) ? beacon.getString(key) : null;
    }

    /**
     * {@code set_effects(primary, secondary, inventory, view, slot)}: chooses a beacon's
     * effects, paying one payment item from that inventory slot, as its screen does.
     */
    private static Object setEffects(DeviceCall c) throws DeviceException {
        BeaconBlockEntity beacon = c.blockEntity(BeaconBlockEntity.class, "a beacon");
        CompoundTag tag = beacon.saveCustomOnly(c.level().registryAccess());
        int levels = tag.getInt("Levels");
        Holder<MobEffect> primary = effectNamed(c.string(0));
        String secondaryName = c.optionalString(1);
        Holder<MobEffect> secondary = secondaryName == null ? null : effectNamed(secondaryName);
        int primaryTier = tierOf(primary);
        if (primaryTier < 0 || primaryTier >= 3) {
            throw new DeviceException("ValueError", "'" + c.string(0) + "' isn't a beacon's primary effect");
        }
        if (levels <= primaryTier) {
            throw new DeviceException("ValueError", "'" + c.string(0) + "' needs a pyramid of " + (primaryTier + 1)
                + " tiers, and this beacon's has " + levels);
        }
        if (secondary != null) {
            if (levels < 4) throw new DeviceException("ValueError", "a secondary effect needs a pyramid of 4 tiers, and this beacon's has " + levels);
            if (tierOf(secondary) != 3 && !secondary.equals(primary)) {
                throw new DeviceException("ValueError", "the secondary effect is regeneration, or the primary one again");
            }
        }
        String inventory = c.string(2);
        Connector payer = c.network().device(inventory);
        if (payer == null) throw DeviceException.device("no device named '" + inventory + "' on this network");
        ItemAccess from = InventoryMethods.open(c.level(), payer, c.optionalString(3));
        long slot = c.integer(4);
        if (slot < 0) slot += from.size();
        if (slot < 0 || slot >= from.size()) throw new DeviceException("IndexError", "slot " + c.integer(4) + " is out of range");
        ItemStack payment = from.get((int) slot);
        if (!payment.is(ItemTags.BEACON_PAYMENT_ITEMS)) {
            throw new DeviceException("ValueError", "a beacon is paid with an iron, gold or netherite ingot, an emerald or a diamond");
        }
        if (from.extract((int) slot, 1, false).isEmpty()) throw DeviceException.device("the payment can't be taken out");
        tag.putString("primary_effect", key(primary));
        if (secondary == null) tag.remove("secondary_effect");
        else tag.putString("secondary_effect", key(secondary));
        beacon.loadCustomOnly(tag, c.level().registryAccess());
        beacon.setChanged();
        c.level().blockEntityChanged(c.pos());
        return null;
    }

    private static Holder<MobEffect> effectNamed(String id) throws DeviceException {
        ResourceLocation location = ResourceLocation.tryParse(id);
        var effect = location == null ? null : BuiltInRegistries.MOB_EFFECT.getHolder(location).orElse(null);
        if (effect == null) throw new DeviceException("ValueError", "no effect called '" + id + "'");
        return effect;
    }

    /** Which of a beacon's tiers offers {@code effect}, from 0, or -1. */
    private static int tierOf(Holder<MobEffect> effect) {
        List<List<Holder<MobEffect>>> tiers = BeaconBlockEntity.BEACON_EFFECTS;
        for (int i = 0; i < tiers.size(); i++) {
            if (tiers.get(i).contains(effect)) return i;
        }
        return -1;
    }

    private static String key(Holder<MobEffect> effect) {
        return effect.unwrapKey().map(k -> k.location().toString()).orElseThrow();
    }
}
