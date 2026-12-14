package io.github.midori0.compute.config;

import io.github.midori0.compute.parts.DriveSize;

import java.util.Optional;

/**
 * The server config's {@code [drive]} value. A hard drive is made from data
 * discs and holds what they held: it stores how many discs went in and their redstone
 * upgrades, never a byte count, so its capacity follows the current config like a disc's.
 *
 * @param maxCapacity the most a hard drive can hold
 */
public record DriveSettings(long maxCapacity) {
    public static final DriveSettings DEFAULTS = new DriveSettings(32 * 1024 * 1024L);

    /** Most data discs one craft can add, as many as fit around the drive in the grid. */
    public static final int MAX_DISCS_PER_CRAFT = 8;

    /** A drive's capacity in bytes: the capacity of every disc put into it, up to the maximum. */
    public long capacity(DriveSize size, DiscSettings disc) {
        return Math.min(maxCapacity, total(size, disc));
    }

    /**
     * The drive after {@code discs} more data discs with {@code upgrades} redstone upgrades
     * between them, or empty if that isn't allowed: 1 to 8 discs, and not beyond the
     * maximum. A craft that would go over it isn't allowed, as for discs.
     */
    public Optional<DriveSize> add(DriveSize size, int discs, int upgrades, DiscSettings disc) {
        if (discs < 1 || discs > MAX_DISCS_PER_CRAFT || upgrades < 0) return Optional.empty();
        DriveSize after = new DriveSize(size.discs() + discs, size.upgrades() + upgrades);
        if (after.discs() < 0 || after.upgrades() < 0 || total(after, disc) > maxCapacity) return Optional.empty();
        return Optional.of(after);
    }

    /** The discs' capacities added up, saturating instead of overflowing. */
    private static long total(DiscSettings disc, long discs, long upgrades) {
        long bases = multiply(discs, disc.baseCapacity());
        long added = multiply(upgrades, disc.capacityPerRedstone());
        long sum = bases + added;
        return sum < 0 ? Long.MAX_VALUE : sum;
    }

    private static long total(DriveSize size, DiscSettings disc) {
        return total(disc, Math.max(0, size.discs()), Math.max(0, size.upgrades()));
    }

    private static long multiply(long a, long b) {
        long high = Math.multiplyHigh(a, b);
        long low = a * b;
        return high != 0 || low < 0 ? Long.MAX_VALUE : low;
    }
}
