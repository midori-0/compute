package io.github.midori0.compute.disc;

import io.github.midori0.compute.config.DiscSettings;

import java.util.List;
import java.util.OptionalInt;
import java.util.function.Predicate;
import java.util.function.ToIntFunction;

/** The rule behind {@link DiscUpgradeRecipe}, apart from Minecraft's item classes. */
public final class DiscUpgrades {
    private DiscUpgrades() {
    }

    /**
     * The disc's upgrade count after the craft, or empty if the grid isn't one data disc
     * with 1 to 8 redstone dust around it (each touching it, diagonals too) that it may take.
     *
     * @param slots the grid's slots, row by row
     * @param width how many slots make a row
     */
    public static <S> OptionalInt upgradesAfter(List<S> slots, int width, Predicate<S> empty, Predicate<S> disc,
                                                Predicate<S> dust, ToIntFunction<S> upgrades, DiscSettings settings) {
        int found = -1;
        for (int i = 0; i < slots.size(); i++) {
            S slot = slots.get(i);
            if (empty.test(slot)) continue;
            if (disc.test(slot)) {
                if (found >= 0) return OptionalInt.empty();
                found = i;
            } else if (!dust.test(slot)) {
                return OptionalInt.empty();
            }
        }
        if (found < 0 || width <= 0) return OptionalInt.empty();
        int dustCount = 0;
        for (int i = 0; i < slots.size(); i++) {
            if (i == found || empty.test(slots.get(i))) continue;
            boolean touches = Math.abs(i % width - found % width) <= 1 && Math.abs(i / width - found / width) <= 1;
            if (!touches) return OptionalInt.empty();
            dustCount++;
        }
        int current = upgrades.applyAsInt(slots.get(found));
        return settings.canUpgrade(current, dustCount) ? OptionalInt.of(current + dustCount) : OptionalInt.empty();
    }
}
