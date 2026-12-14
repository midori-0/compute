package io.github.midori0.compute.disc;

import io.github.midori0.compute.config.DiscSettings;
import org.junit.jupiter.api.Test;

import java.util.ArrayList;
import java.util.Collections;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.OptionalInt;
import java.util.Set;

import static org.junit.jupiter.api.Assertions.*;

class DiscRulesTest {
    /** Drives, by name, that still hold their disc. */
    private final Set<String> holding = new HashSet<>();

    private DiscRegistry.Claim claim(DiscRegistry<String> ids, DiscData disc, String drive) {
        return ids.claim(disc, drive, holding::contains);
    }

    @Test
    void aDiscKeepsItsIdAcrossUses() {
        DiscRegistry<String> ids = new DiscRegistry<>();
        DiscData disc = ids.issue(null);
        for (String where : new String[]{null, "drive A", null, "drive B"}) {
            DiscRegistry.Claim c = claim(ids, disc, where);
            assertFalse(c.fresh());
            assertEquals(disc.id(), c.data().id());
            disc = c.data();
        }
    }

    @Test
    void idsTheWorldNeverIssuedAreReplaced() {
        DiscRegistry<String> ids = new DiscRegistry<>();
        ids.issue(null);
        for (DiscData forged : List.of(new DiscData(5, 1), new DiscData(-3, 1), new DiscData(Integer.MAX_VALUE, 7))) {
            DiscRegistry.Claim c = claim(ids, forged, null);
            assertTrue(c.fresh(), forged.toString());
            assertNotEquals(forged.id(), c.data().id());
        }
        // A disc with no ID at all simply gets its first one.
        DiscRegistry.Claim first = claim(ids, null, null);
        assertFalse(first.fresh());
    }

    @Test
    void aCreativeCopyUsedAfterTheOriginalBecomesANewBlankDisc() {
        DiscRegistry<String> ids = new DiscRegistry<>();
        DiscData original = ids.issue(null);
        DiscData copy = original;
        original = claim(ids, original, null).data();
        DiscRegistry.Claim c = claim(ids, copy, null);
        assertTrue(c.fresh());
        assertNotEquals(original.id(), c.data().id());
        // The original still works.
        assertFalse(claim(ids, original, null).fresh());
    }

    @Test
    void whicheverCopyIsUsedFirstKeepsTheId() {
        DiscRegistry<String> ids = new DiscRegistry<>();
        DiscData a = ids.issue(null);
        DiscData b = a;
        DiscRegistry.Claim first = claim(ids, b, null);
        assertFalse(first.fresh());
        assertTrue(claim(ids, a, null).fresh());
    }

    @Test
    void aCopiedDriveCantUseTheDiscTheOriginalDriveHolds() {
        DiscRegistry<String> ids = new DiscRegistry<>();
        DiscData disc = claim(ids, ids.issue(null), "drive A").data();
        holding.add("drive A");
        // Copying the drive block copies the disc in it, stamp and all.
        DiscRegistry.Claim copied = claim(ids, disc, "drive B");
        assertTrue(copied.fresh());
        // The original drive, reloading its chunk, keeps it without rotating the stamp.
        DiscRegistry.Claim reload = claim(ids, disc, "drive A");
        assertFalse(reload.fresh());
        assertEquals(disc, reload.data());
        assertTrue(ids.isHeldBy(disc, "drive A"));
        assertFalse(ids.isHeldBy(disc, "drive B"));
    }

    @Test
    void stampsAreNonZeroAndChangeAcrossUses() {
        DiscRegistry<String> ids = new DiscRegistry<>();
        DiscData d0 = ids.issue(null);
        assertNotEquals(0L, d0.stamp());
        DiscData d1 = claim(ids, d0, null).data();
        assertNotEquals(0L, d1.stamp());
        assertNotEquals(d0.stamp(), d1.stamp());
    }

    @Test
    void aDiscTakenOutOfADriveCanGoElsewhere() {
        DiscRegistry<String> ids = new DiscRegistry<>();
        DiscData disc = claim(ids, ids.issue(null), "drive A").data();
        holding.add("drive A");
        ids.release(disc.id(), "drive A");
        holding.remove("drive A");
        DiscRegistry.Claim moved = claim(ids, disc, "drive B");
        assertFalse(moved.fresh());
        // A drive that no longer holds the disc doesn't block it either, even without a
        // release (a drive broken while its chunk saved the disc elsewhere, say).
        assertFalse(claim(ids, moved.data(), "drive C").fresh());
    }

    @Test
    void savedStateOnlyKeepsIssuedIds() {
        DiscRegistry<String> ids = new DiscRegistry<>();
        ids.restore(3, Map.of(0, new DiscRegistry.Entry<>(4, null), 7, new DiscRegistry.Entry<>(1, null)));
        assertEquals(Set.of(0), ids.entries().keySet());
        assertFalse(claim(ids, new DiscData(0, 4), null).fresh());
        assertTrue(claim(ids, new DiscData(1, 1), null).fresh());
        assertEquals(4, ids.next());
    }

