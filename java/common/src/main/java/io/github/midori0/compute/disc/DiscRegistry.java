package io.github.midori0.compute.disc;

import java.security.SecureRandom;
import java.util.HashMap;
import java.util.Map;
import java.util.Objects;
import java.util.function.Predicate;

/**
 * The rules for disc IDs, the same as computers': the world issues each
 * ID, and an item can't keep an ID it was never issued or one that another copy is using.
 *
 * <p>Items can be copied in creative mode, and unlike a placed computer an item has no
 * place the server can look it up. So each disc also carries a <em>stamp</em> that
 * changes every time the disc is used (put in a drive or a Programmer, or opened in the
 * editor). The registry keeps the current stamp: a copy made before the last use still
 * has the old one, and is turned into a new, blank disc the next time it is used. A disc
 * in a drive also records that drive, so a copy of the drive block (which copies the disc
 * in it) can't use the disc while the original drive still holds it.
 *
 * <p>Plain data, kept by {@link DiscIds} in the world's saved data; {@code H} is how a
 * drive is identified (a position in the world).
 *
 * @param <H> a holder's identity
 */
public final class DiscRegistry<H> {
    private static final SecureRandom RANDOM = new SecureRandom();

    /** What the world knows about an issued ID. {@code holder} is null unless a drive holds it. */
    public record Entry<H>(long stamp, H holder) {
    }

    /**
     * What a disc must carry after a claim.
     *
     * @param fresh whether it had to get a new ID: its old one wasn't its to keep, so it is
     *              now a different, blank disc
     */
    public record Claim(DiscData data, boolean fresh) {
    }

    private int next;
    private final Map<Integer, Entry<H>> entries = new HashMap<>();

    public int next() {
        return next;
    }

    public Map<Integer, Entry<H>> entries() {
        return entries;
    }

    /** Restores saved state. */
    public void restore(int next, Map<Integer, Entry<H>> saved) {
        this.next = next;
        entries.clear();
        saved.forEach((id, e) -> {
            if (id >= 0 && id < next) entries.put(id, e);
        });
    }

    /** A new ID, held by {@code holder} (null when not in a drive). */
    public DiscData issue(H holder) {
        int id = next++;
        long stamp = nextStamp(0L);
        entries.put(id, new Entry<>(stamp, holder));
        return new DiscData(id, stamp);
    }

    /** Whether {@code disc} is already recorded with its current stamp as held by {@code holder}. */
    public boolean isHeldBy(DiscData disc, H holder) {
        if (disc == null || holder == null) return false;
        Entry<H> entry = entries.get(disc.id());
        return entry != null && entry.stamp() == disc.stamp() && holder.equals(entry.holder());
    }

    /**
     * Checks a disc that is being used, and records the use.
     *
     * @param disc       what the item carries, or null if it never had an ID
     * @param holder     the drive it is going into, or null (a Programmer)
     * @param stillHolds whether a drive the registry knows of still holds this ID (or is
     *                   in an unloaded chunk, which counts as holding it)
     */
    public Claim claim(DiscData disc, H holder, Predicate<H> stillHolds) {
        if (disc == null || disc.id() < 0 || disc.id() >= next) return new Claim(issue(holder), disc != null);
        Entry<H> entry = entries.get(disc.id());
        boolean stale = entry == null || entry.stamp() != disc.stamp();
        boolean heldElsewhere = entry != null && entry.holder() != null && !Objects.equals(entry.holder(), holder)
            && stillHolds.test(entry.holder());
        if (stale || heldElsewhere) return new Claim(issue(holder), true);
        if (holder != null && holder.equals(entry.holder())) return new Claim(disc, false);
        long stamp = nextStamp(entry.stamp());
        entries.put(disc.id(), new Entry<>(stamp, holder));
        return new Claim(new DiscData(disc.id(), stamp), false);
    }

    private static long nextStamp(long previous) {
        long stamp;
        do {
            stamp = RANDOM.nextLong();
        } while (stamp == 0L || stamp == previous);
        return stamp;
    }

    /** Records that the drive {@code holder} no longer holds disc {@code id}. */
    public void release(int id, H holder) {
        Entry<H> entry = entries.get(id);
        if (entry != null && holder != null && holder.equals(entry.holder())) {
            entries.put(id, new Entry<>(entry.stamp(), null));
        }
    }
}
