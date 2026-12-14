package io.github.midori0.compute.device;

/**
 * The tanks of a block, as the loader exposes them: NeoForge's fluid handler capability or
 * Fabric's fluid storage, which also cover cauldrons. Amounts are millibuckets (a bucket is
 * 1000); Fabric's finer unit is rounded down. Server thread only.
 */
public interface FluidAccess {
    /** One tank: the fluid's ID (null when empty), how much it holds and how much it can. */
    record Tank(String fluid, long amount, long capacity) {
    }

    int tanks();

    Tank tank(int i);

    /**
     * Moves up to {@code max} millibuckets of fluid {@code fluid} (any if null) into
     * {@code to}, which comes from the same loader. Returns how much moved.
     */
    long moveTo(FluidAccess to, String fluid, long max);
}
