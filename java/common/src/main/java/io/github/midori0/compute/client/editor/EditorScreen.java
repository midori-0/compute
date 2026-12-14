package io.github.midori0.compute.client.editor;

import io.github.midori0.compute.client.ProgrammerClient;
import io.github.midori0.compute.client.editor.TextDocument.Pos;
import io.github.midori0.compute.disc.Sizes;
import io.github.midori0.compute.lang.LanguageClient;
import io.github.midori0.compute.network.ProgrammerStatusPayload;
import io.github.midori0.compute.programmer.ProgrammerChecks;
import io.github.midori0.compute.programmer.ProgrammerProtocol;
import net.minecraft.Util;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.GuiGraphics;
import net.minecraft.client.gui.screens.Screen;
import net.minecraft.network.chat.Component;
import org.lwjgl.glfw.GLFW;

import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.HashSet;
import java.util.List;
import java.util.Locale;
import java.util.Set;
import java.util.function.Consumer;

/**
 * The Handheld Programmer's editor, drawn by the mod itself in crisp pixels:
 * a file tree, tabs, line numbers, highlighting, error underlines with tooltips, completion,
 * matching brackets, indent guides, a scrollbar with error marks, and a status bar.
 *
 * <p>Typing never waits: the text lives here, files load and save through the server,
 * and the language service's answers arrive when they are ready.
 */
public final class EditorScreen extends Screen {
    // Layout, in units (one font pixel each).
    private static final int TITLE_H = 15, TAB_H = 15, STATUS_H = 13, LINE_H = CodeView.LINE_H, CELL = Canvas.CELL;
    private static final int TREE_W = 124, ROW_H = 11, SCROLLBAR_W = CodeView.SCROLLBAR_W;
    private static final long STATUS_NANOS = 6_000_000_000L;

    private final ProgrammerClient.Session session;
    private final EditorSettings settings;
    private EditorTheme theme;
    private final FileTree tree = new FileTree();
    private final List<EditorTab> tabs = new ArrayList<>();
    /** Files whose contents were asked for and haven't arrived yet. */
    private final Set<String> opening = new HashSet<>();
    private int active = -1;
    private long used = -1, capacity;
    private int treeScroll;
    private String status;
    private boolean statusError;
    /** Set when the Link Card's link was removed: the editor is read-only and says so until the card is taken out. */
    private String linkRemoved;
    private long statusAt;
    private long lastInput = Util.getNanos();

    // Geometry, in units, worked out each frame.
    private int scale = 2, width = 0, height = 0, treeW;
    private final CodeView.Layout layout = new CodeView.Layout();
    /** Exact hit-box of the theme label in the status bar. */
    private int themeBtnX, themeBtnW;

    // Extracted sub-panels.
    private final CodeView codeView = new CodeView();
    private final FindBar findBar = new FindBar();
    private final CompletionPopup completion = new CompletionPopup();
    private final OutputPanel panel;

    private final FindBar.Host findHost = new FindBar.Host() {
        @Override
        public EditorTab activeTab() {
            return tab();
        }

        @Override
        public boolean replace(EditorTab tab, Pos from, Pos to, String text, boolean typing) {
            return EditorScreen.this.replace(tab, from, to, text, typing);
        }

        @Override
        public void scrollToCaret(EditorTab tab) {
            EditorScreen.this.scrollToCaret(tab);
        }

        @Override
        public void say(String message, boolean error) {
            EditorScreen.this.say(message, error);
        }
    };

    // Pop-ups: the tree's right-click menu and dialogs.
    private record MenuItem(String label, Runnable action) {
    }

    private List<MenuItem> menu;
    private int menuX, menuY;

    private record Button(String label, Runnable action) {
    }

    private record Dialog(String title, String message, LineField field, List<Button> buttons, Consumer<String> submit) {
    }

    private Dialog dialog;

    // Mouse.
    private int mouseUx = -1, mouseUy = -1;
    /** Where the client test points the mouse, in units, or null for the real mouse. */
    private int[] testMouse;
    private boolean selecting, draggingScrollbar;
    private long lastClick;
    private Pos lastClickPos;

    public EditorScreen(ProgrammerClient.Session session) {
        super(Component.translatable("item.compute.handheld_programmer"));
        this.session = session;
        this.settings = new EditorSettings(Minecraft.getInstance().gameDirectory.toPath().resolve("config"));
        this.theme = settings.theme();
        this.panel = new OutputPanel(session);
    }

    /** Opens the editor for a session the server started. */
    public static void open(ProgrammerClient.Session session) {
        Minecraft.getInstance().setScreen(new EditorScreen(session));
    }

    /** Clears cached glyph metrics when client resources or fonts reload. */
    public static void clearFontCache() {
        Canvas.clearCache();
    }

    @Override
    protected void init() {
        if (tabs.isEmpty() && tree.all().isEmpty()) {
            EditorLanguage.client();
            refreshTree(() -> {
                for (String path : settings.tabs(discKey())) {
                    FileTree.Node n = tree.find(path);
                    if (n != null && !n.folder()) openFile(path, false);
                }
            });
        }
    }

    @Override
    public boolean isPauseScreen() {
        return false;
    }

    @Override
    public boolean shouldCloseOnEsc() {
        return false;
    }

    /** Remembers the open tabs per server and disc. */
    private String discKey() {
        Minecraft mc = Minecraft.getInstance();
        String server = mc.getCurrentServer() != null ? mc.getCurrentServer().ip
            : mc.getSingleplayerServer() != null ? "local:" + mc.getSingleplayerServer().getWorldData().getLevelName() : "?";
        return server + "|" + session.discKey();
    }

    private EditorTab tab() {
        return active >= 0 && active < tabs.size() ? tabs.get(active) : null;
    }

    /** Whether nothing can change: a ROM disc, or a Link Card whose link was removed. */
    private boolean readOnly() {
        return session.readOnly() || linkRemoved != null;
    }

    /** Whether a file can't change: as {@link #readOnly()}, or the ROM's files on a computer. */
    private boolean readOnly(EditorTab tab) {
        return readOnly() || isRom(tab.path);
    }

    /** Whether a path is in the computer's read-only ROM, which a Link Card's tree shows. */
    private boolean isRom(String path) {
        return session.linked() && (path.equals("/rom") || path.startsWith("/rom/"));
    }

    /** Why the open file can't change, for the status bar. */
    private String readOnlyReason(EditorTab tab) {
        if (linkRemoved != null) return linkRemoved;
        if (session.readOnly()) return "This disc is read-only.";
        return "The rom folder is read-only.";
    }

    /** A message from the server or the VM as a sentence: capitalised, and ending in a full stop. */
    static String sentence(String message) {
        if (message == null || message.isEmpty()) return "";
        String s = Character.toUpperCase(message.charAt(0)) + message.substring(1);
        return s.endsWith(".") || s.endsWith("?") || s.endsWith("!") ? s : s + ".";
    }

