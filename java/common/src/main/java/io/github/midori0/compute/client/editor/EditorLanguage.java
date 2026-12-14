package io.github.midori0.compute.client.editor;

import io.github.midori0.compute.lang.LanguageClient;
import net.minecraft.Util;
import net.minecraft.client.Minecraft;

import java.util.List;
import java.util.concurrent.CompletableFuture;

/**
 * The editor's language service for this game: started the first time the editor opens,
 * then kept running (and restarted when it dies) until the game quits. Answers are handed
 * to the client thread, where the editor uses them.
 */
final class EditorLanguage {
    private static LanguageClient client;
    private static volatile boolean available;

    private EditorLanguage() {
    }

    /** The service, started if it isn't yet. Client thread. */
    static LanguageClient client() {
        if (client == null) {
            Minecraft mc = Minecraft.getInstance();
            client = new LanguageClient(mc.gameDirectory.toPath(), Util.backgroundExecutor());
            client.start(new LanguageClient.Listener() {
                @Override
                public void analysis(LanguageClient.Analysis analysis) {
                    mc.execute(() -> {
                        if (mc.screen instanceof EditorScreen editor) editor.analysis(analysis);
                    });
                }

                @Override
                public void availability(boolean now) {
                    available = now;
                    mc.execute(() -> {
                        if (mc.screen instanceof EditorScreen editor) editor.languageAvailability(now);
                    });
                }
            });
        }
        return client;
    }

    static boolean available() {
        return available;
    }

    /** Completions, completed on the client thread. */
    static CompletableFuture<LanguageClient.Completions> complete(int doc, String text, int line, int col,
                                                                  List<String> modules) {
        return client().complete(doc, text, line, col, modules).thenApplyAsync(c -> c, Minecraft.getInstance());
    }
}
