package io.github.midori0.compute.programmer;

import io.github.midori0.compute.bridge.Values;
import io.github.midori0.compute.parts.ComputerSpecs;
import io.github.midori0.compute.programmer.ProgrammerChecks.DiscRef;
import io.github.midori0.compute.programmer.ProgrammerProtocol.Invalid;
import org.junit.jupiter.api.Test;

import java.util.Arrays;
import java.util.List;

import static org.junit.jupiter.api.Assertions.*;

class ProgrammerRequestsTest {
    private static byte[] body(Object... items) {
        return Values.encode(Arrays.asList(items));
    }

    @Test
    void wellFormedRequestsPass() throws Invalid {
        assertEquals("tree", ProgrammerProtocol.parse(body("tree")).op());
        assertFalse(ProgrammerProtocol.parse(body("read", "/a.py")).writes());
        assertTrue(ProgrammerProtocol.parse(body("write", "/a.py", new byte[ProgrammerProtocol.MAX_FILE])).writes());
        assertTrue(ProgrammerProtocol.parse(body("rename", "a", "b")).writes());
        assertTrue(ProgrammerProtocol.parse(body("mkdir", "lib")).writes());
        assertTrue(ProgrammerProtocol.parse(body("delete", "lib")).writes());
    }

    @Test
    void malformedAndHostileRequestsAreRefused() {
        List<byte[]> bad = List.of(
            new byte[]{9, 9, 9},                                          // not an encoding
            Values.encode("tree"),                                      // not a list
            body(),                                                       // no op
            body(42L),                                                    // op not a string
            body("format"),                                               // unknown op
            body("tree", "extra"),                                        // too many arguments
            body("read"),                                                 // too few
            body("read", 5L),                                             // wrong type
            body("write", "/a.py", "text, not bytes"),
            body("write", "/a.py", new byte[ProgrammerProtocol.MAX_FILE + 1]),  // file too large
            body("read", ""),                                             // empty path
            body("read", "a\0b"),                                         // NUL in a path
            body("read", "x".repeat(ProgrammerProtocol.MAX_PATH + 1)),    // path too long
            new byte[ProgrammerProtocol.MAX_REQUEST + 1]);                // oversized message
        for (byte[] b : bad) assertThrows(Invalid.class, () -> ProgrammerProtocol.parse(b));
    }

    @Test
    void onlyTheHeldProgrammerWithTheSameDiscMayUseTheSession() {
        DiscRef disc = DiscRef.data(12, 5);
        assertNull(ProgrammerChecks.check(true, DiscRef.data(12, 5), disc, true));
        // Not holding a Programmer in that hand any more.
        assertEquals(ProgrammerChecks.NOT_HOLDING, ProgrammerChecks.check(false, disc, disc, false));
        // The disc was taken out, swapped for another, or used elsewhere since.
        assertEquals(ProgrammerChecks.DISC_CHANGED, ProgrammerChecks.check(true, null, disc, false));
        assertEquals(ProgrammerChecks.DISC_CHANGED, ProgrammerChecks.check(true, DiscRef.data(13, 5), disc, false));
        assertEquals(ProgrammerChecks.DISC_CHANGED, ProgrammerChecks.check(true, DiscRef.data(12, 6), disc, false));
        assertEquals(ProgrammerChecks.DISC_CHANGED, ProgrammerChecks.check(true, DiscRef.rom("a:b"), disc, false));
        // ROM discs can be read but never written.
        DiscRef rom = DiscRef.rom("pack:tools");
        assertNull(ProgrammerChecks.check(true, DiscRef.rom("pack:tools"), rom, false));
        assertEquals(ProgrammerChecks.READ_ONLY, ProgrammerChecks.check(true, rom, rom, true));
    }

    @Test
    void aLinkCardsSessionNeedsTheSameCardStillLinked() {
        DiscRef card = DiscRef.card(7, 3);
        assertNull(ProgrammerChecks.check(true, DiscRef.card(7, 3), card, true));
        // A data disc with the same ID is a different thing in the slot.
        assertEquals(ProgrammerChecks.DISC_CHANGED, ProgrammerChecks.check(true, DiscRef.data(7, 3), card, false));
        assertEquals(ProgrammerChecks.DISC_CHANGED, ProgrammerChecks.check(true, DiscRef.card(7, 4), card, false));
        // The computer removed the link, or the card was linked elsewhere since.
        assertNull(ProgrammerChecks.checkLink(7, 12, 12));
        assertEquals("Link Card #7's link to Computer 12 was removed. Link it again to use it.",
            ProgrammerChecks.checkLink(7, -1, 12));
        assertNotNull(ProgrammerChecks.checkLink(7, 15, 12));
    }

    @Test
    void runAndStopNeedTheComputerPlacedLoadedAndNear() {
        assertNull(ProgrammerChecks.unreachable(12, ProgrammerChecks.Place.IN_RANGE));
        assertEquals("Computer 12 isn't placed", ProgrammerChecks.unreachable(12, ProgrammerChecks.Place.NOT_PLACED));
        assertEquals("Computer 12 isn't loaded", ProgrammerChecks.unreachable(12, ProgrammerChecks.Place.NOT_LOADED));
        assertEquals("Computer 12 is more than 128 blocks away.",
            ProgrammerChecks.unreachable(12, ProgrammerChecks.Place.OUT_OF_RANGE));
    }