    private void say(String message, boolean error) {
        status = message;
        statusError = error;
        statusAt = Util.getNanos();
    }

    // ---- files, through the server ----

    private void refreshTree(Runnable then) {
        ProgrammerClient.request("tree").thenAcceptAsync(r -> {
            usage(r);
            if (r.ok() && r.value() instanceof List<?> l && l.size() == 2 && l.get(0) instanceof List<?> entries
                && l.get(1) instanceof Boolean truncated) {
                tree.set(entries, truncated);
                if (then != null) then.run();
            } else if (!r.ok()) {
                say(r.message(), true);
            }
        }, Minecraft.getInstance());
    }

    private void usage(ProgrammerClient.Reply r) {
        if (!r.ok() && ProgrammerChecks.LINK_REMOVED.equals(r.exception())) linkRemoved = r.message();
        if (r.used() >= 0) {
            used = r.used();
            capacity = r.capacity();
        }
    }

    private void openFile(String path, boolean focus) {
        if (showTab(path)) return;
        FileTree.Node node = tree.find(path);
        if (node != null && node.size() > ProgrammerProtocol.MAX_FILE) {
            say(node.name() + " is " + Sizes.format(node.size()) + ". The editor opens files up to 64 KB.", true);
            return;
        }
        // Already on its way (a double click, or a remembered tab still loading).
        if (!opening.add(path)) return;
        ProgrammerClient.request("read", path).thenAcceptAsync(r -> {
            opening.remove(path);
            usage(r);
            if (!r.ok() || !(r.value() instanceof byte[] data)) {
                say(r.ok() ? "Couldn't read " + path : r.message(), true);
                return;
            }
            if (showTab(path)) return;
            String text = new String(data, StandardCharsets.UTF_8);
            EditorTab tab = new EditorTab(path, text, ProgrammerProtocol.MAX_FILE, EditorLanguage.client().newDocument());
            tabs.add(tab);
            if (focus || active < 0) active = tabs.size() - 1;
            tree.reveal(path);
            rememberTabs();
        }, Minecraft.getInstance());
    }

    /** Makes the tab of {@code path} the open one, if there is one. */
    private boolean showTab(String path) {
        for (int i = 0; i < tabs.size(); i++) {
            if (tabs.get(i).path.equals(path)) {
                active = i;
                return true;
            }
        }
        return false;
    }

    private void rememberTabs() {
        settings.setTabs(discKey(), tabs.stream().map(t -> t.path).toList());
    }

    private void save(EditorTab tab, Runnable then) {
        if (tab == null || readOnly(tab)) return;
        int version = tab.doc.version();
        tab.saving = true;
        ProgrammerClient.request("write", tab.path, tab.doc.encode()).thenAcceptAsync(r -> {
            tab.saving = false;
            usage(r);
            if (r.ok()) {
                tab.savedVersion = version;
                say("Saved " + tab.name(), false);
                refreshTree(null);
                if (then != null) then.run();
            } else {
                say("Not saved. " + sentence(r.message()), true);
            }
        }, Minecraft.getInstance());
    }

    private void closeTab(int index, boolean force) {
        if (index < 0) return;
        EditorTab tab = tabs.get(index);
        if (tab.modified() && !force) {
            dialog = new Dialog("Save changes to " + tab.name() + "?", "Your changes are lost if you don't save them.", null,
                List.of(new Button("Save", () -> save(tab, () -> closeTab(tabs.indexOf(tab), true))),
                    new Button("Don't save", () -> closeTab(tabs.indexOf(tab), true)),
                    new Button("Cancel", () -> {
                    })), null);
            return;
        }
        EditorLanguage.client().close(tab.languageDoc);
        tabs.remove(index);
        if (active >= tabs.size()) active = tabs.size() - 1;
        else if (active > index) active--;
        rememberTabs();
    }

    @Override
    public void onClose() {
        for (int i = 0; i < tabs.size(); i++) {
            if (tabs.get(i).modified()) {
                active = i;
                EditorTab tab = tabs.get(i);
                dialog = new Dialog("Save changes to " + tab.name() + "?", "Your changes are lost if you don't save them.",
                    null, List.of(new Button("Save", () -> save(tab, this::onClose)),
                    new Button("Don't save", () -> {
                        tab.savedVersion = tab.doc.version();
                        onClose();
                    }),
                    new Button("Cancel", () -> {
                    })), null);
                return;
            }
        }
        for (EditorTab t : tabs) EditorLanguage.client().close(t.languageDoc);
        super.onClose();
    }

    // ---- language service ----

    void analysis(LanguageClient.Analysis a) {
        for (EditorTab t : tabs) if (t.languageDoc == a.document()) t.apply(a);
    }

    void languageAvailability(boolean available) {
        for (EditorTab t : tabs) {
            if (available) t.debouncer.resend();
            else t.clearAnalysis();
        }
    }

    @Override
    public void tick() {
        ProgrammerStatusPayload st = ProgrammerClient.status();
        if (st != null && st.linkRemoved()) linkRemoved = st.state();
        long now = System.nanoTime();
        if (!EditorLanguage.available()) return;
        for (EditorTab t : tabs) {
            int v = t.debouncer.due(now);
            if (v >= 0) EditorLanguage.client().analyze(t.languageDoc, v, t.doc.text());
        }
    }

    private void requestCompletion() {
        completion.request(tab(), this::tab, tree.modules(session.linked()));
    }

    // ---- editing ----

    /** Replaces text, refusing on read-only discs and past the size limit. */
    private boolean replace(EditorTab tab, Pos from, Pos to, String text, boolean typing) {
        if (readOnly(tab)) {
            say(readOnlyReason(tab), true);
            return false;
        }
        Pos end = tab.doc.replace(from, to, text, typing, tab.caret);
        if (end == null) {
            say("The editor's files are at most 64 KB.", true);
            return false;
        }
        tab.caret = end;
        tab.anchor = null;
        tab.wantCol = end.col();
        scrollToCaret(tab);
        return true;
    }

    private void insert(EditorTab tab, String text, boolean typing) {
        replace(tab, tab.selectionStart(), tab.selectionEnd(), text, typing);
    }

    private void move(EditorTab tab, Pos to, boolean extend, boolean keepCol) {
        to = tab.doc.clamp(to);
        if (extend) {
            if (tab.anchor == null) tab.anchor = tab.caret;
        } else {
            tab.anchor = null;
        }
        tab.caret = to;
        if (!keepCol) tab.wantCol = to.col();
        scrollToCaret(tab);
    }

    private void scrollToCaret(EditorTab tab) {
        int lines = layout.visibleLines();
        if (tab.caret.line() < tab.scrollLine) tab.scrollLine = tab.caret.line();
        if (tab.caret.line() >= tab.scrollLine + lines) tab.scrollLine = tab.caret.line() - lines + 1;
        int cols = layout.visibleCols();
        if (tab.caret.col() < tab.scrollCol) tab.scrollCol = Math.max(0, tab.caret.col() - 4);
        if (tab.caret.col() >= tab.scrollCol + cols) tab.scrollCol = tab.caret.col() - cols + 4;
    }

