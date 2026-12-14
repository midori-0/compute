package io.github.midori0.compute.drive;

import java.util.ArrayList;
import java.util.Collections;
import java.util.IdentityHashMap;
import java.util.Set;

/**
 * The drives burning a disc, ticked with the server rather than with their level. A level
 * with no players stops ticking its block entities after a while, but its computers keep
 * running, and one waiting on a burn would wait for ever. Server thread.
 */
public final class BurningDrives {
    private static final Set<DiscDriveBlockEntity> DRIVES = Collections.newSetFromMap(new IdentityHashMap<>());

    private BurningDrives() {
    }

    static void add(DiscDriveBlockEntity drive) {
        DRIVES.add(drive);
    }

    /** Burns for one tick. A drive unloaded meanwhile carries on when it loads again. */
    public static void tick() {
        if (DRIVES.isEmpty()) return;
        for (DiscDriveBlockEntity drive : new ArrayList<>(DRIVES)) {
            if (!drive.tickBurn()) DRIVES.remove(drive);
        }
    }

    /** Forgets every drive; the server is stopping. */
    public static void clear() {
        DRIVES.clear();
    }
}
