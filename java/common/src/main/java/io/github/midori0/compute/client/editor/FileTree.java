package io.github.midori0.compute.client.editor;

import java.util.ArrayList;
import java.util.Collections;
import java.util.Comparator;
import java.util.HashSet;
import java.util.List;
import java.util.Set;

/**
 * The disc's files as the tree shows them: folders first, then files, each by name, with
 * folders opened and closed by the player. Built from the server's listing.
 */
public final class FileTree {
    /** A file or folder; {@code depth} counts folders above it. */
    public record Node(String path, String name, boolean folder, long size, int depth) {
    }

    private final List<Node> all = new ArrayList<>();
    private final Set<String> open = new HashSet<>();
    private boolean truncated;
    private List<Node> visibleCache;

    /** Replaces the listing: {@code [[path, is_dir, size], ...]} as the server sends it. */
    public void set(List<?> entries, boolean truncated) {
        all.clear();
        for (Object o : entries) {
            if (o instanceof List<?> e && e.size() == 3 && e.get(0) instanceof String path && path.startsWith("/")
                && e.get(1) instanceof Boolean folder && e.get(2) instanceof Long size) {
                String name = path.substring(path.lastIndexOf('/') + 1);
                int depth = (int) path.chars().filter(c -> c == '/').count() - 1;
                all.add(new Node(path, name, folder, size, depth));
            }
        }
        // Folders first, then files, by name, within each folder.
        all.sort(Comparator.comparing(FileTree::sortKey));
        this.truncated = truncated;
        this.visibleCache = null;
    }

    /**
     * Sorts depth first: each part of the path, folders before files at each level, by
     * name. The NUL after each part keeps a folder's contents right after it.
     */
    private static String sortKey(Node n) {
        String[] parts = n.path().substring(1).split("/");
        StringBuilder key = new StringBuilder();
        for (int i = 0; i < parts.length; i++) {
            boolean folder = i < parts.length - 1 || n.folder();
            key.append(folder ? '0' : '1').append(parts[i].toLowerCase()).append('\u0000');
        }
        return key.toString();
    }

    public boolean truncated() {
        return truncated;
    }

    public List<Node> all() {
        return all;
    }

    public boolean isOpen(String folder) {
        return open.contains(folder);
    }

    public void toggle(String folder) {
        if (!open.remove(folder)) open.add(folder);
        visibleCache = null;
    }

    /** Opens every folder above {@code path}, so it shows. */
    public void reveal(String path) {
        boolean changed = false;
        for (int i = path.indexOf('/', 1); i > 0; i = path.indexOf('/', i + 1)) {
            if (open.add(path.substring(0, i))) changed = true;
        }
        if (changed) visibleCache = null;
    }

    /** The rows that show: everything whose folders are all open. */
    public List<Node> visible() {
        if (visibleCache != null) return visibleCache;
        List<Node> out = new ArrayList<>();
        for (Node n : all) {
            String parent = n.path().substring(0, n.path().lastIndexOf('/'));
            boolean shown = true;
            for (String p = parent; !p.isEmpty(); p = p.substring(0, p.lastIndexOf('/'))) {
                if (!open.contains(p)) {
                    shown = false;
                    break;
                }
            }
            if (shown) out.add(n);
        }
        visibleCache = Collections.unmodifiableList(out);
        return visibleCache;
    }

    public Node find(String path) {
        for (Node n : all) if (n.path().equals(path)) return n;
        return null;
    }

    /**
     * The importable module names of the Python files, for completion. On a computer
     * ({@code computer}), {@code /rom} is the ROM: its libraries are imported by their own
     * names (such as {@code screen}), which completion already knows, so it is left out.
     */
    public List<String> modules(boolean computer) {
        List<String> out = new ArrayList<>();
        for (Node n : all) {
            if (computer && n.path().startsWith("/rom/")) continue;
            if (!n.folder() && n.path().endsWith(".py")) {
                out.add(n.path().substring(1, n.path().length() - 3).replace('/', '.'));
            }
        }
        return out;
    }
}
