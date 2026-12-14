package io.github.midori0.compute.config;

import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;

import static org.junit.jupiter.api.Assertions.*;

class ServerConfigTest {
    @Test
    void tomlSubset() throws Exception {
        Map<String, Object> v = Toml.parse("""
            # comment
            top = 1
            [disc]
            base_capacity = 32_768   # trailing comment
            ratio = -1.5e2
            on = true
            name = "a \\"quoted\\" # not a comment"
            [a.b]
            c . d = 0
            """);
        assertEquals(Map.of("top", 1L, "disc.base_capacity", 32768L, "disc.ratio", -150.0,
            "disc.on", true, "disc.name", "a \"quoted\" # not a comment", "a.b.c.d", 0L), v);
    }

    @Test
    void tomlRejectsWhatItDoesNotSupport() {
        for (String bad : List.of("x", "= 1", "x = ", "x = [1, 2]", "x = {a = 1}", "x = 'single'",
            "x = \"open", "x = 1979-05-27", "x = 1__0", "x = 99999999999999999999", "[[t]]", "[t",
            "x = 1\nx = 2", "bad key = 1", "x = \"a\" b")) {
            assertThrows(Toml.ParseException.class, () -> Toml.parse(bad), bad);
        }
    }

    @Test
    void writesDefaultsWhenMissingAndReadsThemBack(@TempDir Path dir) throws Exception {
        Path file = dir.resolve("config").resolve(ServerConfig.FILE_NAME);
        List<String> warnings = new ArrayList<>();
        assertEquals(ServerConfig.DEFAULTS, ServerConfig.load(file, warnings::add));
        assertTrue(Files.readString(file).contains("base_capacity = 32768"));
        // The written file reads back as the defaults, with nothing to warn about.
        assertEquals(ServerConfig.DEFAULTS, ServerConfig.load(file, warnings::add));
        assertEquals(List.of(), warnings);
    }

    @Test
    void badValuesFallBackToTheirDefaults() {
        List<String> warnings = new ArrayList<>();
        ServerConfig c = ServerConfig.parse("""
            [disc]
            base_capacity = 10
            capacity_per_redstone = "lots"
            max_capacity = 4096
            burn_time = 1e9
            colour = "red"
            """, "", warnings::add);
        DiscSettings d = DiscSettings.DEFAULTS;
        // base_capacity is too small, so it stays at its default; max_capacity is then
        // below it and is raised to match.
        assertEquals(new DiscSettings(d.baseCapacity(), d.capacityPerRedstone(), d.baseCapacity(), d.burnSeconds()),
            c.disc());
        assertEquals(5, warnings.size(), warnings.toString());
    }

    @Test
    void readsTheDriveAndComputerSettings() {
        List<String> warnings = new ArrayList<>();
        ServerConfig c = ServerConfig.parse("""
            [drive]
            max_capacity = 1048576
            [computer]
            device_limit = 16
            batch_limit = 32
            """, "", warnings::add);
        assertEquals(new DriveSettings(1048576), c.drive());
        assertEquals(16, c.deviceLimit());
        assertEquals(32, c.batchLimit());
        assertEquals(List.of(), warnings);
        ServerConfig bad = ServerConfig.parse(
            "[computer]\ndevice_limit = 0\nbatch_limit = 0\n[drive]\nmax_capacity = 1\n", "", warnings::add);
        assertEquals(ServerConfig.DEFAULTS, bad);
        assertEquals(3, warnings.size(), warnings.toString());
    }

    @Test
    void readsTheMonitorSettingsAndKeepsWallsWithinTheirPixels() {
        List<String> warnings = new ArrayList<>();
        ServerConfig c = ServerConfig.parse(
            "[monitor]\npixels_per_block = 32\nmax_width = 16\nmax_height = 9\nview_distance = 100\n", "",
            warnings::add);
        assertEquals(new MonitorSettings(32, 16, 9, 100), c.monitor());
        assertEquals(List.of(), warnings);
        // At 128 pixels per block, 8 blocks are 1024 pixels: a wider wall can't be.
        c = ServerConfig.parse("[monitor]\npixels_per_block = 128\nmax_width = 10\n", "", warnings::add);
        assertEquals(new MonitorSettings(128, 8, 6, 64), c.monitor());
        assertEquals(1, warnings.size(), warnings.toString());
        assertTrue(warnings.getFirst().contains("using 8"), warnings.getFirst());
        warnings.clear();
        c = ServerConfig.parse("[monitor]\npixels_per_block = 8\nmax_height = 0\nview_distance = 1000\n", "",
            warnings::add);
        assertEquals(MonitorSettings.DEFAULTS, c.monitor());
        assertEquals(3, warnings.size(), warnings.toString());
    }

    @Test
    void anInvalidFileIsIgnoredAsAWhole() {
        List<String> warnings = new ArrayList<>();
        ServerConfig c = ServerConfig.parse("[disc]\nbase_capacity = 65536\nmax_capacity = [1]\n", "", warnings::add);
        assertEquals(ServerConfig.DEFAULTS, c);
        assertEquals(1, warnings.size());
        assertTrue(warnings.getFirst().contains("line 3"), warnings.getFirst());
    }

    @Test
    void capacityFollowsTheConfig() {
        DiscSettings d = DiscSettings.DEFAULTS;
        assertEquals(32768, d.capacity(0));
        assertEquals(32768 * 3, d.capacity(2));
        assertEquals(2 * 1024 * 1024, d.capacity(63));
        // More upgrades than the current config allows: capped, never above the maximum.
        assertEquals(2 * 1024 * 1024, d.capacity(500));
        assertEquals(2 * 1024 * 1024, d.capacity(Integer.MAX_VALUE));
        DiscSettings smaller = new DiscSettings(16384, 16384, 65536, 5);
        assertEquals(49152, smaller.capacity(2));
        assertEquals(65536, smaller.capacity(63));
    }

    @Test
    void upgradesAreOneToEightDustAndNeverPastTheMaximum() {
        DiscSettings d = DiscSettings.DEFAULTS;
        assertTrue(d.canUpgrade(0, 1));
        assertTrue(d.canUpgrade(0, 8));
        assertFalse(d.canUpgrade(0, 0));
        assertFalse(d.canUpgrade(0, 9));
        assertTrue(d.canUpgrade(55, 8));
        assertFalse(d.canUpgrade(56, 8));
        assertTrue(d.canUpgrade(62, 1));
        assertFalse(d.canUpgrade(63, 1));
        assertFalse(d.canUpgrade(-1, 1));
        assertFalse(new DiscSettings(32768, 0, 65536, 5).canUpgrade(0, 1));
    }
}
