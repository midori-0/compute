package io.github.midori0.compute.config;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Map;
import java.util.function.Consumer;

/**
 * The server config, {@code config/compute-server.toml}. Keys use dotted section names (such
 * as {@code disc.base_capacity}); sizes are bytes.
 *
 * <p>The file is written with its defaults and comments the first time it is missing,
 * and read again on {@code /reload}. A value that is missing, of the wrong type or out of
 * range falls back to its default with a warning; a file that isn't valid TOML is ignored
 * as a whole, also with a warning, so a typo never takes effect as something else.
 */
public record ServerConfig(DiscSettings disc, DriveSettings drive, int deviceLimit, int batchLimit,
                           MonitorSettings monitor) {
    public static final String FILE_NAME = "compute-server.toml";
    public static final int DEFAULT_DEVICE_LIMIT = 64;
    public static final int DEFAULT_BATCH_LIMIT = 256;
    public static final ServerConfig DEFAULTS = new ServerConfig(DiscSettings.DEFAULTS, DriveSettings.DEFAULTS,
        DEFAULT_DEVICE_LIMIT, DEFAULT_BATCH_LIMIT, MonitorSettings.DEFAULTS);

    /** Sanity bound on every size, so arithmetic on them can't overflow. */
    static final long MAX_SIZE = 1L << 30;
    static final double MAX_BURN_SECONDS = 600;
    /** The most devices a computer may be allowed, as many as a network can have. */
    static final int MAX_DEVICE_LIMIT = 4096;
    /** The largest batch limit; a batch must fit in one 64 KiB message anyway. */
    static final int MAX_BATCH_LIMIT = 4096;

    static final String DEFAULT_TEXT = """
        # Compute server settings. Sizes are in bytes. Changes apply after /reload.

        [disc]
        # Capacity of a freshly burned data disc.
        base_capacity = 32768
        # Capacity each redstone dust adds when a disc is upgraded in the crafting grid.
        # 0 turns upgrading off.
        capacity_per_redstone = 32768
        # The most a disc can hold. A craft that would go over it isn't allowed. A disc left
        # holding more than its capacity after a change here is read-only until enough is
        # deleted.
        max_capacity = 2097152
        # Seconds a disc drive takes to burn a music disc into a data disc (at most 600).
        burn_time = 5.0

        [drive]
        # The most a hard drive can hold. A hard drive holds the capacity of every data disc
        # combined into it, up to this. A craft that would go over it isn't allowed.
        max_capacity = 33554432

        [computer]
        # The most devices a computer may use (1 to 4096). With more on its network it can
        # use none of them.
        device_limit = 64
        # The most calls one batch() may hold (1 to 4096). The server runs a batch all at
        # once, so a larger one takes more of a tick.
        batch_limit = 256

        [monitor]
        # Pixels along each side of one monitor block (16 to 128).
        pixels_per_block = 64
        # The largest monitor wall, in blocks (1 to 64). A wall is at most 1024 pixels wide
        # and tall, so with more pixels per block fewer blocks fit.
        max_width = 10
        max_height = 6
        # How far away, in blocks, players see monitors' pictures (8 to 256).
        view_distance = 64
        """;

    /**
     * Reads the config from {@code file}, writing the defaults there first if it doesn't
     * exist. Problems are reported to {@code warn}; never throws.
     */
    public static ServerConfig load(Path file, Consumer<String> warn) {
        String text;
        try {
            if (!Files.exists(file)) {
                Files.createDirectories(file.getParent());
                Files.writeString(file, DEFAULT_TEXT, StandardCharsets.UTF_8);
                return DEFAULTS;
            }
            text = Files.readString(file, StandardCharsets.UTF_8);
        } catch (IOException e) {
            warn.accept("Cannot read " + file + " (" + e.getMessage() + "); using the defaults");
            return DEFAULTS;
        }
        return parse(text, file.getFileName() + " ", warn);
    }

    /** Reads config text; {@code where} prefixes warnings. */
    static ServerConfig parse(String text, String where, Consumer<String> warn) {
        Map<String, Object> values;
        try {
            values = Toml.parse(text);
        } catch (Toml.ParseException e) {
            warn.accept(where + e.getMessage() + "; using the defaults for every setting");
            return DEFAULTS;
        }
        Reader r = new Reader(values, where, warn);
        DiscSettings d = DiscSettings.DEFAULTS;
        long base = r.size("disc.base_capacity", d.baseCapacity(), 1024);
        long per = r.size("disc.capacity_per_redstone", d.capacityPerRedstone(), 0);
        long max = r.size("disc.max_capacity", d.maxCapacity(), 1024);
        double burn = r.seconds("disc.burn_time", d.burnSeconds());
        long driveMax = r.size("drive.max_capacity", DriveSettings.DEFAULTS.maxCapacity(), 1024);
        int deviceLimit = (int) r.number("computer.device_limit", DEFAULT_DEVICE_LIMIT, 1, MAX_DEVICE_LIMIT);
        int batchLimit = (int) r.number("computer.batch_limit", DEFAULT_BATCH_LIMIT, 1, MAX_BATCH_LIMIT);
        MonitorSettings m = MonitorSettings.DEFAULTS;
        int ppb = (int) r.number("monitor.pixels_per_block", m.pixelsPerBlock(), MonitorSettings.MIN_PIXELS_PER_BLOCK,
            MonitorSettings.MAX_PIXELS_PER_BLOCK);
        int maxWidth = r.blocks("monitor.max_width", m.maxWidth(), ppb);
        int maxHeight = r.blocks("monitor.max_height", m.maxHeight(), ppb);
        int viewDistance = (int) r.number("monitor.view_distance", m.viewDistance(), MonitorSettings.MIN_VIEW_DISTANCE,
            MonitorSettings.MAX_VIEW_DISTANCE);
        if (max < base) {
            warn.accept(where + "disc.max_capacity (" + max + ") is less than disc.base_capacity (" + base
                + "); using " + base);
            max = base;
        }
        for (String key : values.keySet()) {
            if (!r.known(key)) warn.accept(where + "unknown setting '" + key + "' ignored");
        }
        return new ServerConfig(new DiscSettings(base, per, max, burn), new DriveSettings(driveMax), deviceLimit,
            batchLimit, new MonitorSettings(ppb, maxWidth, maxHeight, viewDistance));
    }

    private record Reader(Map<String, Object> values, String where, Consumer<String> warn) {
        static final java.util.Set<String> KNOWN = java.util.Set.of(
            "disc.base_capacity", "disc.capacity_per_redstone", "disc.max_capacity", "disc.burn_time",
            "drive.max_capacity", "computer.device_limit", "computer.batch_limit", "monitor.pixels_per_block",
            "monitor.max_width", "monitor.max_height", "monitor.view_distance");

        boolean known(String key) {
            return KNOWN.contains(key);
        }

        long size(String key, long fallback, long min) {
            Object v = values.get(key);
            if (v == null) return fallback;
            if (v instanceof Long n && n >= min && n <= MAX_SIZE) return n;
            warn.accept(where + key + " must be a whole number of bytes from " + min + " to " + MAX_SIZE
                + "; using " + fallback);
            return fallback;
        }

        long number(String key, long fallback, long min, long max) {
            Object v = values.get(key);
            if (v == null) return fallback;
            if (v instanceof Long n && n >= min && n <= max) return n;
            warn.accept(where + key + " must be a whole number from " + min + " to " + max + "; using " + fallback);
            return fallback;
        }

        /**
         * A wall's side in blocks: 1 to {@link MonitorSettings#MAX_BLOCKS}, and no more than
         * fit in {@link MonitorSettings#MAX_PIXELS} at {@code pixelsPerBlock}.
         */
        int blocks(String key, int fallback, int pixelsPerBlock) {
            int fit = MonitorSettings.blocksThatFit(pixelsPerBlock);
            int n = (int) number(key, fallback, 1, MonitorSettings.MAX_BLOCKS);
            if (n <= fit) return n;
            // Only a value set in the file can be said to be too large; a default that doesn't
            // fit follows the pixels per block quietly.
            if (values.containsKey(key)) {
                warn.accept(where + key + " is " + n + " blocks, more than fit in " + MonitorSettings.MAX_PIXELS
                    + " pixels at " + pixelsPerBlock + " pixels per block; using " + fit);
            }
            return fit;
        }

        double seconds(String key, double fallback) {
            Object v = values.get(key);
            if (v == null) return fallback;
            double s = v instanceof Long n ? n : v instanceof Double f ? f : -1;
            if (s >= 0 && s <= MAX_BURN_SECONDS) return s;
            warn.accept(where + key + " must be a number of seconds from 0 to " + (int) MAX_BURN_SECONDS
                + "; using " + fallback);
            return fallback;
        }
    }
}
