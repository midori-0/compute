package io.github.midori0.compute.neoforge;

import io.github.midori0.compute.device.FluidAccess;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.world.level.material.Fluid;
import net.neoforged.neoforge.fluids.FluidStack;
import net.neoforged.neoforge.fluids.FluidUtil;
import net.neoforged.neoforge.fluids.capability.IFluidHandler;

/** Tanks through NeoForge's fluid handler capability, whose amounts are millibuckets. */
final class HandlerFluidAccess implements FluidAccess {
    private final IFluidHandler handler;

    HandlerFluidAccess(IFluidHandler handler) {
        this.handler = handler;
    }

    @Override
    public int tanks() {
        return handler.getTanks();
    }

    @Override
    public Tank tank(int i) {
        FluidStack stack = handler.getFluidInTank(i);
        String fluid = stack.isEmpty() || stack.getAmount() <= 0 ? null : BuiltInRegistries.FLUID.getKey(stack.getFluid()).toString();
        return new Tank(fluid, stack.getAmount(), handler.getTankCapacity(i));
    }

    @Override
    public long moveTo(FluidAccess to, String fluid, long max) {
        if (!(to instanceof HandlerFluidAccess other) || max <= 0) return 0;
        IFluidHandler target = other.handler;
        int amount = (int) Math.min(max, Integer.MAX_VALUE);
        if (fluid == null) return FluidUtil.tryFluidTransfer(target, handler, amount, true).getAmount();
        ResourceLocation id = ResourceLocation.tryParse(fluid);
        Fluid f = id == null ? null : BuiltInRegistries.FLUID.getOptional(id).orElse(null);
        if (f == null) return 0;
        return FluidUtil.tryFluidTransfer(target, handler, new FluidStack(f, amount), true).getAmount();
    }
}
