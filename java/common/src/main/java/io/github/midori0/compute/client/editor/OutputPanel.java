package io.github.midori0.compute.client.editor;

import io.github.midori0.compute.client.ProgrammerClient;
import io.github.midori0.compute.client.ScreenState;
import io.github.midori0.compute.client.ScreenView;
import net.minecraft.client.gui.Font;
import net.minecraft.client.gui.GuiGraphics;

/**
 * The Handheld Programmer's Link Card output panel: shows the linked computer's live screen
 * (view only) below the editor, resizable from its top border.
 */
final class OutputPanel {
    private static final int HEADER_H = 13, MIN_H = 40;

    private final ProgrammerClient.Session session;
    private boolean open;
    private boolean hasScreen;
    private boolean resizing;
    /** The panel's height in units; 0 until it first opens. */
    private int height;
    private final ScreenState state = new ScreenState(1, 1);
    private ScreenView view;

    OutputPanel(ProgrammerClient.Session session) {
        this.session = session;
    }

    boolean isOpen() {
        return open;
    }

    boolean isResizing() {
        return resizing;
    }

    /** Computes the height taken from the bottom of the code area when open. */
    int layoutHeight(int codeTop, int fullBottom) {
        if (!open) return 0;
        if (height <= 0) height = (fullBottom - codeTop) * 2 / 5;
        height = Math.max(MIN_H, Math.min(height, fullBottom - codeTop - 40));
        return height;
    }

    /** A screen update from the server, for the panel while it shows that computer. */
    void screenUpdate(int computer, byte[] update) {
        if (!open || computer != session.computer()) return;
        state.apply(update);
        hasScreen = true;
    }

    /** Opens the panel, asking the server to stream the computer's screen. */
    void open() {
        if (!session.linked() || open) return;
        open = true;
        ProgrammerClient.request("watch");
    }

    void close() {
        if (!open) return;
        open = false;
        hasScreen = false;
        ProgrammerClient.request("unwatch");
        if (view != null) view.release();
    }

    void draw(Canvas c, Font font, EditorTheme theme, int treeW, int codeBottom, int width, int fullBottom,
              int scale, HoverCheck hover) {
        if (!open) return;
        int x0 = treeW + 1, top = codeBottom, w = width - x0, h = fullBottom - top;
        c.fill(x0, top, w, h, theme.panel);
        boolean edge = resizing || hover.test(x0, top - 1, w, 3);
        c.fill(x0, top, w, 1, edge ? theme.accent : theme.divider);
        c.text(x0 + 8, top + 3, "Computer " + session.computer(), theme.dim);
        boolean overClose = hover.test(width - 16, top + 1, 11, HEADER_H - 2);
        if (overClose) c.fill(width - 16, top + 1, 11, HEADER_H - 2, theme.hover);
        c.icon(width - 13, top + 4, Icons.CLOSE, '#', overClose ? theme.text : theme.dim);
        if (!hasScreen) return;
        // The screen, as large as fits, in whole window pixels per screen pixel.
        int areaX = (x0 + 4) * scale, areaY = (top + HEADER_H) * scale;
        int areaW = (w - 8) * scale, areaH = (h - HEADER_H - 4) * scale;
        int sw = state.width(), sh = state.height();
        int px = Math.max(1, Math.min(areaW / sw, areaH / sh));
        int ox = areaX + (areaW - sw * px) / 2, oy = areaY + (areaH - sh * px) / 2;
        if (view == null) view = new ScreenView(state, "panel-" + session.computer());
        GuiGraphics g = c.graphics();
        g.pose().pushPose();
        // Window pixels, so screen pixels are whole blocks of them.
        g.pose().scale(1f / scale, 1f / scale, 1);
        g.fill(ox - 1, oy - 1, ox + sw * px + 1, oy + sh * px + 1, theme.border);
        view.draw(g, font, ox, oy, px);
        g.pose().popPose();
    }

    boolean click(int x, int y, int treeW, int codeBottom, int width, int fullBottom) {
        if (!open || x <= treeW || y < codeBottom - 1 || y >= fullBottom) return false;
        if (y <= codeBottom + 1) resizing = true;
        else if (x >= width - 16 && x < width - 5 && y < codeBottom + HEADER_H) close();
        // The panel only shows the screen: clicks in it go nowhere.
        return true;
    }

    boolean drag(int y, int fullBottom) {
        if (!resizing) return false;
        height = fullBottom - y;
        return true;
    }

    void release() {
        resizing = false;
    }

    boolean contains(int ux, int uy, int treeW, int codeBottom) {
        return open && ux > treeW && uy >= codeBottom;
    }

    boolean showsForTest(String text) {
        if (!open || !hasScreen) return false;
        for (ScreenState.Text t : state.texts()) if (t.text.contains(text)) return true;
        return false;
    }

    @FunctionalInterface
    interface HoverCheck {
        boolean test(int x, int y, int w, int h);
    }
}
