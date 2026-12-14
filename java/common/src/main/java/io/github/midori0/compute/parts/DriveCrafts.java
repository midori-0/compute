package io.github.midori0.compute.parts;

import io.github.midori0.compute.config.DiscSettings;
import io.github.midori0.compute.config.DriveSettings;

import java.util.List;
import java.util.Optional;
import java.util.function.Function;
import java.util.function.Predicate;
import java.util.function.ToIntFunction;

/** The rule behind {@link HardDriveRecipe}, apart from Minecraft's item classes. */
public final class DriveCrafts {
    private DriveCrafts() {
    }

    /**
     * The drive's size after the craft, or empty if the grid isn't one Hard Drive Casing or
     * Hard Drive with 1 to 8 data discs, anywhere in the grid, that it may take. A casing
     * becomes a drive holding the discs; a drive takes them on top of what it holds.
     *
     * @param slots the grid's slots
     */
    public static <S> Optional<DriveSize> after(List<S> slots, Predicate<S> empty, Predicate<S> casing,
                                                Predicate<S> drive, Predicate<S> disc, ToIntFunction<S> discUpgrades,
                                                Function<S, DriveSize> driveSize, DriveSettings drives,
                                                DiscSettings discSettings) {
        S base = null;
        int discs = 0;
        int upgrades = 0;
        for (S slot : slots) {
            if (empty.test(slot)) continue;
            if (casing.test(slot) || drive.test(slot)) {
                if (base != null) return Optional.empty();
                base = slot;
            } else if (disc.test(slot)) {
                discs++;
                upgrades += Math.max(0, discUpgrades.applyAsInt(slot));
                if (upgrades < 0) return Optional.empty();
            } else {
                return Optional.empty();
            }
        }
        if (base == null) return Optional.empty();
        DriveSize before = drive.test(base) ? driveSize.apply(base) : DriveSize.EMPTY;
        return drives.add(before, discs, upgrades, discSettings);
    }
}
