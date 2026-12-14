package io.github.midori0.compute.device;

/**
 * A block's stored energy as the loader's energy API reports it, in that API's own unit:
 * FE on NeoForge, and Team Reborn Energy's on Fabric. {@code canInsert} and
 * {@code canExtract} say whether it takes in or gives out energy at all.
 */
public record Energy(long stored, long capacity, boolean canInsert, boolean canExtract) {
}
