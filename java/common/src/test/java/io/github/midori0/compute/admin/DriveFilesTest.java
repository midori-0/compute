package io.github.midori0.compute.admin;

import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNull;

class DriveFilesTest {
    @Test
    void listsFoldersFirstWithWhatTheyHold(@TempDir Path root) throws IOException {
        Files.writeString(root.resolve("b.py"), "12345");
        Files.writeString(root.resolve("A.txt"), "1");
        Files.createDirectories(root.resolve("lib/deep"));
        Files.writeString(root.resolve("lib/x.py"), "123");
        Files.writeString(root.resolve("lib/deep/y.py"), "1234");
        assertEquals(List.of(
            new DriveFiles.Entry("lib", true, 7, 2),
            new DriveFiles.Entry("A.txt", false, 1, 1),
            new DriveFiles.Entry("b.py", false, 5, 1)), DriveFiles.list(root, "/"));
        assertEquals(List.of(
            new DriveFiles.Entry("deep", true, 4, 1),
            new DriveFiles.Entry("x.py", false, 3, 1)), DriveFiles.list(root, "lib"));
        assertEquals(new DriveFiles.Use(13, 4), DriveFiles.use(root));
    }

    @Test
    void staysOnTheDrive(@TempDir Path dir) throws IOException {
        Path root = dir.resolve("drive");
        // Nothing has been written to this drive yet.
        assertEquals(List.of(), DriveFiles.list(root, ""));
        assertEquals(new DriveFiles.Use(0, 0), DriveFiles.use(root));
        Files.createDirectories(root);
        Files.writeString(dir.resolve("secret.txt"), "x");
        assertNull(DriveFiles.list(root, ".."));
        assertNull(DriveFiles.list(root, "../.."));
        assertNull(DriveFiles.resolve(root, "a/../../secret.txt"));
        assertNull(DriveFiles.list(root, "missing"));
        assertEquals(root.toAbsolutePath().normalize().resolve("a"), DriveFiles.resolve(root, "/a/b/.."));
    }

    @Test
    void skipsSymlinksInUseAndList(@TempDir Path dir) throws IOException {
        Path root = dir.resolve("drive");
        Path outside = dir.resolve("outside");
        Files.createDirectories(root);
        Files.createDirectories(outside);
        Files.writeString(outside.resolve("secret.txt"), "topsecret");
        Files.writeString(root.resolve("ok.py"), "12");
        try {
            Files.createSymbolicLink(root.resolve("escape"), outside);
            Files.createSymbolicLink(root.resolve("escape_file"), outside.resolve("secret.txt"));
        } catch (UnsupportedOperationException | IOException e) {
            return; // Platform/permissions don't allow symlinks.
        }
        assertEquals(new DriveFiles.Use(2, 1), DriveFiles.use(root));
        assertEquals(List.of(new DriveFiles.Entry("ok.py", false, 2, 1)), DriveFiles.list(root, ""));
        assertNull(DriveFiles.list(root, "escape"));
    }
}
