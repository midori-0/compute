package io.github.midori0.compute.client.editor;

import net.minecraft.client.gui.Font;
import net.minecraft.client.gui.GuiGraphics;

import java.util.Arrays;
import java.util.HashMap;
import java.util.Map;

/**
 * Draws the editor in <em>units</em>: one unit is one pixel of Minecraft's font, and a
 * whole number of window pixels ({@link #scale}). Everything is placed on whole units, so
 * every edge lands on a window pixel and nothing is blurred, at any window size.
 */
final class Canvas {
    /** Width of one character's slot in code, in units. */
    static final int CELL = 6;

    private final GuiGraphics g;
    private final Font font;
    final int scale;
    /** Cached ASCII single-character strings to avoid per-glyph allocations. */
    private static final String[] ASCII_STRINGS = new String[128];
    /** Cached centring offsets for ASCII glyphs (-1 = uncached). */
    private static final int[] ASCII_OFFSETS = new int[128];
    /** Centring offsets of non-ASCII characters in their slots. */
    private static final Map<Character, Integer> OFFSETS = new HashMap<>();
    private static Font cachedFont;

    static {
        for (int i = 0; i < ASCII_STRINGS.length; i++) ASCII_STRINGS[i] = String.valueOf((char) i);
        Arrays.fill(ASCII_OFFSETS, -1);
    }

    Canvas(GuiGraphics g, Font font, int scale) {
        this.g = g;
        this.font = font;
        this.scale = scale;
        if (font != cachedFont) {
            clearCache();
            cachedFont = font;
        }
    }

    /** Clears cached glyph centring offsets (called when client resources / fonts reload). */
    static void clearCache() {
        Arrays.fill(ASCII_OFFSETS, -1);
        OFFSETS.clear();
    }

    GuiGraphics graphics() {
        return g;
    }

    void fill(int x, int y, int w, int h, int color) {
        if (w > 0 && h > 0) g.fill(x, y, x + w, y + h, color);
    }

    void frame(int x, int y, int w, int h, int color) {
        fill(x, y, w, 1, color);
        fill(x, y + h - 1, w, 1, color);
        fill(x, y, 1, h, color);
        fill(x + w - 1, y, 1, h, color);
    }

    /** A pixel icon; {@code colors} pairs each character of the art with its colour. */
    void icon(int x, int y, String[] art, Object... colors) {
        for (int row = 0; row < art.length; row++) {
            String line = art[row];
            for (int col = 0; col < line.length(); col++) {
                char c = line.charAt(col);
                for (int i = 0; i + 1 < colors.length; i += 2) {
                    if ((Character) colors[i] == c) {
                        fill(x + col, y + row, 1, 1, (Integer) colors[i + 1]);
                        break;
                    }
                }
            }
        }
    }

    /** Minecraft's font as it is (proportional), for the editor's chrome. Returns the width. */
    int text(int x, int y, String s, int color) {
        g.drawString(font, s, x, y, color, false);
        return font.width(s);
    }

    int width(String s) {
        return font.width(s);
    }

    /** {@code s} cut to fit {@code max} units, ending in "…" when cut. */
    String fit(String s, int max) {
        if (max <= 0 || s.isEmpty()) return "";
        if (font.width(s) <= max) return s;
        String dots = "…";
        int dotsWidth = font.width(dots);
        if (dotsWidth > max) return "";
        return font.plainSubstrByWidth(s, max - dotsWidth) + dots;
    }

    /** One character of code, centred in its slot. */
    void glyph(int x, int y, char c, int color) {
        if (c == ' ') return;
        String s;
        int offset;
        if (c < 128) {
            s = ASCII_STRINGS[c];
            offset = ASCII_OFFSETS[c];
            if (offset < 0) {
                int ink = font.width(s) - 1;
                offset = Math.max(0, (CELL - 1 - ink) / 2);
                ASCII_OFFSETS[c] = offset;
            }
        } else {
            s = String.valueOf(c);
            Integer cached = OFFSETS.get(c);
            if (cached == null) {
                int ink = font.width(s) - 1;
                offset = Math.max(0, (CELL - 1 - ink) / 2);
                OFFSETS.put(c, offset);
            } else {
                offset = cached;
            }
        }
        g.drawString(font, s, x + offset, y, color, false);
    }

    /** Code text, one character per slot. */
    void mono(int x, int y, String s, int color) {
        for (int i = 0; i < s.length(); i++) glyph(x + i * CELL, y, s.charAt(i), color);
    }

    /**
     * Draws everything {@code body} draws in one batch, for runs of many glyphs. Marked
     * deprecated in 1.21.1, but it is still how vanilla's debug overlay draws its many
     * lines: without it every glyph is its own draw call.
     */
    @SuppressWarnings("deprecation")
    void batch(Runnable body) {
        g.drawManaged(body);
    }
}
