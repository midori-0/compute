package io.github.midori0.compute.client.editor;

import org.junit.jupiter.api.Test;

import java.util.List;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;

class FileTreeTest {
    private static List<Object> entry(String path, boolean folder, long size) {
        return List.of(path, folder, size);
    }

    private static List<String> paths(List<FileTree.Node> nodes) {
        return nodes.stream().map(FileTree.Node::path).toList();
    }

    @Test
    void listsFoldersFirstWithTheirContentsUnderThem() {
        FileTree tree = new FileTree();
        tree.set(List.of(
            entry("/zeta.py", false, 1L),
            entry("/lib", true, 0L),
            entry("/lib/util.py", false, 2L),
            entry("/Apps", true, 0L),
            entry("/lib/net", true, 0L),
            entry("/lib/net/http.py", false, 3L),
            entry("/alpha.py", false, 4L),
            entry("/apps/x.py", false, 5L),
            "junk",
            List.of("no-slash", false, 1L),
            List.of("/bad", "yes", 1L)), false);
        assertEquals(List.of("/Apps", "/apps/x.py", "/lib", "/lib/net", "/lib/net/http.py", "/lib/util.py",
            "/alpha.py", "/zeta.py"), paths(tree.all()));
        assertEquals(2, tree.find("/lib/net/http.py").depth());
    }

    @Test
    void showsOnlyWhatIsInOpenFolders() {
        FileTree tree = new FileTree();
        tree.set(List.of(entry("/lib", true, 0L), entry("/lib/net", true, 0L), entry("/lib/net/http.py", false, 3L),
            entry("/main.py", false, 1L)), true);
        assertTrue(tree.truncated());
        assertEquals(List.of("/lib", "/main.py"), paths(tree.visible()));
        tree.reveal("/lib/net/http.py");
        assertEquals(List.of("/lib", "/lib/net", "/lib/net/http.py", "/main.py"), paths(tree.visible()));
        tree.toggle("/lib");
        assertEquals(List.of("/lib", "/main.py"), paths(tree.visible()));
        assertEquals(List.of("lib.net.http", "main"), tree.modules(false));
    }

    @Test
    void aComputersRomIsNotAmongItsOwnModules() {
        FileTree tree = new FileTree();
        tree.set(List.of(entry("/rom", true, 0L), entry("/rom/lib", true, 0L), entry("/rom/lib/screen.py", false, 9L),
            entry("/main.py", false, 1L)), false);
        assertEquals(List.of("main"), tree.modules(true));
        // On a disc, "rom" is an ordinary folder name.
        assertEquals(List.of("rom.lib.screen", "main"), tree.modules(false));
    }
}
