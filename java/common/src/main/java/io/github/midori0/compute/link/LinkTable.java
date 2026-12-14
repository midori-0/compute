package io.github.midori0.compute.link;

import io.github.midori0.compute.disc.DiscData;
import io.github.midori0.compute.disc.DiscRegistry;
import io.github.midori0.compute.parts.DriveSize;

import java.util.ArrayList;
import java.util.Collections;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;

/**
 * The world's Link Cards and links: card IDs, which computer each card is
 * linked to, and which computers accept new links. Plain data, kept by {@link LinkCards}
 * in the world's saved data, so its rules are tested on their own.
 *
 * <p>Card IDs follow the disc rules ({@link DiscRegistry}): the world issues them, and a
 * copy that another copy has been used since gets a new ID, unlinked. Cards are never in a
 * drive, so they have no holder. Links belong to the computer's ID: a computer that gets a
 * new ID has none of the old one's links.
 */
public final class LinkTable {
    private final DiscRegistry<Void> ids = new DiscRegistry<>();
    /** Card ID to the ID of the computer it is linked to. */
    private final Map<Integer, Integer> links = new HashMap<>();
    /** Reverse index: computer ID to the IDs of cards linked to it. */
    private final Map<Integer, Set<Integer>> cardsByComputer = new HashMap<>();
    private final Set<Integer> linkingOn = new HashSet<>();
    /**
     * The hard drive in each computer that has used linking, as last seen: a card opens
     * the files on that drive even when the computer isn't loaded. A computer with no
     * drive has no entry.
     */
    private final Map<Integer, Drive> drives = new HashMap<>();

    /** A hard drive, by its ID, and its size, which gives its capacity. */
    public record Drive(int id, DriveSize size) {
    }

    public DiscRegistry<Void> ids() {
        return ids;
    }

    public Map<Integer, Integer> links() {
        return Collections.unmodifiableMap(links);
    }

    public Set<Integer> linkingOn() {
        return linkingOn;
    }

    public Map<Integer, Drive> drives() {
        return drives;
    }

    /**
     * Records the drive a computer has now (null for none), if the computer uses linking.
     *
     * @return whether that changed anything
     */
    public boolean recordDrive(int computer, Drive drive) {
        if (!knows(computer)) return false;
        Drive before = drive == null ? drives.remove(computer) : drives.put(computer, drive);
        return !java.util.Objects.equals(before, drive);
    }

    /** Whether a computer has ever used linking: it has links, or accepts them. */
    public boolean knows(int computer) {
        if (linkingOn.contains(computer)) return true;
        Set<Integer> cards = cardsByComputer.get(computer);
        return cards != null && !cards.isEmpty();
    }

    /**
     * Checks a card that is being used and records the use. A card with no ID gets one; a
     * fresh one replaces an ID that wasn't the card's to keep, and has no link.
     */
    public DiscRegistry.Claim claim(DiscData card) {
        return ids.claim(card, null, holder -> false);
    }

    /** The computer card {@code card} is linked to, or {@link LinkCard#UNLINKED}. */
    public int computerOf(int card) {
        return links.getOrDefault(card, LinkCard.UNLINKED);
    }

    public boolean linkingOn(int computer) {
        return linkingOn.contains(computer);
    }

    public void setLinking(int computer, boolean on) {
        if (on) linkingOn.add(computer);
        else linkingOn.remove(computer);
    }

    /**
     * Links a card to a computer, moving it from the computer it was linked to before.
     *
     * @return the computer it was linked to before, or {@link LinkCard#UNLINKED}
     */
    public int link(int card, int computer) {
        Integer before = links.put(card, computer);
        if (before != null && before != computer) {
            Set<Integer> prev = cardsByComputer.get(before);
            if (prev != null) {
                prev.remove(card);
                if (prev.isEmpty()) cardsByComputer.remove(before);
            }
        }
        cardsByComputer.computeIfAbsent(computer, k -> new HashSet<>()).add(card);
        return before == null ? LinkCard.UNLINKED : before;
    }

    /** Removes a card's link to a computer; false if it wasn't linked to that computer. */
    public boolean remove(int computer, int card) {
        if (!links.remove(card, computer)) return false;
        Set<Integer> set = cardsByComputer.get(computer);
        if (set != null) {
            set.remove(card);
            if (set.isEmpty()) cardsByComputer.remove(computer);
        }
        return true;
    }

    /** The IDs of the cards linked to a computer, in order. */
    public List<Integer> cards(int computer) {
        Set<Integer> set = cardsByComputer.get(computer);
        if (set == null || set.isEmpty()) return List.of();
        List<Integer> out = new ArrayList<>(set);
        out.sort(null);
        return out;
    }
}