    // ---- tree actions ----

    private static String parentOf(String path) {
        return path.substring(0, path.lastIndexOf('/'));
    }

    private void prompt(String title, String initial, String action, Consumer<String> submit) {
        LineField field = new LineField(100);
        field.set(initial);
        dialog = new Dialog(title, null, field, List.of(new Button(action, null), new Button("Cancel", () -> {
        })), submit);
    }

    private void newFile(String folder) {
        prompt("New file in " + (folder.isEmpty() ? "/" : folder), "", "Create", name -> {
            String path = folder + "/" + name.strip();
            ProgrammerClient.request("write", path, new byte[0]).thenAcceptAsync(r -> {
                usage(r);
                if (!r.ok()) {
                    say(r.message(), true);
                    return;
                }
                refreshTree(() -> openFile(path, true));
            }, Minecraft.getInstance());
        });
    }

    private void newFolder(String folder) {
        prompt("New folder in " + (folder.isEmpty() ? "/" : folder), "", "Create", name -> {
            String path = folder + "/" + name.strip();
            ProgrammerClient.request("mkdir", path).thenAcceptAsync(r -> {
                usage(r);
                if (!r.ok()) say(r.message(), true);
                tree.reveal(path + "/x");
                refreshTree(null);
            }, Minecraft.getInstance());
        });
    }

    private void rename(FileTree.Node node) {
        prompt("Rename " + node.name(), node.name(), "Rename", name -> {
            String to = parentOf(node.path()) + "/" + name.strip();
            ProgrammerClient.request("rename", node.path(), to).thenAcceptAsync(r -> {
                usage(r);
                if (!r.ok()) {
                    say(r.message(), true);
                    return;
                }
                // Open tabs follow the file.
                for (int i = 0; i < tabs.size(); i++) {
                    EditorTab t = tabs.get(i);
                    if (t.path.equals(node.path()) || t.path.startsWith(node.path() + "/")) {
                        EditorLanguage.client().close(t.languageDoc);
                        EditorTab moved = new EditorTab(to + t.path.substring(node.path().length()), t.doc.text(),
                            ProgrammerProtocol.MAX_FILE, EditorLanguage.client().newDocument());
                        moved.savedVersion = t.modified() ? -1 : moved.doc.version();
                        moved.caret = moved.doc.clamp(t.caret);
                        moved.scrollLine = t.scrollLine;
                        tabs.set(i, moved);
                    }
                }
                rememberTabs();
                refreshTree(null);
            }, Minecraft.getInstance());
        });
    }

    private void delete(FileTree.Node node) {
        dialog = new Dialog("Delete " + node.name() + "?", node.folder() ? "The folder and everything in it are deleted."
            : "The file is deleted from the disc.", null, List.of(new Button("Delete", () ->
            ProgrammerClient.request("delete", node.path()).thenAcceptAsync(r -> {
                usage(r);
                if (!r.ok()) {
                    say(r.message(), true);
                    return;
                }
                for (int i = tabs.size() - 1; i >= 0; i--) {
                    String p = tabs.get(i).path;
                    if (p.equals(node.path()) || p.startsWith(node.path() + "/")) closeTab(i, true);
                }
                refreshTree(null);
            }, Minecraft.getInstance())), new Button("Cancel", () -> {
        })), null);
    }

    private void openMenu(FileTree.Node node, int x, int y) {
        if (readOnly() || node != null && isRom(node.path())) return;
        List<MenuItem> items = new ArrayList<>();
        String folder = node == null ? "" : node.folder() ? node.path() : parentOf(node.path());
        items.add(new MenuItem("New file", () -> newFile(folder)));
        items.add(new MenuItem("New folder", () -> newFolder(folder)));
        if (node != null) {
            items.add(new MenuItem("Rename", () -> rename(node)));
            items.add(new MenuItem("Delete", () -> delete(node)));
        }
        menu = items;
        menuX = x;
        menuY = y;
    }

    // ---- drawing ----

    @Override
    public void renderBackground(GuiGraphics g, int mouseX, int mouseY, float partialTick) {
        // The editor fills the window; the world behind it isn't drawn over.
    }

    @Override
    public void render(GuiGraphics g, int mouseX, int mouseY, float partialTick) {
        Minecraft mc = Minecraft.getInstance();
        int winW = mc.getWindow().getWidth(), winH = mc.getWindow().getHeight();
        scale = settings.scale(winH);
        width = winW / scale;
        height = winH / scale;
        double gui = mc.getWindow().getGuiScale();
        mouseUx = testMouse != null ? testMouse[0] : (int) Math.floor(mouseX * gui / scale);
        mouseUy = testMouse != null ? testMouse[1] : (int) Math.floor(mouseY * gui / scale);
        treeW = Math.min(TREE_W, width / 3);
        int barTop = TITLE_H + 1 + TAB_H + 1;
        layout.codeTop = barTop + findBar.height();
        int fullBottom = height - STATUS_H - 1;
        layout.codeBottom = fullBottom - panel.layoutHeight(layout.codeTop, fullBottom);
        layout.scrollbarX = width - SCROLLBAR_W;

        g.pose().pushPose();
        g.pose().scale((float) (scale / gui), (float) (scale / gui), 1);
        Canvas c = new Canvas(g, font, scale);
        // Whatever doesn't fill a whole unit at the right and bottom edges.
        g.fill(0, 0, width + 1, height + 1, theme.editor);
        List<TitleButton> buttons = titleButtons(c);
        drawTitle(c, buttons);
        drawTree(c);
        drawTabs(c);
        EditorTab tab = tab();
        List<Pos> found = findBar.isOpen() ? findBar.matches(tab) : List.of();
        String emptyHint = tabs.isEmpty() && !tree.all().isEmpty() ? "Open a file from the tree on the left."
            : session.readOnly() ? "This disc has no files." : "This disc is empty. Right-click in the tree to add a file.";
        boolean showCaret = blinkOn() && dialog == null && !findBar.isFocused();
        codeView.draw(c, theme, tab, layout, treeW, width, found, findBar.query().length(),
            showCaret, draggingScrollbar, this::hover, emptyHint);
        if (findBar.isOpen()) findBar.draw(c, theme, tab, treeW + 1, barTop, width, blinkOn());
        if (panel.isOpen()) panel.draw(c, font, theme, treeW, layout.codeBottom, width, fullBottom, scale, this::hover);
        drawStatus(c);
        if (completion.isOpen()) completion.draw(c, theme, tab, layout, treeW, width);
        if (menu == null && dialog == null && !completion.isOpen()) {
            CodeView.drawErrorTooltip(c, theme, tab, layout, textPosAt(mouseUx, mouseUy, false), width);
        }
        if (menu != null) drawMenu(c);
        if (dialog != null) drawDialog(c);
        else drawButtonTooltip(c, buttons);
        g.pose().popPose();
    }

