package io.github.midori0.compute.fabric;

import io.github.midori0.compute.device.FluidAccess;
import net.fabricmc.fabric.api.transfer.v1.fluid.FluidConstants;
import net.fabricmc.fabric.api.transfer.v1.fluid.FluidVariant;
import net.fabricmc.fabric.api.transfer.v1.storage.Storage;
import net.fabricmc.fabric.api.transfer.v1.storage.StorageUtil;
import net.fabricmc.fabric.api.transfer.v1.storage.StorageView;
import net.minecraft.core.registries.BuiltInRegistries;

import java.util.ArrayList;
import java.util.List;

/** Tanks through Fabric's fluid storage, whose amounts are droplets (81,000 a bucket). */
final class StorageFluidAccess implements FluidAccess {
    /** Droplets in a millibucket. */
    private static final long PER_MB = FluidConstants.BUCKET / 1000;

    private final Storage<FluidVariant> storage;
    private final List<StorageView<FluidVariant>> views = new ArrayList<>();

    StorageFluidAccess(Storage<FluidVariant> storage) {
        this.storage = storage;
        storage.iterator().forEachRemaining(views::add);
    }

    @Override
    public int tanks() {
        return views.size();
    }

    @Override
    public Tank tank(int i) {
        StorageView<FluidVariant> v = views.get(i);
        long amount = v.getAmount() / PER_MB;
        String fluid = v.isResourceBlank() || amount == 0 ? null : id(v.getResource());
        return new Tank(fluid, amount, v.getCapacity() / PER_MB);
    }

    @Override
    public long moveTo(FluidAccess to, String fluid, long max) {
        if (!(to instanceof StorageFluidAccess target) || max <= 0) return 0;
        long droplets = max >= Long.MAX_VALUE / PER_MB ? Long.MAX_VALUE : max * PER_MB;
        long moved = StorageUtil.move(storage, target.storage,
            variant -> fluid == null || fluid.equals(id(variant)), droplets, null);
        return moved / PER_MB;
    }

    private static String id(FluidVariant variant) {
        return BuiltInRegistries.FLUID.getKey(variant.getFluid()).toString();
    }
}
