package io.github.midori0.compute.parts;

import io.github.midori0.compute.config.DiscSettings;
import io.github.midori0.compute.config.DriveSettings;
import org.junit.jupiter.api.Test;

import java.util.ArrayList;
import java.util.List;
import java.util.Optional;
import java.util.Set;

import static org.junit.jupiter.api.Assertions.*;

class PartsTest {
    private static final long KIB = 1024, MIB = 1024 * KIB;
    private static final DiscSettings DISCS = DiscSettings.DEFAULTS;
    private static final DriveSettings DRIVES = DriveSettings.DEFAULTS;

    @Test
    void levelsGiveTheirMemoryAndResolution() {
        assertEquals(List.of(MIB, 2 * MIB, 4 * MIB), List.of(Parts.memory(1), Parts.memory(2), Parts.memory(3)));
        assertEquals(128, Parts.width(1));
        assertEquals(72, Parts.height(1));
        assertEquals(320, Parts.width(4));
        assertEquals(180, Parts.height(4));
        // A level out of range (an edited item) counts as the nearest one.
        assertEquals(4 * MIB, Parts.memory(99));
        assertEquals(128, Parts.width(0));
    }

    @Test
    void aComputerNeedsAllThreeParts() {
        ComputerSpecs.Check full = ComputerSpecs.of(7, 8 * MIB, 2, 3);
        assertTrue(full.complete());
        assertEquals(new ComputerSpecs(256, 144, 2 * MIB, 7, 8 * MIB), full.specs());
        ComputerSpecs.Check none = ComputerSpecs.of(-1, 0, 0, 0);
        assertFalse(none.complete());
        assertEquals(Set.of(ComputerSpecs.Part.values()), none.missing());
        assertEquals(Set.of(ComputerSpecs.Part.MEMORY), ComputerSpecs.of(7, MIB, 0, 1).missing());
        for (int bits = 0; bits < 8; bits++) {
            assertEquals(bits, ComputerSpecs.mask(ComputerSpecs.unmask(bits)));
        }
    }

    @Test
    void aDriveHoldsWhatItsDiscsHeld() {
        // Two fresh discs and one with 3 redstone upgrades.
        DriveSize size = new DriveSize(3, 3);
        assertEquals(3 * 32 * KIB + 3 * 32 * KIB, DRIVES.capacity(size, DISCS));
        assertEquals(0, DRIVES.capacity(DriveSize.EMPTY, DISCS));
        // Never above the maximum, even when a config change lowered it.
        assertEquals(MIB, new DriveSettings(MIB).capacity(new DriveSize(1000, 0), DISCS));
        assertEquals(DRIVES.maxCapacity(), DRIVES.capacity(new DriveSize(Integer.MAX_VALUE, Integer.MAX_VALUE), DISCS));
    }

    @Test
    void oneToEightDiscsPerCraftAndNeverPastTheMaximum() {
        assertEquals(Optional.of(new DriveSize(1, 0)), DRIVES.add(DriveSize.EMPTY, 1, 0, DISCS));
        assertEquals(Optional.of(new DriveSize(10, 70)), DRIVES.add(new DriveSize(2, 7), 8, 63, DISCS));
        assertEquals(Optional.empty(), DRIVES.add(DriveSize.EMPTY, 0, 0, DISCS));
        assertEquals(Optional.empty(), DRIVES.add(DriveSize.EMPTY, 9, 0, DISCS));
        // 16 full 2 MiB discs make the 32 MiB maximum; one more disc is refused.
        DriveSize full = new DriveSize(16, 16 * 63);
        assertEquals(32 * MIB, DRIVES.capacity(full, DISCS));
        assertEquals(Optional.empty(), DRIVES.add(full, 1, 0, DISCS));
        assertEquals(Optional.of(full), DRIVES.add(new DriveSize(8, 8 * 63), 8, 8 * 63, DISCS));
    }

    /** Grid slots for {@link DriveCrafts}: "" empty, "C" casing, "D<discs>" drive, "d<upgrades>" disc, else junk. */
    private static Optional<DriveSize> craft(String... grid) {
        return DriveCrafts.after(List.of(grid), String::isEmpty, s -> s.equals("C"), s -> s.startsWith("D"),
            s -> s.startsWith("d"), s -> Integer.parseInt(s.substring(1)),
            s -> new DriveSize(Integer.parseInt(s.substring(1)), 0), DRIVES, DISCS);
    }

    @Test
    void aCasingOrDriveTakesDiscsAnywhereInTheGrid() {
        assertEquals(Optional.of(new DriveSize(1, 0)), craft("C", "d0"));
        assertEquals(Optional.of(new DriveSize(2, 5)), craft("d2", "", "", "", "C", "", "", "", "d3"));
        // A drive keeps what it held and adds the discs.
        assertEquals(Optional.of(new DriveSize(5, 0)), craft("D4", "d0"));
        List<String> eight = new ArrayList<>(List.of("C"));
        for (int i = 0; i < 8; i++) eight.add("d0");
        assertEquals(Optional.of(new DriveSize(8, 0)), craft(eight.toArray(String[]::new)));
    }

    @Test
    void anythingElseIsNoRecipe() {
        assertEquals(Optional.empty(), craft("C"));
        assertEquals(Optional.empty(), craft("d0", "d0"));
        assertEquals(Optional.empty(), craft("C", "C", "d0"));
        assertEquals(Optional.empty(), craft("C", "D1", "d0"));
        assertEquals(Optional.empty(), craft("C", "d0", "stick"));
        List<String> nine = new ArrayList<>(List.of("C"));
        for (int i = 0; i < 9; i++) nine.add("d0");
        assertEquals(Optional.empty(), craft(nine.toArray(String[]::new)));
    }
}