    private boolean blinkOn() {
        return (Util.getNanos() - lastInput) / 500_000_000L % 2 == 0;
    }

    private boolean hover(int x, int y, int w, int h) {
        return menu == null && dialog == null && mouseUx >= x && mouseUx < x + w && mouseUy >= y && mouseUy < y + h;
    }

    /** The title bar's buttons, right to left, with where each is. */
    private record TitleButton(String label, int x, int w, Runnable action, String disabled) {
    }

    private List<TitleButton> titleButtons(Canvas c) {
        List<TitleButton> out = new ArrayList<>();
        int x = width - 6 - 5;
        out.add(new TitleButton("×", x - 3, 11, this::onClose, null));
        x -= 14;
        List<String> labels = new ArrayList<>(List.of("Find", "Redo", "Undo", "Save"));
        List<Runnable> actions = new ArrayList<>(List.of(() -> findBar.openFind(tab(), false), this::redo, this::undo,
            () -> save(tab(), null)));
        List<String> disabled = new ArrayList<>(Arrays.asList(null, null, null, null));
        if (session.linked()) {
            // A Link Card's computer can run what is written here.
            labels.addAll(List.of("Stop", "Run"));
            actions.addAll(List.of(this::stopProgram, this::runProgram));
            String unreachable = unreachable();
            disabled.add(unreachable);
            disabled.add(unreachable != null ? unreachable : tab() == null ? "Open a file to run it." : null);
        }
        for (int i = 0; i < labels.size(); i++) {
            int w = c.width(labels.get(i)) - 1;
            x -= w;
            out.add(new TitleButton(labels.get(i), x - 3, w + 6, actions.get(i), disabled.get(i)));
            x -= 10;
        }
        return out;
    }

    private void drawTitle(Canvas c, List<TitleButton> buttons) {
        c.fill(0, 0, width, TITLE_H, theme.chrome);
        c.fill(0, TITLE_H, width, 1, theme.divider);
        c.icon(4, 3, Icons.PROGRAMMER, '#', theme.dim, 'o', theme.faint, 's', theme.accent, 'O', theme.accent,
            'r', theme.error, 'g', theme.ok);
        int x = 17 + c.text(17, 4, "Handheld Programmer", theme.text);
        x += c.text(x + 4, 4, "·", theme.dim) + 8;
        c.text(x, 4, c.fit(session.title() + (readOnly() ? " (read-only)" : ""), width / 2 - x), theme.dim);
        for (TitleButton b : buttons) {
            boolean over = hover(b.x(), 0, b.w(), TITLE_H);
            if (b.disabled() != null) {
                c.text(b.x() + 3, 4, b.label(), theme.faint);
                continue;
            }
            if (over) c.fill(b.x(), 1, b.w(), TITLE_H - 2, theme.hover);
            if (b.label().equals("×")) {
                c.icon(b.x() + 3, 5, Icons.CLOSE, '#', over ? theme.text : theme.dim);
            } else {
                c.text(b.x() + 3, 4, b.label(), over ? theme.text : theme.dim);
            }
        }
    }

    /** A screen update from the server, for the panel while it shows that computer. */
    public void screenUpdate(int computer, byte[] update) {
        panel.screenUpdate(computer, update);
    }

    @Override
    public void removed() {
        // The server streams the screen only while the panel shows it.
        panel.close();
        super.removed();
    }

    /** Why a greyed title button can't be used, under it while the mouse is on it. */
    private void drawButtonTooltip(Canvas c, List<TitleButton> buttons) {
        for (TitleButton b : buttons) {
            if (b.disabled() == null || !hover(b.x(), 0, b.w(), TITLE_H)) continue;
            int w = c.width(b.disabled()) + 10, h = 14;
            int x = Math.max(2, Math.min(b.x(), width - w - 2)), y = TITLE_H + 2;
            c.fill(x + 1, y + 1, w, h, 0xFF000000);
            c.fill(x, y, w, h, theme.popup);
            c.frame(x, y, w, h, theme.border);
            c.text(x + 5, y + 3, b.disabled(), theme.text);
        }
    }

    // ---- Run and Stop, with a Link Card ----

    /** Why Run and Stop can't reach the computer, as the server last said, or null if they can. */
    private String unreachable() {
        if (linkRemoved != null) return linkRemoved;
        ProgrammerStatusPayload st = ProgrammerClient.status();
        return st == null || st.unreachable().isEmpty() ? null : st.unreachable();
    }

    /** Saves the open file if it changed (the computer runs the saved file), then runs it. */
    private void runProgram() {
        EditorTab tab = tab();
        if (tab == null) return;
        Runnable run = () -> ProgrammerClient.request("run", tab.path).thenAcceptAsync(r -> {
            usage(r);
            if (!r.ok()) say(sentence(r.message()), true);
            else panel.open();
        }, Minecraft.getInstance());
        if (tab.modified() && !readOnly(tab)) save(tab, run);
        else run.run();
    }

    private void stopProgram() {
        ProgrammerClient.request("stop").thenAcceptAsync(r -> {
            usage(r);
            if (!r.ok()) say(sentence(r.message()), true);
        }, Minecraft.getInstance());
    }

