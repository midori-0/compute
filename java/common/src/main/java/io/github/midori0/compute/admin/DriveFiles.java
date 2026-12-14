package io.github.midori0.compute.admin;

import java.io.IOException;
import java.io.UncheckedIOException;
import java.nio.file.FileVisitOption;
import java.nio.file.FileVisitResult;
import java.nio.file.Files;
import java.nio.file.InvalidPathException;
import java.nio.file.LinkOption;
import java.nio.file.Path;
import java.nio.file.SimpleFileVisitor;
import java.nio.file.attribute.BasicFileAttributes;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.EnumSet;
import java.util.List;
import java.util.stream.Stream;

/** What the admin commands read of a computer's hard drive. It does file I/O, so not on the server thread. */
final class DriveFiles {
    /** Maximum directory nesting walked by {@link #use} and {@link #list}. */
    static final int MAX_DEPTH = 32;
    /** Maximum filesystem entries visited across one {@link #use} or {@link #list} call. */
    static final int MAX_WALK_ENTRIES = 10_000;
    /** Maximum direct children returned by {@link #list}. */
    static final int MAX_LIST_ENTRIES = 1_000;

    private DriveFiles() {
    }

    /** What a folder holds, all the way down. */
    record Use(long bytes, long files) {
    }

    /** One thing in a folder: for a folder, {@code bytes} and {@code files} are all it holds. */
    record Entry(String name, boolean folder, long bytes, long files) {
    }

    /** What is under {@code dir}, or null if it can't be read. A drive nothing was written to yet is empty. */
    static Use use(Path dir) {
        return use(dir, new int[]{MAX_WALK_ENTRIES});
    }

    private static Use use(Path dir, int[] budget) {
        if (!Files.exists(dir, LinkOption.NOFOLLOW_LINKS) || Files.isSymbolicLink(dir)) return new Use(0, 0);
        long[] total = new long[2];
        try {
            Files.walkFileTree(dir, EnumSet.noneOf(FileVisitOption.class), MAX_DEPTH, new SimpleFileVisitor<>() {
                @Override
                public FileVisitResult preVisitDirectory(Path d, BasicFileAttributes attrs) {
                    if (attrs.isSymbolicLink()) return FileVisitResult.SKIP_SUBTREE;
                    if (--budget[0] < 0) return FileVisitResult.TERMINATE;
                    return FileVisitResult.CONTINUE;
                }

                @Override
                public FileVisitResult visitFile(Path f, BasicFileAttributes attrs) {
                    if (--budget[0] < 0) return FileVisitResult.TERMINATE;
                    if (attrs.isRegularFile() && !attrs.isSymbolicLink()) {
                        total[0] += attrs.size();
                        total[1]++;
                    }
                    return FileVisitResult.CONTINUE;
                }

                @Override
                public FileVisitResult visitFileFailed(Path f, IOException exc) {
                    return FileVisitResult.CONTINUE;
                }
            });
            return new Use(total[0], total[1]);
        } catch (IOException | UncheckedIOException e) {
            return null;
        }
    }

    /**
     * The folder at {@code path} on the drive at {@code root}, folders first, then files,
     * each by name. Null if there is no such folder, or it can't be read.
     */
    static List<Entry> list(Path root, String path) {
        Path dir = resolve(root, path);
        if (dir == null || hasSymlinkComponent(root, dir)) return null;
        if (!Files.isDirectory(dir, LinkOption.NOFOLLOW_LINKS)) {
            // A drive nothing was written to yet has no folder at all.
            return dir.equals(resolve(root, "")) && !Files.exists(dir, LinkOption.NOFOLLOW_LINKS) ? List.of() : null;
        }
        List<Entry> out = new ArrayList<>();
        int[] walkBudget = new int[]{MAX_WALK_ENTRIES};
        try (Stream<Path> children = Files.list(dir)) {
            for (Path p : (Iterable<Path>) children::iterator) {
                if (out.size() >= MAX_LIST_ENTRIES) break;
                if (Files.isSymbolicLink(p)) continue;
                String name = p.getFileName().toString();
                if (Files.isDirectory(p, LinkOption.NOFOLLOW_LINKS)) {
                    Use use = walkBudget[0] > 0 ? use(p, walkBudget) : new Use(0, 0);
                    out.add(new Entry(name, true, use == null ? 0 : use.bytes(), use == null ? 0 : use.files()));
                } else if (Files.isRegularFile(p, LinkOption.NOFOLLOW_LINKS)) {
                    out.add(new Entry(name, false, size(p), 1));
                }
            }
        } catch (IOException | UncheckedIOException e) {
            return null;
        }
        out.sort(Comparator.comparing((Entry e) -> !e.folder())
            .thenComparing(Entry::name, String.CASE_INSENSITIVE_ORDER));
        return out;
    }

    private static boolean hasSymlinkComponent(Path root, Path target) {
        Path base = root.toAbsolutePath().normalize();
        if (Files.isSymbolicLink(base)) return true;
        Path rel = base.relativize(target);
        Path cur = base;
        for (Path part : rel) {
            if (part.toString().isEmpty()) continue;
            cur = cur.resolve(part);
            if (Files.isSymbolicLink(cur)) return true;
        }
        return false;
    }

    /** {@code path} on the drive at {@code root}, or null if it isn't a path there, such as one leading out of it. */
    static Path resolve(Path root, String path) {
        String p = path.strip();
        while (p.startsWith("/")) p = p.substring(1);
        try {
            Path base = root.toAbsolutePath().normalize();
            Path dir = p.isEmpty() ? base : base.resolve(p).normalize();
            return dir.startsWith(base) ? dir : null;
        } catch (InvalidPathException e) {
            return null;
        }
    }

    private static long size(Path p) {
        try {
            return Files.size(p);
        } catch (IOException e) {
            return 0;
        }
    }
}
