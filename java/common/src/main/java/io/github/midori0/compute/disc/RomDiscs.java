package io.github.midori0.compute.disc;

import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import io.github.midori0.compute.config.DiscSettings;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.server.packs.resources.Resource;
import net.minecraft.server.packs.resources.ResourceManager;

import java.io.IOException;
import java.io.InputStream;
import java.io.Reader;
import java.nio.charset.StandardCharsets;
import java.nio.file.AtomicMoveNotSupportedException;
import java.nio.file.DirectoryStream;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
import java.util.Comparator;
import java.util.HashMap;
import java.util.HashSet;
import java.util.HexFormat;
import java.util.LinkedHashMap;
import java.util.Locale;
import java.util.Map;
import java.util.Optional;
import java.util.Set;
import java.util.TreeMap;
import java.util.UUID;
import java.util.function.Consumer;
import java.util.stream.Stream;

/**
 * Read-only ROM discs from data packs: {@code data/<namespace>/compute/discs/<name>/}
 * holds {@code disc.json} ({@code {"label": "Mining Tools", "look": "minecraft:music_disc_cat"}})
 * and the disc's files under {@code files/}.
 *
 * <p>The VM serves files from directories, so each disc's files are copied out of the
 * data pack into a directory named by a hash of its contents. Discs with the same files
 * share one copy, and a changed disc gets a new one, so no copy is ever rewritten while the
 * VM might be reading it. This runs while data packs load, off the server thread.
 */
public final class RomDiscs {
    static final String ROOT = "compute/discs";
    /** Files and directories each cost this much toward the disc's size, as on any disc. */
    static final long ENTRY_COST = 512;

    /** A loaded ROM disc: what clients see, and where its files are. */
    public record RomDisc(RomDiscInfo info, Path dir, long size) {
    }

    private RomDiscs() {
    }

    /**
     * Loads every ROM disc in {@code manager}, copying files under {@code cacheDir}.
     * Problems are reported to {@code warn}, and a disc with any problem is left out.
     */
    public static Map<ResourceLocation, RomDisc> load(ResourceManager manager, DiscSettings settings, Path cacheDir,
                                                      Consumer<String> warn) {
        Map<ResourceLocation, Map<String, Resource>> found = new TreeMap<>();
        manager.listResources(ROOT, path -> true).forEach((loc, resource) -> {
            String rest = loc.getPath().substring(ROOT.length() + 1);
            int slash = rest.indexOf('/');
            if (slash <= 0) return;
            ResourceLocation id = ResourceLocation.fromNamespaceAndPath(loc.getNamespace(), rest.substring(0, slash));
            found.computeIfAbsent(id, k -> new TreeMap<>()).put(rest.substring(slash + 1), resource);
        });
        Map<ResourceLocation, RomDisc> discs = new LinkedHashMap<>();
        for (var e : found.entrySet()) {
            try {
                discs.put(e.getKey(), loadOne(e.getKey(), e.getValue(), settings, cacheDir));
            } catch (IOException | RuntimeException ex) {
                warn.accept("ROM disc " + e.getKey() + " left out: " + ex.getMessage());
            }
        }
        return discs;
    }

    private static RomDisc loadOne(ResourceLocation id, Map<String, Resource> resources, DiscSettings settings,
                                   Path cacheDir) throws IOException {
        Resource meta = resources.get("disc.json");
        if (meta == null) throw new IOException("it has no disc.json");
        JsonObject json;
        try (Reader reader = meta.openAsReader()) {
            JsonElement parsed = JsonParser.parseReader(reader);
            if (!parsed.isJsonObject()) throw new IOException("disc.json is not an object");
            json = parsed.getAsJsonObject();
        }
        String label = json.has("label") ? json.get("label").getAsString().strip() : "";
        if (label.isEmpty() || label.length() > DataDiscItem.MAX_LABEL) {
            throw new IOException("its label must be 1 to " + DataDiscItem.MAX_LABEL + " characters");
        }
        Optional<ResourceLocation> look = Optional.empty();
        if (json.has("look")) {
            ResourceLocation item = ResourceLocation.tryParse(json.get("look").getAsString());
            if (item == null || !BuiltInRegistries.ITEM.containsKey(item)) {
                throw new IOException("its look '" + json.get("look").getAsString() + "' is not an item");
            }
            look = Optional.of(item);
        }

        // Files, by their path on the disc, in a fixed order for the hash.
        Map<String, byte[]> files = new TreeMap<>();
        Set<String> dirs = new HashSet<>();
        long size = 0;
        for (var r : resources.entrySet()) {
            if (!r.getKey().startsWith("files/")) continue;
            String path = r.getKey().substring("files/".length());
            for (String part : path.split("/")) {
                if (!validName(part)) throw new IOException("'" + path + "' has a name no disc can hold");
            }
            byte[] data;
            try (InputStream in = r.getValue().open()) {
                data = in.readNBytes((int) Math.min(Integer.MAX_VALUE - 8, settings.maxCapacity() + 1));
            }
            files.put(path, data);
            for (int i = path.indexOf('/'); i >= 0; i = path.indexOf('/', i + 1)) dirs.add(path.substring(0, i));
            size += data.length + ENTRY_COST;
            if (size > settings.maxCapacity()) break;
        }
        size += dirs.size() * ENTRY_COST;
        if (size > settings.maxCapacity()) {
            throw new IOException("its files take more than disc.max_capacity (" + Sizes.format(settings.maxCapacity()) + ")");
        }
        Path dir = cacheDir.resolve(hash(files));
        if (!Files.isDirectory(dir)) extract(files, dir);
        return new RomDisc(new RomDiscInfo(id, label, look), dir, size);
    }