    private void drawTree(Canvas c) {
        int top = TITLE_H + 1;
        int bottom = height - STATUS_H - 1;
        c.fill(0, top, treeW, bottom - top, theme.panel);
        c.fill(treeW, top, 1, bottom - top, theme.divider);
        c.text(8, top + 5, c.fit(session.title().toUpperCase(Locale.ROOT), treeW - 12), theme.dim);
        int y = top + 18;
        int usageTop = bottom - 29;
        List<FileTree.Node> rows = tree.visible();
        int maxRows = Math.max(0, (usageTop - y) / ROW_H);
        treeScroll = Math.max(0, Math.min(treeScroll, rows.size() - maxRows));
        EditorTab tab = tab();
        for (int i = treeScroll; i < rows.size() && i < treeScroll + maxRows; i++) {
            FileTree.Node n = rows.get(i);
            boolean selected = tab != null && tab.path.equals(n.path());
            boolean hovered = !selected && hover(0, y, treeW, ROW_H);
            if (selected) {
                c.fill(0, y, treeW, ROW_H, theme.rowSelected);
                c.fill(0, y, 1, ROW_H, theme.accent);
            } else if (hovered) {
                c.fill(0, y, treeW, ROW_H, theme.hover);
            }
            int x = 6 + n.depth() * 10;
            boolean tooBig = !n.folder() && n.size() > ProgrammerProtocol.MAX_FILE;
            int bg = selected ? theme.rowSelected : hovered ? theme.hover : theme.panel;
            if (n.folder()) {
                if (tree.isOpen(n.path())) c.icon(x, y + 4, Icons.DOWN, '#', theme.dim);
                else c.icon(x + 1, y + 3, Icons.RIGHT, '#', theme.dim);
                c.icon(x + 8, y + 2, Icons.FOLDER, '#', theme.folder, 'o', bg);
            } else {
                int color = tooBig ? theme.faint : n.name().endsWith(".py") ? theme.pyFile : theme.otherFile;
                c.icon(x + 8, y + 1, Icons.FILE, '#', color, 'o', bg);
            }
            String label = n.name() + (tooBig ? "  " + Sizes.format(n.size()) : "");
            c.text(x + 19, y + 2, c.fit(label, treeW - x - 22), tooBig ? theme.faint : theme.text);
            y += ROW_H;
        }
        if (rows.isEmpty() && !readOnly()) {
            c.text(8, y + 2, c.fit("Right-click to add a file", treeW - 12), theme.faint);
        }
        // What the disc uses.
        c.fill(0, usageTop, treeW, 1, theme.divider);
        if (used >= 0) {
            c.text(8, usageTop + 5, c.fit(Sizes.format(used) + " of " + Sizes.format(capacity) + " used", treeW - 12), theme.dim);
            int barW = treeW - 16;
            c.fill(8, usageTop + 17, barW, 3, theme.line);
            int filled = capacity > 0 ? (int) Math.min(barW, Math.round(barW * (double) used / capacity)) : 0;
            c.fill(8, usageTop + 17, filled, 3, used > capacity ? theme.error : theme.accent);
        }
    }

    private int tabWidth(Canvas c, EditorTab t) {
        return 8 + 9 + c.width(t.name()) + 6 + 5 + 8;
    }

    private void drawTabs(Canvas c) {
        int top = TITLE_H + 1;
        int x = treeW + 1;
        c.fill(x, top, width - x, TAB_H, theme.panel);
        c.fill(x, top + TAB_H, width - x, 1, theme.divider);
        for (int i = 0; i < tabs.size(); i++) {
            EditorTab t = tabs.get(i);
            int w = tabWidth(c, t);
            if (x + w > width) break;
            boolean isActive = i == active, over = hover(x, top, w, TAB_H);
            int bg = isActive ? theme.editor : over ? theme.hover : theme.panel;
            c.fill(x, top, w, TAB_H + (isActive ? 1 : 0), bg);
            if (isActive) c.fill(x, top, w, 1, theme.accent);
            c.icon(x + 8, top + 4, Icons.FILE, '#', theme.pyFile, 'o', bg);
            c.text(x + 17, top + 4, t.name(), isActive || over ? theme.text : theme.dim);
            int mx = x + 17 + c.width(t.name()) + 5;
            if (over && hover(mx - 2, top, 9, TAB_H)) {
                c.icon(mx, top + 5, Icons.CLOSE, '#', theme.text);
            } else if (t.modified()) {
                c.icon(mx, top + 5, Icons.DOT, '#', theme.dim);
            } else if (over || isActive) {
                c.icon(mx, top + 5, Icons.CLOSE, '#', theme.dim);
            }
            c.fill(x + w, top, 1, TAB_H, theme.divider);
            x += w + 1;
        }
    }

    private void drawStatus(Canvas c) {
        int y = height - STATUS_H;
        c.fill(0, y - 1, width, 1, theme.divider);
        c.fill(0, y, width, STATUS_H, theme.chrome);
        EditorTab tab = tab();
        int x = 6;
        boolean recent = status != null && Util.getNanos() - statusAt < STATUS_NANOS;
        if (linkRemoved != null) {
            c.icon(x, y + 3, Icons.ERROR, '#', theme.error, 'w', theme.chrome);
            x += 10;
            x += c.text(x, y + 3, c.fit(linkRemoved, width / 2), theme.error) + 12;
        } else if (recent) {
            if (statusError) {
                c.icon(x, y + 3, Icons.ERROR, '#', theme.error, 'w', theme.chrome);
                x += 10;
            }
            x += c.text(x, y + 3, c.fit(status, width / 2), statusError ? theme.error : theme.text) + 12;
        } else if (!EditorLanguage.available()) {
            x += c.text(x, y + 3, "Highlighting and errors are unavailable while the language service restarts…", theme.dim) + 12;
        } else if (tab != null) {
            int errors = tab.diagnostics().size();
            if (errors > 0) {
                c.icon(x, y + 3, Icons.ERROR, '#', theme.error, 'w', theme.chrome);
                x += 10;
                x += c.text(x, y + 3, errors + (errors == 1 ? " error" : " errors"), theme.text) + 12;
            } else {
                x += c.text(x, y + 3, "No errors", theme.dim) + 12;
            }
        }
        if (tab != null) {
            c.text(x, y + 3, "Ln " + (tab.caret.line() + 1) + ", Col " + (tab.caret.col() + 1), theme.dim);
        }
        int rx = width - 6;
        String state = tab != null ? (readOnly(tab) ? "Read-only" : "") : readOnly() ? "Read-only" : "";
        if (tab != null && !readOnly(tab)) state = tab.saving ? "Saving…"
            : tab.modified() ? "Unsaved" : "Saved";
        if (used > capacity && capacity > 0) state = "Read-only, " + Sizes.format(used - capacity) + " over capacity";
        List<String[]> parts = new ArrayList<>(5);
        parts.add(new String[]{state, "state"});
        parts.add(new String[]{"ComputePy", "lang"});
        parts.add(new String[]{"4 spaces", "plain"});
        parts.add(new String[]{theme.label, "theme"});
        ProgrammerStatusPayload computer = ProgrammerClient.status();
        if (computer != null && !computer.linkRemoved()) parts.add(new String[]{computer.state(), "computer"});
        themeBtnX = -1;
        themeBtnW = 0;
        for (String[] p : parts) {
            if (p[0].isEmpty()) continue;
            int w = c.width(p[0]) - 1;
            rx -= w;
            boolean isTheme = p[1].equals("theme");
            if (isTheme) {
                themeBtnX = rx - 3;
                themeBtnW = w + 6;
            }
            boolean over = isTheme && hover(rx - 3, y, w + 6, STATUS_H);
            if (over) c.fill(rx - 3, y + 1, w + 6, STATUS_H - 2, theme.hover);
            c.text(rx, y + 3, p[0], p[1].equals("lang") || over ? theme.text : theme.dim);
            if (p[1].equals("lang")) {
                c.icon(rx - 8, y + 4, Icons.DOT, '#', EditorLanguage.available() ? theme.ok : theme.faint);
                rx -= 8;
            }
            rx -= 14;
        }
    }

