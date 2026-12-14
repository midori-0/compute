package io.github.midori0.compute.link;

import io.github.midori0.compute.disc.DiscData;
import io.github.midori0.compute.disc.DiscRegistry;
import io.github.midori0.compute.parts.DriveSize;
import org.junit.jupiter.api.Test;

import java.util.List;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;

class LinkTableTest {
    @Test
    void aCardGetsItsIdAtItsFirstUseAndKeepsIt() {
        LinkTable t = new LinkTable();
        DiscRegistry.Claim first = t.claim(null);
        assertFalse(first.fresh());
        DiscRegistry.Claim again = t.claim(first.data());
        assertEquals(first.data().id(), again.data().id());
        assertFalse(again.fresh());
        // An ID the world never issued is not the card's to keep.
        assertTrue(t.claim(new DiscData(99, 1)).fresh());
    }

    @Test
    void aCopyUsedAfterTheOriginalBecomesANewUnlinkedCard() {
        LinkTable t = new LinkTable();
        DiscData original = t.claim(null).data();
        t.link(original.id(), 12);
        DiscData copy = original;
        DiscData used = t.claim(original).data();
        DiscRegistry.Claim copied = t.claim(copy);
        assertTrue(copied.fresh());
        assertNotEquals(original.id(), copied.data().id());
        assertEquals(LinkCard.UNLINKED, t.computerOf(copied.data().id()));
        assertEquals(12, t.computerOf(used.id()));
    }

    @Test
    void linkingMovesACardAndRemovingOnlyWorksForItsComputer() {
        LinkTable t = new LinkTable();
        assertEquals(LinkCard.UNLINKED, t.link(7, 12));
        t.link(3, 12);
        t.link(9, 15);
        assertEquals(List.of(3, 7), t.cards(12));
        // Linking a card to another computer moves it.
        assertEquals(12, t.link(7, 15));
        assertEquals(List.of(3), t.cards(12));
        assertEquals(List.of(7, 9), t.cards(15));
        assertFalse(t.remove(12, 7));
        assertTrue(t.remove(15, 7));
        assertEquals(LinkCard.UNLINKED, t.computerOf(7));
        assertEquals(List.of(9), t.cards(15));
    }

    @Test
    void aCardCarriesAnyComputerLabelOverTheNetwork() {
        // Computer labels are up to 32 characters, which can be 64 UTF-16 units.
        String label = "\uD83D\uDE00".repeat(32);
        LinkCard card = new LinkCard(7, 3, 12, java.util.Optional.of(label));
        io.netty.buffer.ByteBuf buf = io.netty.buffer.Unpooled.buffer();
        LinkCard.STREAM_CODEC.encode(buf, card);
        assertEquals(card, LinkCard.STREAM_CODEC.decode(buf));
        LinkCard unlinked = new LinkCard(8, 1, LinkCard.UNLINKED, java.util.Optional.empty());
        buf.clear();
        LinkCard.STREAM_CODEC.encode(buf, unlinked);
        assertEquals(unlinked, LinkCard.STREAM_CODEC.decode(buf));
        assertFalse(unlinked.linked());
    }

    @Test
    void linksAndLinkingBelongToTheComputersId() {
        LinkTable t = new LinkTable();
        assertFalse(t.linkingOn(12));
        t.setLinking(12, true);
        t.link(7, 12);
        assertTrue(t.linkingOn(12));
        // A computer with another ID (a creative copy given a new one) has none of them.
        assertFalse(t.linkingOn(13));
        assertEquals(List.of(), t.cards(13));
        t.setLinking(12, false);
        assertFalse(t.linkingOn(12));
        assertEquals(List.of(7), t.cards(12), "turning linking off keeps the links");
    }

    @Test
    void drivesAreRecordedOnlyForComputersThatUseLinking() {
        LinkTable t = new LinkTable();
        LinkTable.Drive drive = new LinkTable.Drive(4, new DriveSize(2, 0));
        assertFalse(t.recordDrive(7, drive));
        assertEquals(java.util.Map.of(), t.drives());
        t.setLinking(7, true);
        assertTrue(t.recordDrive(7, drive));
        assertFalse(t.recordDrive(7, drive));
        assertEquals(drive, t.drives().get(7));
        // Taking the drive out forgets it: a card then has no files to open.
        assertTrue(t.recordDrive(7, null));
        assertEquals(java.util.Map.of(), t.drives());
    }

    @Test
    void reverseIndexStaysConsistentAcrossLinksAndRemovals() {
        LinkTable t = new LinkTable();
        assertFalse(t.knows(10));
        t.link(100, 10);
        t.link(50, 10);
        t.link(200, 20);
        assertTrue(t.knows(10));
        assertTrue(t.knows(20));
        assertEquals(List.of(50, 100), t.cards(10));
        assertEquals(List.of(200), t.cards(20));

        // Re-linking 100 from 10 to 20 updates both computers' reverse sets.
        assertEquals(10, t.link(100, 20));
        assertEquals(List.of(50), t.cards(10));
        assertEquals(List.of(100, 200), t.cards(20));

        // Removing the last card from computer 10 clears knows(10) when linkingOn is false.
        assertTrue(t.remove(10, 50));
        assertEquals(List.of(), t.cards(10));
        assertFalse(t.knows(10));
    }
}
