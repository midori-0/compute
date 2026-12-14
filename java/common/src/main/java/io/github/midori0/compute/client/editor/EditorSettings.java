package io.github.midori0.compute.client.editor;

import com.google.gson.Gson;
import com.google.gson.GsonBuilder;
import com.google.gson.JsonParseException;
import io.github.midori0.compute.Compute;
import net.minecraft.Util;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.AtomicMoveNotSupportedException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicReference;

/**
 * The editor's settings on this client: the theme, the text size step, and which files
 * were open on each disc. Kept in {@code config/compute-client.json}. File contents are
 * never kept here: files live on the server.
 */
public final class EditorSettings {
    /** Discs whose open tabs are remembered; the oldest are forgotten. */
    private static final int MAX_DISCS = 100;
    private static final Gson GSON = new GsonBuilder().setPrettyPrinting().create();

    private static final class Data {
        String theme = EditorTheme.DEEPSLATE.name().toLowerCase();
        int zoom;
        LinkedHashMap<String, List<String>> tabs = new LinkedHashMap<>();
    }

    private final Path file;
    private Data data = new Data();
    private final AtomicReference<String> pendingSave = new AtomicReference<>();
    private final AtomicBoolean saving = new AtomicBoolean();

    EditorSettings(Path configDir) {
        this.file = configDir.resolve("compute-client.json");
        try {
            if (Files.exists(file)) {
                Data read = GSON.fromJson(Files.readString(file, StandardCharsets.UTF_8), Data.class);
                if (read != null) data = read;
                if (data.tabs == null) data.tabs = new LinkedHashMap<>();
            }
        } catch (IOException | JsonParseException e) {
            Compute.LOGGER.warn("Cannot read {}; using the editor's defaults", file, e);
        }
    }

    EditorTheme theme() {
        return EditorTheme.byName(data.theme);
    }

    void setTheme(EditorTheme theme) {
        data.theme = theme.name().toLowerCase();
        save();
    }

    /** Steps added to the text size, from -1 (smaller) to +3. */
    int zoom() {
        return Math.max(-1, Math.min(3, data.zoom));
    }

    void setZoom(int zoom) {
        data.zoom = Math.max(-1, Math.min(3, zoom));
        save();
    }

    /**
     * How many window pixels make one font pixel: 2 up to 1080p, 3 at 1440p, 4 at 4K,
     * plus the zoom steps.
     */
    int scale(int windowHeight) {
        int base = windowHeight <= 1200 ? 2 : windowHeight <= 1800 ? 3 : 4;
        return Math.max(1, Math.min(8, base + zoom()));
    }

    List<String> tabs(String disc) {
        List<String> t = data.tabs.get(disc);
        return t == null ? List.of() : List.copyOf(t);
    }

    void setTabs(String disc, List<String> paths) {
        data.tabs.remove(disc);
        data.tabs.put(disc, new ArrayList<>(paths));
        while (data.tabs.size() > MAX_DISCS) data.tabs.remove(data.tabs.keySet().iterator().next());
        save();
    }

    private void save() {
        pendingSave.set(GSON.toJson(data));
        if (saving.compareAndSet(false, true)) {
            Util.ioPool().execute(this::drainSaves);
        }
    }

    private void drainSaves() {
        try {
            while (true) {
                String json = pendingSave.getAndSet(null);
                if (json == null) return;
                try {
                    Files.createDirectories(file.getParent());
                    Path tmp = file.resolveSibling(file.getFileName() + ".tmp");
                    try {
                        Files.writeString(tmp, json, StandardCharsets.UTF_8);
                        try {
                            Files.move(tmp, file, StandardCopyOption.REPLACE_EXISTING, StandardCopyOption.ATOMIC_MOVE);
                        } catch (AtomicMoveNotSupportedException e) {
                            Files.move(tmp, file, StandardCopyOption.REPLACE_EXISTING);
                        }
                    } finally {
                        Files.deleteIfExists(tmp);
                    }
                } catch (IOException e) {
                    Compute.LOGGER.warn("Cannot save {}", file, e);
                }
                if (pendingSave.get() == null) return;
            }
        } finally {
            saving.set(false);
            if (pendingSave.get() != null && saving.compareAndSet(false, true)) {
                Util.ioPool().execute(this::drainSaves);
            }
        }
    }

    Map<String, List<String>> allTabs() {
        return data.tabs;
    }
}