    private void drawMenu(Canvas c) {
        int w = 10 + menu.stream().mapToInt(m -> c.width(m.label())).max().orElse(40) + 10;
        int h = menu.size() * ROW_H + 4;
        menuX = Math.min(menuX, width - w - 2);
        menuY = Math.min(menuY, height - h - 2);
        c.fill(menuX + 1, menuY + 1, w, h, 0xFF000000);
        c.fill(menuX, menuY, w, h, theme.popup);
        c.frame(menuX, menuY, w, h, theme.border);
        for (int i = 0; i < menu.size(); i++) {
            int y = menuY + 2 + i * ROW_H;
            if (mouseUx >= menuX && mouseUx < menuX + w && mouseUy >= y && mouseUy < y + ROW_H) {
                c.fill(menuX + 1, y, w - 2, ROW_H, theme.popupSelected);
            }
            c.text(menuX + 10, y + 2, menu.get(i).label(), theme.text);
        }
    }

    /** The dialog's box and its buttons' places: x, y, w, h, then x and w of each button. */
    private int[] dialogBox(Canvas c) {
        int w = 220, h = 30 + (dialog.message() != null ? 12 : 0) + (dialog.field() != null ? 16 : 0) + 16;
        int x = (width - w) / 2, y = (height - h) / 3;
        int[] box = new int[4 + dialog.buttons().size() * 2];
        box[0] = x;
        box[1] = y;
        box[2] = w;
        box[3] = h;
        int bx = x + w - 8;
        for (int i = dialog.buttons().size() - 1; i >= 0; i--) {
            int bw = c.width(dialog.buttons().get(i).label()) + 12;
            bx -= bw;
            box[4 + i * 2] = bx;
            box[5 + i * 2] = bw;
            bx -= 6;
        }
        return box;
    }

    private void drawDialog(Canvas c) {
        c.fill(0, 0, width + 1, height + 1, 0x88000000);
        int[] box = dialogBox(c);
        int x = box[0], y = box[1], w = box[2], h = box[3];
        c.fill(x + 1, y + 1, w, h, 0xFF000000);
        c.fill(x, y, w, h, theme.popup);
        c.frame(x, y, w, h, theme.border);
        c.text(x + 8, y + 7, c.fit(dialog.title(), w - 16), theme.text);
        int ty = y + 20;
        if (dialog.message() != null) {
            c.text(x + 8, ty, c.fit(dialog.message(), w - 16), theme.dim);
            ty += 12;
        }
        if (dialog.field() != null) dialog.field().draw(c, theme, x + 8, ty, w - 16, true, blinkOn());
        int by = y + h - 16;
        for (int i = 0; i < dialog.buttons().size(); i++) {
            int bx = box[4 + i * 2], bw = box[5 + i * 2];
            boolean over = mouseUx >= bx && mouseUx < bx + bw && mouseUy >= by && mouseUy < by + 12;
            c.fill(bx, by, bw, 12, i == 0 ? theme.accent : over ? theme.hover : theme.panel);
            c.frame(bx, by, bw, 12, i == 0 ? theme.accent : theme.border);
            c.text(bx + 6, by + 2, dialog.buttons().get(i).label(), i == 0 ? theme.editor : theme.text);
        }
    }

    // ---- input ----

    /** The text position at a point in units, or null outside the code; {@code nearest} rounds to a gap between characters. */
    private Pos textPosAt(int ux, int uy, boolean nearest) {
        EditorTab tab = tab();
        if (tab == null || ux < treeW + 1 || ux >= layout.scrollbarX || uy < layout.codeTop || uy >= layout.codeBottom) return null;
        return tab.posAt(ux - layout.codeX + 1, uy - layout.codeTop - 1, LINE_H, CELL, nearest);
    }

    @Override
    public boolean mouseClicked(double mx, double my, int button) {
        lastInput = Util.getNanos();
        int x = mouseUx, y = mouseUy;
        if (dialog != null) {
            Canvas c = new Canvas(null, font, scale);
            int[] box = dialogBox(c);
            int by = box[1] + box[3] - 16;
            for (int i = 0; i < dialog.buttons().size(); i++) {
                if (x >= box[4 + i * 2] && x < box[4 + i * 2] + box[5 + i * 2] && y >= by && y < by + 12) {
                    pressDialog(i);
                    return true;
                }
            }
            return true;
        }
        if (menu != null) {
            int w = 10 + menu.stream().mapToInt(m -> font.width(m.label())).max().orElse(40) + 10;
            int index = (y - menuY - 2) / ROW_H;
            List<MenuItem> items = menu;
            menu = null;
            if (x >= menuX && x < menuX + w && y >= menuY + 2 && index >= 0 && index < items.size()) items.get(index).action().run();
            return true;
        }
        EditorTab tab = tab();
        if (completion.click(x, y, tab, layout, treeW, width, this::replace)) return true;
        if (y < TITLE_H) {
            for (TitleButton b : titleButtons(new Canvas(null, font, scale))) {
                if (x >= b.x() && x < b.x() + b.w() && b.disabled() == null) b.action().run();
            }
            return true;
        }
        if (panel.click(x, y, treeW, layout.codeBottom, width, height - STATUS_H - 1)) return true;
        if (y >= height - STATUS_H) {
            if (themeBtnW > 0 && x >= themeBtnX && x < themeBtnX + themeBtnW) {
                // Only clicking the theme label cycles through the themes.
                theme = theme.next();
                settings.setTheme(theme);
            }
            return true;
        }
        if (x < treeW) {
            clickTree(x, y, button);
            return true;
        }
        int barTop = TITLE_H + 1 + TAB_H + 1;
        if (y < barTop) {
            clickTabs(x, button);
            return true;
        }
        if (findBar.click(y, barTop, layout.codeTop)) return true;
        findBar.blur();
        if (tab == null) return true;
        if (x >= layout.scrollbarX) {
            draggingScrollbar = true;
            scrollbarTo(y);
            return true;
        }
        Pos at = textPosAt(x, y, true);
        if (at == null) return true;
        long now = Util.getMillis();
        boolean doubleClick = now - lastClick < 300 && at.equals(lastClickPos);
        lastClick = now;
        lastClickPos = at;
        if (doubleClick) {
            String line = tab.doc.line(at.line());
            int a = at.col(), b = at.col();
            while (a > 0 && CodeView.isWord(line.charAt(a - 1))) a--;
            while (b < line.length() && CodeView.isWord(line.charAt(b))) b++;
            tab.anchor = new Pos(at.line(), a);
            tab.caret = new Pos(at.line(), b);
            return true;
        }
        move(tab, at, hasShiftDown(), false);
        selecting = true;
        return true;
    }

    private void scrollbarTo(int y) {
        EditorTab tab = tab();
        if (tab == null) return;
        int[] t = CodeView.thumb(tab, layout);
        double f = (y - t[0] - t[3] / 2.0) / Math.max(1, t[1] - t[3]);
        tab.scrollLine = (int) Math.round(Math.max(0, Math.min(1, f)) * Math.max(0, t[4] - layout.visibleLines()));
    }

