package io.github.midori0.compute.lang;

import io.github.midori0.compute.bridge.LangKinds;
import org.junit.jupiter.api.BeforeAll;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import java.util.concurrent.BlockingQueue;
import java.util.concurrent.Executors;
import java.util.concurrent.LinkedBlockingQueue;
import java.util.concurrent.TimeUnit;

import static org.junit.jupiter.api.Assertions.*;
import static org.junit.jupiter.api.Assumptions.assumeTrue;

/** The editor's language service, run from the real {@code compute-vm} binary. */
class LanguageClientTest {
    @BeforeAll
    static void findBinary() {
        String path = System.getProperty("compute.vm.binary");
        assumeTrue(path != null && Files.isExecutable(Path.of(path)),
            "compute.vm.binary not set; build the VM with cargo to run these tests");
    }

    /** Collects what the client reports. */
    private static final class Recorder implements LanguageClient.Listener {
        final BlockingQueue<LanguageClient.Analysis> analyses = new LinkedBlockingQueue<>();
        final BlockingQueue<Boolean> availability = new LinkedBlockingQueue<>();

        @Override
        public void analysis(LanguageClient.Analysis analysis) {
            analyses.add(analysis);
        }

        @Override
        public void availability(boolean available) {
            this.availability.add(available);
        }
    }

    private static int kindAt(int[] spans, int line, int col) {
        for (int i = 0; i < spans.length; i += Spans.STRIDE) {
            if (spans[i] == line && spans[i + 1] <= col && col < spans[i + 1] + spans[i + 2]) return spans[i + 3];
        }
        return -1;
    }

    private static ProcessHandle serviceProcess() {
        return ProcessHandle.current().children()
            .filter(p -> p.info().arguments().map(a -> List.of(a).contains("--language-service")).orElse(false))
            .findFirst().orElseThrow();
    }

    @Test
    void highlightsChecksAndCompletes(@TempDir Path gameDir) throws Exception {
        LanguageClient client = new LanguageClient(gameDir, Executors.newSingleThreadExecutor());
        Recorder r = new Recorder();
        client.start(r);
        try {
            assertEquals(Boolean.TRUE, r.availability.poll(15, TimeUnit.SECONDS));
            int doc = client.newDocument();
            client.analyze(doc, 1, "import screen\nfrom events import *\n");
            LanguageClient.Analysis a = r.analyses.poll(10, TimeUnit.SECONDS);
            assertNotNull(a);
            assertEquals(1, a.version());
            assertEquals(LangKinds.TOKEN_KEYWORD, kindAt(a.spans(), 0, 0));
            assertEquals(LangKinds.TOKEN_MODULE, kindAt(a.spans(), 0, 8));
            assertEquals(List.of(new LanguageClient.Diagnostic(1, 19, 1, 20,
                "'from ... import *' is not supported. Import the names you need")), a.diagnostics());
            LanguageClient.Completions c = client.complete(doc, "import screen\nscreen.te", 1, 9, List.of())
                .get(10, TimeUnit.SECONDS);
            assertEquals(7, c.start());
            assertEquals("text", c.items().getFirst().label());
            assertFalse(c.items().getFirst().doc().isEmpty());
        } finally {
            client.stop();
        }
    }

    @Test
    void answersForOlderTextAreIgnored(@TempDir Path gameDir) throws Exception {
        LanguageClient client = new LanguageClient(gameDir, Executors.newSingleThreadExecutor());
        Recorder r = new Recorder();
        client.start(r);
        try {
            assertEquals(Boolean.TRUE, r.availability.poll(15, TimeUnit.SECONDS));
            int doc = client.newDocument();
            for (int v = 1; v <= 20; v++) client.analyze(doc, v, "x = 1\n".repeat(3000) + "v = " + v + "\n");
            LanguageClient.Analysis a;
            do {
                a = r.analyses.poll(10, TimeUnit.SECONDS);
                assertNotNull(a);
                // Only the newest version asked for is ever delivered.
                assertEquals(20, a.version());
            } while (a.version() != 20);
        } finally {
            client.stop();
        }
    }

    @Test
    void theEditorKeepsWorkingWhileTheServiceRestarts(@TempDir Path gameDir) throws Exception {
        LanguageClient client = new LanguageClient(gameDir, Executors.newSingleThreadExecutor());
        Recorder r = new Recorder();
        client.start(r);
        try {
            assertEquals(Boolean.TRUE, r.availability.poll(15, TimeUnit.SECONDS));
            int doc = client.newDocument();
            serviceProcess().destroyForcibly();
            assertEquals(Boolean.FALSE, r.availability.poll(10, TimeUnit.SECONDS));
            assertFalse(client.available());
            // While it is down nothing waits or throws: requests are dropped, completions empty.
            long before = System.nanoTime();
            client.analyze(doc, 1, "print(1)\n");
            LanguageClient.Completions c = client.complete(doc, "pri", 0, 3, List.of()).get(1, TimeUnit.SECONDS);
            assertEquals(List.of(), c.items());
            assertTrue(System.nanoTime() - before < TimeUnit.MILLISECONDS.toNanos(500));
            // It comes back by itself, and works again.
            assertEquals(Boolean.TRUE, r.availability.poll(15, TimeUnit.SECONDS));
            client.analyze(doc, 2, "print(1)\n");
            LanguageClient.Analysis a = r.analyses.poll(10, TimeUnit.SECONDS);
            assertNotNull(a);
            assertEquals(LangKinds.TOKEN_BUILTIN, kindAt(a.spans(), 0, 0));
        } finally {
            client.stop();
        }
    }

    @Test
    void debouncingSendsOnceTypingPauses() {
        long ms = 1_000_000;
        Debouncer d = new Debouncer(150 * ms);
        assertEquals(-1, d.due(0));
        d.edited(1, 0);
        d.edited(2, 50 * ms);
        d.edited(3, 100 * ms);
        assertEquals(-1, d.due(200 * ms));
        assertEquals(3, d.due(250 * ms));
        assertEquals(-1, d.due(900 * ms));
        // After a restart the current version goes again, at once.
        d.resend();
        assertEquals(3, d.due(901 * ms));
    }

    @Test
    void spansDecodeAndRejectGarbage() {
        // Line 0 col 2 len 3 kind 1; same line col +5 len 200 kind 2; three lines on, col 1.
        int[] s = Spans.decode(new byte[]{0, 2, 3, 1, 0, 5, (byte) 200, 1, 2, 3, 1, 1, 3});
        assertArrayEquals(new int[]{0, 2, 3, 1, 0, 7, 200, 2, 3, 1, 1, 3}, s);
        assertEquals(0, Spans.decode(new byte[0]).length);
        for (byte[] bad : List.of(new byte[]{0, 2, 3}, new byte[]{(byte) 0x80}, new byte[]{
            (byte) 0xff, (byte) 0xff, (byte) 0xff, (byte) 0xff, (byte) 0xff, (byte) 0xff, 1, 1, 1})) {
            assertThrows(IllegalArgumentException.class, () -> Spans.decode(bad));
        }
    }
}