    // ---- the capacity upgrade recipe ----

    private record Slot(String item, int upgrades) {
        static final Slot EMPTY = new Slot("", 0);
    }

    private static OptionalInt craft(DiscSettings settings, Slot... slots) {
        return craftIn(settings, 3, slots);
    }

    private static OptionalInt craftIn(DiscSettings settings, int width, Slot... slots) {
        return DiscUpgrades.upgradesAfter(List.of(slots), width, s -> s.item().isEmpty(), s -> s.item().equals("disc"),
            s -> s.item().equals("redstone"), Slot::upgrades, settings);
    }

    /** A 3×3 grid with the disc in the middle and the rest in any of the other slots. */
    private static Slot[] grid(int upgrades, int dust, String... others) {
        List<Slot> around = new ArrayList<>();
        for (int i = 0; i < dust; i++) around.add(new Slot("redstone", 0));
        for (String o : others) around.add(new Slot(o, 0));
        while (around.size() < 8) around.add(Slot.EMPTY);
        Collections.shuffle(around, new java.util.Random(dust * 31L + upgrades));
        around.add(4, new Slot("disc", upgrades));
        return around.toArray(Slot[]::new);
    }

    @Test
    void oneToEightDustAddOneUpgradeEach() {
        DiscSettings d = DiscSettings.DEFAULTS;
        for (int dust = 1; dust <= 8; dust++) assertEquals(OptionalInt.of(3 + dust), craft(d, grid(3, dust)));
        assertEquals(OptionalInt.empty(), craft(d, grid(3, 0)));
    }

    @Test
    void anythingElseInTheGridIsNoRecipe() {
        DiscSettings d = DiscSettings.DEFAULTS;
        assertEquals(OptionalInt.empty(), craft(d, grid(0, 2, "stick")));
        assertEquals(OptionalInt.empty(), craft(d, grid(0, 2, "disc")));
        assertEquals(OptionalInt.empty(), craft(d, new Slot("redstone", 0), Slot.EMPTY));
    }

    @Test
    void eachDustMustTouchTheDisc() {
        DiscSettings d = DiscSettings.DEFAULTS;
        Slot disc = new Slot("disc", 0), dust = new Slot("redstone", 0), none = Slot.EMPTY;
        // The disc in a corner, with dust beside, below and diagonally.
        assertEquals(OptionalInt.of(3), craft(d, disc, dust, none, dust, dust, none, none, none, none));
        // Dust across the grid from it.
        assertEquals(OptionalInt.empty(), craft(d, disc, none, none, none, none, none, none, none, dust));
        assertEquals(OptionalInt.empty(), craft(d, disc, dust, dust, none, none, none, none, none, none));
        // Minecraft trims the grid to the items: a 2×1 or 3×1 strip.
        assertEquals(OptionalInt.of(1), craftIn(d, 2, dust, disc));
        assertEquals(OptionalInt.empty(), craftIn(d, 3, dust, none, disc));
        assertEquals(OptionalInt.of(2), craftIn(d, 3, dust, disc, dust));
    }

    @Test
    void aCraftThatWouldPassTheMaximumIsNotAllowed() {
        DiscSettings d = DiscSettings.DEFAULTS;
        assertEquals(OptionalInt.of(63), craft(d, grid(55, 8)));
        assertEquals(OptionalInt.empty(), craft(d, grid(56, 8)));
        assertEquals(OptionalInt.empty(), craft(d, grid(63, 1)));
        // With upgrading turned off, no craft is allowed.
        assertEquals(OptionalInt.empty(), craft(new DiscSettings(32768, 0, 1 << 20, 5), grid(0, 1)));
    }

    // ---- ROM disc file names and sizes ----

    @Test
    void romDiscFileNamesFollowTheVmsRules() {
        for (String ok : List.of("hello.py", "lib", "a-b_c.txt", ".hidden", "con2.py")) assertTrue(RomDiscs.validName(ok), ok);
        for (String bad : List.of("", ".", "..", "con.py", "CON", "aux.txt", "com1", "lpt9.x", "trailing.",
            "a:b", "q?", "x".repeat(256))) {
            assertFalse(RomDiscs.validName(bad), bad);
        }
    }

    @Test
    void sizesReadAsPlayersExpect() {
        assertEquals("0 bytes", Sizes.format(0));
        assertEquals("1 byte", Sizes.format(1));
        assertEquals("96 KB", Sizes.format(96 * 1024));
        assertEquals("12.4 KB", Sizes.format(12_697));
        assertEquals("2 MB", Sizes.format(2 * 1024 * 1024));
    }
}