    private void clickTree(int x, int y, int button) {
        int top = TITLE_H + 1 + 18;
        List<FileTree.Node> rows = tree.visible();
        int index = treeScroll + Math.floorDiv(y - top, ROW_H);
        FileTree.Node node = y >= top && index >= 0 && index < rows.size() && y < height - STATUS_H - 30 ? rows.get(index) : null;
        if (button == GLFW.GLFW_MOUSE_BUTTON_RIGHT) {
            openMenu(node, x, y);
            return;
        }
        if (node == null) return;
        if (node.folder()) tree.toggle(node.path());
        else openFile(node.path(), true);
    }

    private void clickTabs(int x, int button) {
        int tx = treeW + 1;
        Canvas c = new Canvas(null, font, scale);
        for (int i = 0; i < tabs.size(); i++) {
            int w = tabWidth(c, tabs.get(i));
            if (x >= tx && x < tx + w) {
                int closeX = tx + 17 + font.width(tabs.get(i).name()) + 5;
                if (button == GLFW.GLFW_MOUSE_BUTTON_MIDDLE || (x >= closeX - 2 && x < closeX + 7)) closeTab(i, false);
                else active = i;
                return;
            }
            tx += w + 1;
        }
    }

    private void pressDialog(int i) {
        Dialog d = dialog;
        dialog = null;
        Button b = d.buttons().get(i);
        if (b.action() != null) {
            b.action().run();
        } else if (d.submit() != null && d.field() != null) {
            String value = d.field().text().strip();
            if (!value.isEmpty() && !value.contains("/")) d.submit().accept(value);
            else if (!value.isEmpty()) say("Names can't contain '/'.", true);
        }
    }

    @Override
    public boolean mouseDragged(double mx, double my, int button, double dx, double dy) {
        double gui = Minecraft.getInstance().getWindow().getGuiScale();
        int x = (int) Math.floor(mx * gui / scale), y = (int) Math.floor(my * gui / scale);
        if (panel.drag(y, height - STATUS_H - 1)) return true;
        EditorTab tab = tab();
        if (tab == null) return true;
        if (draggingScrollbar) {
            scrollbarTo(y);
        } else if (selecting) {
            // Dragging past the top or bottom scrolls.
            if (y < layout.codeTop) tab.scrollLine = Math.max(0, tab.scrollLine - 1);
            if (y >= layout.codeBottom) tab.scrollLine = Math.min(tab.doc.lineCount() - 1, tab.scrollLine + 1);
            Pos at = textPosAt(Math.max(layout.codeX, Math.min(x, layout.scrollbarX - 1)),
                Math.max(layout.codeTop, Math.min(y, layout.codeBottom - 1)), true);
            if (at != null) {
                if (tab.anchor == null) tab.anchor = tab.caret;
                tab.caret = at;
            }
        }
        return true;
    }

    @Override
    public boolean mouseReleased(double mx, double my, int button) {
        selecting = false;
        draggingScrollbar = false;
        panel.release();
        return true;
    }

    @Override
    public boolean mouseScrolled(double mx, double my, double sx, double sy) {
        int lines = (int) Math.signum(-sy) * 3;
        if (panel.contains(mouseUx, mouseUy, treeW, layout.codeBottom)) return true;
        if (mouseUx < treeW) {
            treeScroll = Math.max(0, treeScroll + lines);
            return true;
        }
        EditorTab tab = tab();
        if (tab != null && completion.scroll(sy)) return true;
        if (tab != null) {
            if (hasShiftDown()) tab.scrollCol = Math.max(0, tab.scrollCol + lines * 2);
            else tab.scrollLine = Math.max(0, Math.min(tab.doc.lineCount() - 1, tab.scrollLine + lines));
        }
        return true;
    }

    @Override
    public boolean charTyped(char ch, int modifiers) {
        lastInput = Util.getNanos();
        if (ch < ' ') return true;
        if (dialog != null) {
            if (dialog.field() != null) dialog.field().type(ch);
            return true;
        }
        if (findBar.charTyped(ch)) return true;
        EditorTab tab = tab();
        if (tab == null) return true;
        if (!replace(tab, tab.selectionStart(), tab.selectionEnd(), String.valueOf(ch), true)) return true;
        if (CodeView.isWord(ch) || ch == '.') requestCompletion();
        else completion.close();
        return true;
    }