    /** The names the VM's filesystem accepts on every host (its {@code check_name}). */
    static boolean validName(String name) {
        if (name.isEmpty() || name.equals(".") || name.equals("..") || name.length() > 255) return false;
        if (name.endsWith(".") || name.endsWith(" ")) return false;
        for (char c : name.toCharArray()) {
            if (c < ' ' || "\\:*?\"<>|".indexOf(c) >= 0) return false;
        }
        String stem = name.split("\\.", -1)[0].toUpperCase(Locale.ROOT);
        return !(Set.of("CON", "PRN", "AUX", "NUL").contains(stem) || stem.matches("(COM|LPT)[1-9]"));
    }

    private static String hash(Map<String, byte[]> files) {
        try {
            MessageDigest sha = MessageDigest.getInstance("SHA-256");
            for (var f : files.entrySet()) {
                byte[] name = f.getKey().getBytes(StandardCharsets.UTF_8);
                sha.update(intBytes(name.length));
                sha.update(name);
                sha.update(intBytes(f.getValue().length));
                sha.update(f.getValue());
            }
            return HexFormat.of().formatHex(sha.digest()).substring(0, 24);
        } catch (NoSuchAlgorithmException e) {
            throw new IllegalStateException("SHA-256 is always available", e);
        }
    }

    private static byte[] intBytes(int n) {
        return new byte[]{(byte) (n >>> 24), (byte) (n >>> 16), (byte) (n >>> 8), (byte) n};
    }

    /** Writes the files beside {@code dir} and moves them into place in one step. */
    private static void extract(Map<String, byte[]> files, Path dir) throws IOException {
        Files.createDirectories(dir.getParent());
        Path tmp = dir.resolveSibling(dir.getFileName() + ".tmp-" + UUID.randomUUID());
        try {
            Files.createDirectories(tmp);
            for (var f : files.entrySet()) {
                Path target = tmp.resolve(f.getKey());
                Files.createDirectories(target.getParent());
                Files.write(target, f.getValue());
            }
            try {
                Files.move(tmp, dir, StandardCopyOption.ATOMIC_MOVE);
            } catch (AtomicMoveNotSupportedException e) {
                Files.move(tmp, dir);
            }
        } catch (IOException e) {
            deleteTree(tmp);
            // Another server sharing this directory may have written the same copy first.
            if (!Files.isDirectory(dir)) throw e;
        }
    }

    /**
     * Deletes copies no loaded ROM disc uses any more, and stale leftovers of failed copies.
     * Must only be called after {@code discs} is active and running computers have received
     * updated device mounts.
     */
    public static void removeUnused(Path cacheDir, Map<ResourceLocation, RomDisc> discs, Consumer<String> warn) {
        if (!Files.isDirectory(cacheDir)) return;
        Set<Path> used = new HashSet<>();
        discs.values().forEach(d -> used.add(d.dir().getFileName()));
        long staleCutoff = System.currentTimeMillis() - 5L * 60_000L;
        try (DirectoryStream<Path> entries = Files.newDirectoryStream(cacheDir)) {
            for (Path p : entries) {
                Path name = p.getFileName();
                if (used.contains(name)) continue;
                // Skip temp directories that a concurrent prepare() may still be populating.
                if (name.toString().contains(".tmp-")) {
                    try {
                        if (Files.getLastModifiedTime(p).toMillis() > staleCutoff) continue;
                    } catch (IOException ignored) {
                        continue;
                    }
                }
                deleteTree(p);
            }
        } catch (IOException e) {
            warn.accept("Cannot clean up old ROM disc copies in " + cacheDir + ": " + e.getMessage());
        }
    }

    private static void deleteTree(Path root) {
        if (!Files.exists(root)) return;
        try (Stream<Path> paths = Files.walk(root)) {
            paths.sorted(Comparator.reverseOrder()).forEach(p -> {
                try {
                    Files.deleteIfExists(p);
                } catch (IOException ignored) {
                    // Retried at the next load.
                }
            });
        } catch (IOException ignored) {
            // Retried at the next load.
        }
    }

    /** Only what clients need of each disc. */
    public static Map<ResourceLocation, RomDiscInfo> infos(Map<ResourceLocation, RomDisc> discs) {
        Map<ResourceLocation, RomDiscInfo> out = new HashMap<>();
        discs.forEach((id, d) -> out.put(id, d.info()));
        return out;
    }
}