    @Test
    void theStatusBarSaysWhatTheComputerIsDoing() {
        var near = ProgrammerChecks.Place.IN_RANGE;
        assertEquals("Computer 12 is not loaded", ProgrammerChecks.state(12, ProgrammerChecks.Place.NOT_LOADED, true, true, null));
        assertEquals("Computer 12 isn't placed", ProgrammerChecks.state(12, ProgrammerChecks.Place.NOT_PLACED, false, false, null));
        assertEquals("Computer 12 is off", ProgrammerChecks.state(12, near, false, false, null));
        assertEquals("Computer 12 is starting", ProgrammerChecks.state(12, near, true, false, null));
        assertEquals("Computer 12 is at the terminal", ProgrammerChecks.state(12, near, true, true, null));
        assertEquals("Computer 12 is running chart.py",
            ProgrammerChecks.state(12, ProgrammerChecks.Place.OUT_OF_RANGE, true, false, "/games/chart.py"));
    }

    @Test
    void aLinkCardsSessionNeedsTheSameDriveInItsComputer() {
        assertNull(ProgrammerChecks.checkDrive(12, 3, 3));
        assertEquals("Computer 12 has no hard drive.", ProgrammerChecks.checkDrive(12, -1, 3));
        assertEquals("Computer 12 has a different hard drive now. Open the editor again.",
            ProgrammerChecks.checkDrive(12, 4, 3));
    }

    @Test
    void runSaysWhichPartsAComputerNeeds() {
        assertEquals("Computer 12 needs memory to turn on.",
            ProgrammerChecks.needsParts(12, java.util.EnumSet.of(ComputerSpecs.Part.MEMORY)));
        assertEquals("Computer 12 needs a hard drive and a graphics card to turn on.", ProgrammerChecks.needsParts(12,
            java.util.EnumSet.of(ComputerSpecs.Part.HARD_DRIVE, ComputerSpecs.Part.GRAPHICS_CARD)));
        assertEquals("Computer 12 needs a hard drive, memory and a graphics card to turn on.",
            ProgrammerChecks.needsParts(12, java.util.EnumSet.allOf(ComputerSpecs.Part.class)));
    }

    @Test
    void runIsRefusedWhileAProgramRuns() {
        assertNull(ProgrammerChecks.refuseRun(12, null));
        assertEquals("Computer 12 is running chart.py. Press Stop first.", ProgrammerChecks.refuseRun(12, "/chart.py"));
    }

    @Test
    void longTitlesAndStatesAreCutToFitTheirPayloads() {
        String title = "Computer 12 · " + "\uD83D\uDE00".repeat(32);
        assertEquals(title, io.github.midori0.compute.network.ProgrammerOpenPayload.fit(title));
        String longTitle = "x".repeat(500);
        assertEquals(io.github.midori0.compute.network.ProgrammerOpenPayload.MAX_TITLE,
            io.github.midori0.compute.network.ProgrammerOpenPayload.fit(longTitle).length());
        String state = ProgrammerChecks.state(12, ProgrammerChecks.Place.IN_RANGE, true, false, "/" + "a".repeat(255) + ".py");
        assertTrue(io.github.midori0.compute.network.ProgrammerStatusPayload.fit(state).length()
            <= io.github.midori0.compute.network.ProgrammerStatusPayload.MAX_TEXT);
    }

    @Test
    void partsReassembleInOrder() throws Invalid {
        byte[] whole = new byte[ProgrammerProtocol.MAX_FILE + 100];
        for (int i = 0; i < whole.length; i++) whole[i] = (byte) i;
        List<byte[]> parts = ProgrammerProtocol.split(whole);
        assertEquals(3, parts.size());
        var a = new ProgrammerProtocol.Assembler(ProgrammerProtocol.MAX_REQUEST);
        byte[] out = null;
        for (int i = 0; i < parts.size(); i++) out = a.add(7, i, i == parts.size() - 1, parts.get(i));
        assertArrayEquals(whole, out);
        // An empty message is one empty part.
        assertEquals(1, ProgrammerProtocol.split(new byte[0]).size());
        assertArrayEquals(new byte[0], a.add(8, 0, true, new byte[0]));
    }

    @Test
    void partsOutOfOrderOrTooLargeAreRefused() throws Invalid {
        var a = new ProgrammerProtocol.Assembler(ProgrammerProtocol.MAX_REQUEST);
        assertThrows(Invalid.class, () -> a.add(1, 1, true, new byte[1]));        // starts mid-way
        assertNull(a.add(2, 0, false, new byte[10]));
        assertThrows(Invalid.class, () -> a.add(3, 1, true, new byte[1]));        // another request's part
        assertNull(a.add(4, 0, false, new byte[10]));
        assertThrows(Invalid.class, () -> a.add(4, 2, true, new byte[1]));        // skips a part
        assertThrows(Invalid.class, () -> a.add(5, 0, true, new byte[ProgrammerProtocol.CHUNK + 1]));
        // More than the largest request, in parts each small enough.
        assertThrows(Invalid.class, () -> {
            for (int i = 0; ; i++) a.add(6, i, false, new byte[ProgrammerProtocol.CHUNK]);
        });
        // After a refusal, a new message starts cleanly.
        assertArrayEquals(new byte[]{1}, a.add(9, 0, true, new byte[]{1}));
    }
}
