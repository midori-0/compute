package io.github.midori0.compute.client;

import com.mojang.blaze3d.platform.NativeImage;
import com.mojang.blaze3d.systems.RenderSystem;
import io.github.midori0.compute.Compute;
import net.minecraft.Util;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.Font;
import net.minecraft.client.gui.GuiGraphics;
import net.minecraft.client.renderer.texture.DynamicTexture;
import net.minecraft.resources.ResourceLocation;

/**
 * Draws a computer's screen, wherever it is shown: the computer's own window, and the
 * Handheld Programmer's output panel. Each screen pixel is a whole-number block of window
 * pixels, so pixels stay crisp, and text is clipped to the screen. Draw order follows the VM: the pixel layer, then each piece
 * of text from oldest to newest, each followed by the pixels drawn after it, then the
 * cursor, a blinking vertical bar.
 */
public final class ScreenView {
    private final ScreenState state;
    private final String name;
    private DynamicTexture texture;
    private ResourceLocation textureId;

    /** @param name names the texture, unique among the screens shown at once */
    public ScreenView(ScreenState state, String name) {
        this.state = state;
        this.name = name;
    }

    public ScreenState state() {
        return state;
    }

    /**
     * Draws the screen with its top-left corner at {@code (originX, originY)}, each screen
     * pixel {@code scale} units wide. The caller sets the pose so a unit is a window pixel.
     */
    public void draw(GuiGraphics g, Font font, int originX, int originY, int scale) {
        draw(g, font, originX, originY, scale, Minecraft.getInstance().getWindow().getHeight());
    }

    /**
     * As {@link #draw(GuiGraphics, Font, int, int, int)}, into a framebuffer {@code surfaceHeight}
     * pixels high, in which a unit is a pixel.
     */
    public void draw(GuiGraphics g, Font font, int originX, int originY, int scale, int surfaceHeight) {
        ensureTexture();
        if (state.takePixelsChanged()) upload();
        int w = state.width(), h = state.height();
        g.blit(textureId, originX, originY, w * scale, h * scale, 0, 0, w, h, w, h);
        g.flush();
        // Text may run past the screen's edges (programs draw it anywhere, and a long line
        // goes on beyond the right edge), so it is clipped to the screen. GuiGraphics'
        // scissor takes GUI units, which can't say exactly where the screen is in window
        // pixels; RenderSystem's takes window pixels, counted up from the bottom.
        RenderSystem.enableScissor(originX, surfaceHeight - (originY + h * scale), w * scale, h * scale);
        boolean pendingFlush = false;
        for (ScreenState.Text text : state.texts()) {
            drawText(g, font, text, originX, originY, scale);
            pendingFlush = true;
            if (text.hasMask()) {
                drawPixelsOver(g, text, originX, originY, scale);
                // Flushing keeps text and pixels in draw order; they use different buffers.
                g.flush();
                pendingFlush = false;
            }
        }
        if (pendingFlush) g.flush();
        RenderSystem.disableScissor();
        if (state.cursorVisible() && (Util.getMillis() / 500) % 2 == 0) {
            int x = originX + state.cursorX() * scale;
            int y = originY + state.cursorY() * scale;
            int barWidth = Math.max(1, scale / 2);
            g.fill(x, y, x + barWidth, y + state.cursorLineHeight() * scale, 0xFF000000 | state.cursorColor());
        }
    }

    /** Frees the texture; the next draw makes it again. */
    public void release() {
        if (textureId != null) {
            Minecraft.getInstance().getTextureManager().release(textureId);
            textureId = null;
            texture = null;
        }
    }

    private void ensureTexture() {
        if (texture != null && texture.getPixels() != null
            && texture.getPixels().getWidth() == state.width() && texture.getPixels().getHeight() == state.height()) {
            return;
        }
        release();
        texture = new DynamicTexture(new NativeImage(state.width(), state.height(), false));
        textureId = ResourceLocation.fromNamespaceAndPath(Compute.MOD_ID, "screen/" + name);
        Minecraft.getInstance().getTextureManager().register(textureId, texture);
        state.takePixelsChanged();
        upload();
    }

    private void upload() {
        NativeImage image = texture.getPixels();
        for (int y = 0; y < state.height(); y++) {
            for (int x = 0; x < state.width(); x++) {
                int rgb = state.pixel(x, y);
                // NativeImage stores ABGR.
                image.setPixelRGBA(x, y, 0xFF000000 | (rgb & 0xFF) << 16 | (rgb & 0xFF00) | (rgb >> 16 & 0xFF));
            }
        }
        texture.upload();
    }

    private static void drawText(GuiGraphics g, Font font, ScreenState.Text text, int originX, int originY, int scale) {
        g.pose().pushPose();
        g.pose().translate(originX + text.x * scale, originY + text.y * scale, 0);
        // Minecraft's font is 9 units per line.
        float k = text.lineHeight * scale / 9f;
        g.pose().scale(k, k, 1);
        g.drawString(font, text.text, 0, 0, 0xFF000000 | text.color, false);
        g.pose().popPose();
    }

    /** Redraws the pixels drawn after `text`, in runs of one colour. */
    private void drawPixelsOver(GuiGraphics g, ScreenState.Text text, int originX, int originY, int scale) {
        // The mask starts at the first of the text's columns inside the screen.
        int left = Math.max(text.x, 0);
        for (int by = 0; by < text.maskHeight; by++) {
            int py = text.y + by;
            if (py < 0 || py >= state.height()) continue;
            int bx = 0;
            while (bx < text.maskWidth) {
                int px = left + bx;
                if (!text.masked(bx, by) || px < 0 || px >= state.width()) {
                    bx++;
                    continue;
                }
                int color = state.pixel(px, py);
                int end = bx + 1;
                while (end < text.maskWidth && left + end < state.width() && text.masked(end, by)
                    && state.pixel(left + end, py) == color) {
                    end++;
                }
                int x0 = originX + px * scale, y0 = originY + py * scale;
                g.fill(x0, y0, x0 + (end - bx) * scale, y0 + scale, 0xFF000000 | color);
                bx = end;
            }
        }
    }
}