    @Override
    public boolean keyPressed(int key, int scan, int mods) {
        lastInput = Util.getNanos();
        // AltGr reaches us as Ctrl+Alt, and types characters on many layouts, so it is no shortcut.
        boolean ctrl = hasControlDown() && !hasAltDown(), shift = hasShiftDown();
        if (dialog != null) return keyDialog(key);
        if (menu != null) {
            if (key == GLFW.GLFW_KEY_ESCAPE) menu = null;
            return true;
        }
        if (findBar.keyPressed(findHost, key, ctrl, shift)) return true;
        EditorTab tab = tab();
        if (completion.keyPressed(key, tab, this::replace)) return true;
        if (ctrl) {
            switch (key) {
                case GLFW.GLFW_KEY_S -> save(tab, null);
                case GLFW.GLFW_KEY_Z -> {
                    if (shift) redo();
                    else undo();
                }
                case GLFW.GLFW_KEY_Y -> redo();
                case GLFW.GLFW_KEY_F -> findBar.openFind(tab, false);
                case GLFW.GLFW_KEY_H -> {
                    findBar.openFind(tab, false);
                    findBar.setReplaceOpen(!readOnly());
                }
                case GLFW.GLFW_KEY_EQUAL, GLFW.GLFW_KEY_KP_ADD -> settings.setZoom(settings.zoom() + 1);
                case GLFW.GLFW_KEY_MINUS, GLFW.GLFW_KEY_KP_SUBTRACT -> settings.setZoom(settings.zoom() - 1);
                case GLFW.GLFW_KEY_SPACE -> requestCompletion();
                default -> {
                }
            }
        }
        if (key == GLFW.GLFW_KEY_ESCAPE) {
            if (completion.isOpen()) completion.close();
            else if (findBar.isOpen()) findBar.close();
            else onClose();
            return true;
        }
        if (tab == null) return true;
        if (ctrl && keyEditCtrl(tab, key)) return true;
        String line = tab.doc.line(tab.caret.line());
        switch (key) {
            case GLFW.GLFW_KEY_LEFT -> {
                completion.close();
                if (tab.hasSelection() && !shift) move(tab, tab.selectionStart(), false, false);
                else if (tab.caret.col() > 0) {
                    move(tab, new Pos(tab.caret.line(), ctrl ? CodeView.wordStart(line, tab.caret.col()) : tab.caret.col() - 1), shift, false);
                } else if (tab.caret.line() > 0) {
                    move(tab, new Pos(tab.caret.line() - 1, Integer.MAX_VALUE), shift, false);
                }
            }
            case GLFW.GLFW_KEY_RIGHT -> {
                completion.close();
                if (tab.hasSelection() && !shift) move(tab, tab.selectionEnd(), false, false);
                else if (tab.caret.col() < line.length()) {
                    move(tab, new Pos(tab.caret.line(), ctrl ? CodeView.wordEnd(line, tab.caret.col()) : tab.caret.col() + 1), shift, false);
                } else if (tab.caret.line() + 1 < tab.doc.lineCount()) {
                    move(tab, new Pos(tab.caret.line() + 1, 0), shift, false);
                }
            }
            case GLFW.GLFW_KEY_UP -> move(tab, new Pos(tab.caret.line() - 1, tab.wantCol), shift, true);
            case GLFW.GLFW_KEY_DOWN -> move(tab, new Pos(tab.caret.line() + 1, tab.wantCol), shift, true);
            case GLFW.GLFW_KEY_PAGE_UP -> move(tab, new Pos(tab.caret.line() - layout.visibleLines(), tab.wantCol), shift, true);
            case GLFW.GLFW_KEY_PAGE_DOWN -> move(tab, new Pos(tab.caret.line() + layout.visibleLines(), tab.wantCol), shift, true);
            case GLFW.GLFW_KEY_HOME -> {
                int indent = line.length() - line.stripLeading().length();
                int col = ctrl ? 0 : tab.caret.col() == indent ? 0 : indent;
                move(tab, ctrl ? new Pos(0, 0) : new Pos(tab.caret.line(), col), shift, false);
            }
            case GLFW.GLFW_KEY_END -> move(tab, ctrl ? tab.doc.end() : new Pos(tab.caret.line(), line.length()), shift, false);
            case GLFW.GLFW_KEY_ENTER, GLFW.GLFW_KEY_KP_ENTER -> {
                completion.close();
                CodeView.newline(tab, this::replace);
            }
            case GLFW.GLFW_KEY_BACKSPACE -> {
                CodeView.backspace(tab, ctrl, this::replace);
                if (completion.isOpen()) requestCompletion();
            }
            case GLFW.GLFW_KEY_DELETE -> CodeView.delete(tab, ctrl, this::replace);
            case GLFW.GLFW_KEY_TAB -> {
                if (shift) CodeView.indentLines(tab, true, this::replace);
                else if (tab.hasSelection() && tab.selectionStart().line() != tab.selectionEnd().line()) {
                    CodeView.indentLines(tab, false, this::replace);
                } else {
                    insert(tab, " ".repeat(4 - tab.caret.col() % 4), false);
                }
            }
            default -> {
                return super.keyPressed(key, scan, mods);
            }
        }
        return true;
    }

    private boolean keyEditCtrl(EditorTab tab, int key) {
        Minecraft mc = Minecraft.getInstance();
        switch (key) {
            case GLFW.GLFW_KEY_A -> {
                tab.anchor = new Pos(0, 0);
                tab.caret = tab.doc.end();
            }
            case GLFW.GLFW_KEY_C -> {
                if (tab.hasSelection()) mc.keyboardHandler.setClipboard(tab.doc.get(tab.selectionStart(), tab.selectionEnd()));
            }
            case GLFW.GLFW_KEY_X -> {
                if (tab.hasSelection()) {
                    mc.keyboardHandler.setClipboard(tab.doc.get(tab.selectionStart(), tab.selectionEnd()));
                    insert(tab, "", false);
                }
            }
            case GLFW.GLFW_KEY_V -> insert(tab, mc.keyboardHandler.getClipboard(), false);
            case GLFW.GLFW_KEY_SLASH -> CodeView.toggleComment(tab, this::replace);
            default -> {
                return false;
            }
        }
        return true;
    }

    private void undo() {
        EditorTab tab = tab();
        if (tab == null || readOnly(tab)) return;
        Pos p = tab.doc.undo();
        if (p != null) move(tab, p, false, false);
        completion.close();
    }

    private void redo() {
        EditorTab tab = tab();
        if (tab == null || readOnly(tab)) return;
        Pos p = tab.doc.redo();
        if (p != null) move(tab, p, false, false);
        completion.close();
    }

    private boolean keyDialog(int key) {
        LineField f = dialog.field();
        switch (key) {
            case GLFW.GLFW_KEY_ESCAPE -> dialog = null;
            case GLFW.GLFW_KEY_ENTER, GLFW.GLFW_KEY_KP_ENTER -> pressDialog(0);
            case GLFW.GLFW_KEY_BACKSPACE -> {
                if (f != null) f.backspace();
            }
            case GLFW.GLFW_KEY_DELETE -> {
                if (f != null) f.delete();
            }
            case GLFW.GLFW_KEY_LEFT -> {
                if (f != null) f.left();
            }
            case GLFW.GLFW_KEY_RIGHT -> {
                if (f != null) f.right();
            }
            case GLFW.GLFW_KEY_V -> {
                if (f != null && hasControlDown()) f.paste(Minecraft.getInstance().keyboardHandler.getClipboard());
            }
            default -> {
            }
        }
        return true;
    }

    // ---- for the client test ----

    /** The open tab's text, or null. */
    public String text() {
        EditorTab tab = tab();
        return tab == null ? null : tab.doc.text();
    }

    /** Opens a file as if clicked in the tree. */
    public void openForTest(String path) {
        openFile(path, true);
    }

    /** Types text as if from the keyboard. */
    public void typeForTest(String text) {
        for (char ch : text.toCharArray()) {
            if (ch == '\n') keyPressed(GLFW.GLFW_KEY_ENTER, 0, 0);
            else charTyped(ch, 0);
        }
    }

    /** Whether the editor is open on a Link Card's computer. */
    public boolean linkedForTest() {
        return session.linked();
    }

    /** Presses Run; false while it is greyed. */
    public boolean runForTest() {
        if (unreachable() != null || tab() == null) return false;
        runProgram();
        return true;
    }

    /** Whether the output panel shows a piece of text containing {@code text}. */
    public boolean panelShowsForTest(String text) {
        return panel.showsForTest(text);
    }

    /** Saves the open tab. */
    public void saveForTest() {
        save(tab(), null);
    }

    /** Whether the open tab has an error underlined, and whether its changes are saved. */
    public boolean hasErrorForTest() {
        EditorTab tab = tab();
        return tab != null && !tab.diagnostics().isEmpty();
    }

    public boolean savedForTest() {
        EditorTab tab = tab();
        return tab != null && !tab.modified() && !tab.saving;
    }

    /** Points the mouse at the first error, so its tooltip shows. */
    public void hoverErrorForTest() {
        EditorTab tab = tab();
        if (tab == null || tab.diagnostics().isEmpty()) return;
        LanguageClient.Diagnostic d = tab.diagnostics().getFirst();
        testMouse = new int[]{layout.colX(tab, d.col()) + 2, layout.lineY(tab, d.line()) + 4};
    }
}
