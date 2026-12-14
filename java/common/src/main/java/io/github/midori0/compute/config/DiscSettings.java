package io.github.midori0.compute.config;

/**
 * The server config's {@code [disc]} values, and the rules that follow from
 * them. A disc stores how many redstone upgrades it has, never a byte count, so its
 * capacity always follows the current config.
 *
 * @param baseCapacity        bytes on a freshly burned disc
 * @param capacityPerRedstone bytes each redstone dust adds
 * @param maxCapacity         the most a disc can hold
 * @param burnSeconds         how long burning a music disc takes
 */
public record DiscSettings(long baseCapacity, long capacityPerRedstone, long maxCapacity, double burnSeconds) {
    public static final long KIB = 1024;
    public static final DiscSettings DEFAULTS = new DiscSettings(32 * KIB, 32 * KIB, 2048 * KIB, 5.0);

    /** Most redstone dust one craft can add (the crafting grid's ring around the disc). */
    public static final int MAX_DUST_PER_CRAFT = 8;

    /** A disc's capacity in bytes with {@code upgrades} redstone dust, never above the maximum. */
    public long capacity(int upgrades) {
        long added = capacityPerRedstone * Math.max(0, upgrades);
        if (upgrades > 0 && added / upgrades != capacityPerRedstone) return maxCapacity;
        return Math.min(maxCapacity, baseCapacity + added);
    }

    /**
     * Whether a disc with {@code upgrades} may take {@code dust} more: 1 to 8 dust, and
     * not beyond the maximum. A craft that would go over it isn't allowed.
     */
    public boolean canUpgrade(int upgrades, int dust) {
        if (dust < 1 || dust > MAX_DUST_PER_CRAFT || upgrades < 0 || capacityPerRedstone <= 0) return false;
        long total = (long) upgrades + dust;
        return baseCapacity + total * capacityPerRedstone <= maxCapacity;
    }
}
