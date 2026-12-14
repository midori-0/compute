package io.github.midori0.compute.vm;

import io.github.midori0.compute.bridge.Messages;
import io.github.midori0.compute.bridge.VmTransport;
import org.junit.jupiter.api.BeforeAll;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import java.util.concurrent.TimeUnit;

import static org.junit.jupiter.api.Assertions.*;
import static org.junit.jupiter.api.Assumptions.assumeTrue;

/** Minecraft's file requests, served by the real {@code compute-vm} binary. */
class VmFilesTest {
    @BeforeAll
    static void findBinary() {
        String path = System.getProperty("compute.vm.binary");
        assumeTrue(path != null && Files.isExecutable(Path.of(path)),
            "compute.vm.binary not set; build the VM with cargo to run these tests");
    }

    private static VmFiles.Result get(java.util.concurrent.CompletableFuture<VmFiles.Result> f) throws Exception {
        return f.get(15, TimeUnit.SECONDS);
    }

    @Test
    void readsAndWritesADiscThroughTheVm(@TempDir Path gameDir) throws Exception {
        VmManager vm = new VmManager(gameDir);
        VmFiles files = new VmFiles(vm);
        vm.start(listener(files), () -> {
        });
        try {
            Path disc = gameDir.resolve("world/compute/discs/3");
            long cap = 32 * 1024;
            VmFiles.Result w = get(files.request(disc, cap, false, false, "write", "/lib/util.py", "x = 1\n".getBytes()));
            assertTrue(w.ok(), w.message());
            // The file and its directory each cost 512 bytes on top of the contents.
            assertEquals(512 * 2 + 6, w.used());
            assertEquals(cap, w.capacity());
            assertEquals("x = 1\n", Files.readString(disc.resolve("lib/util.py")));
            VmFiles.Result r = get(files.request(disc, cap, false, false, "read", "/lib/util.py", 1024L));
            assertArrayEquals("x = 1\n".getBytes(), (byte[]) r.value());
            VmFiles.Result tree = get(files.request(disc, cap, false, false, "tree", 100L));
            assertEquals(List.of(List.of(List.of("/lib", true, 0L), List.of("/lib/util.py", false, 6L)), false), tree.value());
            VmFiles.Result full = get(files.request(disc, cap, false, false, "write", "big", new byte[(int) cap]));
            assertEquals("OSError", full.exception());
            VmFiles.Result ro = get(files.request(disc, cap, true, false, "delete", "/lib"));
            assertEquals("PermissionError", ro.exception());
            // A computer's files, as a Link Card opens them: the ROM is there, read-only.
            Path computer = gameDir.resolve("world/compute/computers/4");
            VmFiles.Result withRom = get(files.request(computer, 1 << 20, false, true, "tree", 1000L));
            assertTrue(((List<?>) ((List<?>) withRom.value()).get(0)).contains(List.of("/rom", true, 0L)));
            assertTrue(get(files.request(computer, 1 << 20, false, true, "read", "/rom/boot.py", 65536L)).ok());
            assertEquals("PermissionError",
                get(files.request(computer, 1 << 20, false, true, "write", "/rom/x.py", new byte[0])).exception());
        } finally {
            vm.stop();
        }
    }

    @Test
    void requestsFailAtOnceWhenTheVmIsGone(@TempDir Path gameDir) throws Exception {
        VmManager vm = new VmManager(gameDir);
        VmFiles files = new VmFiles(vm);
        vm.start(listener(files), () -> {
        });
        vm.stop();
        files.onClosed();
        VmFiles.Result r = get(files.request(gameDir.resolve("d"), 1024, false, false, "tree", 10L));
        assertFalse(r.ok());
        assertEquals("OSError", r.exception());
    }

    private static VmTransport.Listener listener(VmFiles files) {
        return new VmTransport.Listener() {
            @Override
            public void onMessage(int kind, int computer, int call, byte[] payload) {
                if (kind == Messages.FILES_REPLY || kind == Messages.FILES_ERROR) files.onReply(kind, call, payload);
            }

            @Override
            public void onClosed() {
                files.onClosed();
            }
        };
    }
}
