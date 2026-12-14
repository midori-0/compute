package io.github.midori0.compute.fabric;

import io.github.midori0.compute.ComputeCommon;
import io.github.midori0.compute.device.Energy;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.level.block.Blocks;
import team.reborn.energy.api.EnergyStorage;
import team.reborn.energy.api.base.SimpleEnergyStorage;

/**
 * Energy through Team Reborn Energy, the API Fabric's energy mods share. Compute doesn't
 * need it, so this class, the only one that names its types, is loaded only when a mod
 * brought it.
 */
final class TeamRebornEnergy {
    private TeamRebornEnergy() {
    }

    static Energy find(ServerLevel level, BlockPos pos, Direction side) {
        EnergyStorage storage = EnergyStorage.SIDED.find(level, pos, side);
        return storage == null ? null : new Energy(storage.getAmount(), storage.getCapacity(),
            storage.supportsInsertion(), storage.supportsExtraction());
    }

    /** The smoke test's storage on lodestones (see {@link ComputeCommon#TEST_ENERGY_STORED}). */
    static void registerTestStorage() {
        SimpleEnergyStorage storage = new SimpleEnergyStorage(ComputeCommon.TEST_ENERGY_CAPACITY, 100, 0);
        storage.amount = ComputeCommon.TEST_ENERGY_STORED;
        EnergyStorage.SIDED.registerForBlocks((level, pos, state, be, side) -> storage, Blocks.LODESTONE);
    }
}
