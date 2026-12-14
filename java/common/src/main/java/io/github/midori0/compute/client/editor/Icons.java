package io.github.midori0.compute.client.editor;

/**
 * The editor's pixel icons: one character per pixel, '.' for
 * clear. Each icon's other characters name colours the caller supplies.
 */
final class Icons {
    static final String[] FOLDER = {"##......", "#####...", "########", "#oooooo#", "#oooooo#", "#oooooo#", "########"};
    static final String[] FILE = {"#####..", "#ooo##.", "#oooo##", "#ooooo#", "#ooooo#", "#ooooo#", "#ooooo#", "#######"};
    static final String[] RIGHT = {"#..", "##.", "###", "##.", "#.."};
    static final String[] DOWN = {"#####", ".###.", "..#.."};
    static final String[] CLOSE = {"#...#", ".#.#.", "..#..", ".#.#.", "#...#"};
    static final String[] DOT = {".###.", "#####", "#####", "#####", ".###."};
    static final String[] ERROR = {"..###..", ".#####.", "##w#w##", "###w###", "##w#w##", ".#####.", "..###.."};
    static final String[] ITEM = {"..#..", ".###.", "#####", ".###.", "..#.."};
    static final String[] PROGRAMMER = {
        ".#######.",
        "#ooooooo#",
        "#osssssO#",
        "#osssssO#",
        "#ooooooo#",
        "#orooogo#",
        "#ooooooo#",
        ".#######.",
    };

    private Icons() {
    }
}
