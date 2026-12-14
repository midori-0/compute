package io.github.midori0.compute.client;

import io.github.midori0.compute.Compute;
import io.github.midori0.compute.bridge.Messages;
import io.github.midori0.compute.bridge.Values;
import io.github.midori0.compute.computer.ComputerMenu;
import io.github.midori0.compute.network.ComputerInputPayload;
import io.github.midori0.compute.network.ComputerPowerPayload;
import io.github.midori0.compute.parts.ComputerSpecs;
import net.minecraft.client.gui.GuiGraphics;
import net.minecraft.client.gui.screens.inventory.AbstractContainerScreen;
import net.minecraft.client.resources.sounds.SimpleSoundInstance;
import net.minecraft.network.chat.Component;
import net.minecraft.network.chat.MutableComponent;
import net.minecraft.util.FormattedCharSequence;
import net.minecraft.network.protocol.common.ServerboundCustomPayloadPacket;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.sounds.SoundEvents;
import net.minecraft.world.entity.player.Inventory;
import org.lwjgl.glfw.GLFW;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.HashSet;
import java.util.List;
import java.util.Set;

/**
 * A computer's screen in its GUI window.
 *
 * <p>The screen ({@link ScreenView}) is as large as fits in 80% of the window, in whole
 * window pixels per screen pixel, framed by a bezel, the same on every computer, whose
 * pixels are a fixed number of the GUI's, whatever the screen's. Its size comes from the
 * computer's graphics card.
 * Keys, typed characters, pastes and mouse input go to the computer. The power button in
 * the bezel's chin turns it on and off, and its symbol is lit while the computer runs.
 *
 * <p>A computer missing a part couldn't turn on: its screen says which part, instead.
 */
public final class ComputerScreen extends AbstractContainerScreen<ComputerMenu> {
    /** The largest share of the window's width and height the screen may cover. */
    private static final double MAX_FRACTION = 0.8;
    /** The bezel around the screen. */
    private static final ResourceLocation BEZEL = ResourceLocation.fromNamespaceAndPath(Compute.MOD_ID, "computer/bezel");
    /** The bezel's edges in its own pixels, as its nine-slice sprite has them: a deep chin for the power button. */
    private static final int BEZEL_SIDE = 4, BEZEL_CHIN = 12;
    /**
     * GUI pixels per bezel pixel, so the bezel looks the same around every computer's screen.
     * Two keeps the look it had around a 192 by 108 screen in a 1600 by 900 window.
     */
    private static final int BEZEL_GUI_PIXELS = 2;
    /** The power button, whose symbol is green while the computer runs, and lighter under the mouse. */
    private static final ResourceLocation BUTTON_ON = sprite("computer/power_button_on");
    private static final ResourceLocation BUTTON_OFF = sprite("computer/power_button_off");
    private static final ResourceLocation BUTTON_ON_HOVER = sprite("computer/power_button_on_hover");
    private static final ResourceLocation BUTTON_OFF_HOVER = sprite("computer/power_button_off_hover");
    /**
     * The button's size in bezel pixels, how far its right edge is in from the bezel's inner
     * edge, and how far below that edge it is.
     */
    private static final int BUTTON_SIZE = 7, BUTTON_INSET = 2, BUTTON_GAP = 2;
    /** Longest paste sent to the computer, in characters. */
    private static final int MAX_PASTE = 4096;

    private final ScreenState state;
    private final ScreenView view;
    private final Set<Integer> heldKeys = new HashSet<>();
    /** What the screen says instead of a program, when the computer is missing parts; else null. */
    private final Component missingMessage;
    private int powerState;
    /**
     * Whether the screen is dark: the computer turned off as computers do, by its power
     * button, {@code computer.shutdown()} or its program ending. One that stopped on an
     * error keeps showing what it said.
     */
    private boolean dark;
    /** Screen-pixel size in window pixels, and the screen's top-left corner in window pixels. */
    private int scale = 1, originX, originY;
    /**
     * Bezel-pixel size in window pixels, the size of the bezel's opening in bezel pixels, and
     * the opening's top-left corner in window pixels.
     */
    private int bezel = 1, openingW, openingH, openingX, openingY;
    private int lastDragX = -1, lastDragY = -1;

    private static ResourceLocation sprite(String path) {
        return ResourceLocation.fromNamespaceAndPath(Compute.MOD_ID, path);
    }

    public ComputerScreen(ComputerMenu menu, Inventory inventory, Component title) {
        super(menu, inventory, title);
        this.state = new ScreenState(menu.width(), menu.height());
        this.view = new ScreenView(state, Integer.toUnsignedString(menu.computer()));
        this.powerState = menu.initialState();
        this.dark = powerState == Messages.STATE_OFF;
        this.missingMessage = menu.missing().isEmpty() ? null : needsParts(menu.missing());
    }

    /** "This computer needs memory and a graphics card to turn on." */
    static Component needsParts(Set<ComputerSpecs.Part> missing) {
        List<Component> names = new ArrayList<>();
        for (ComputerSpecs.Part p : missing) {
            names.add(Component.translatable(switch (p) {
                case HARD_DRIVE -> "part.compute.a_hard_drive";
                case MEMORY -> "part.compute.memory";
                case GRAPHICS_CARD -> "part.compute.a_graphics_card";
            }));
        }
        MutableComponent list = names.getFirst().copy();
        for (int i = 1; i < names.size(); i++) {
            list = i == names.size() - 1
                ? Component.translatable("message.compute.and", list, names.get(i))
                : Component.translatable("message.compute.comma", list, names.get(i));
        }
        return Component.translatable("message.compute.needs_parts", list);
    }

    public int computer() {
        return menu.computer();
    }

    /** For the client test: the missing-parts message, or null when the computer is on. */
    public String missingForTest() {
        return missingMessage == null ? null : missingMessage.getString();
    }

    /** For the client test: whether the screen shows the computer running. */
    public boolean onForTest() {
        return isOn();
    }

    /** For the client test: whether the screen is dark, as an off computer's is. */
    public boolean darkForTest() {
        return dark;
    }

    /** For the client test: the middle of the power button, in window pixels. */
    public double[] powerButtonForTest() {
        return new double[] {openingX + (buttonX() + BUTTON_SIZE / 2.0) * bezel,
            openingY + (buttonY() + BUTTON_SIZE / 2.0) * bezel};
    }

    /** For the client test: clicks the middle of the power button, as a player would. */
    public void pressPowerForTest() {
        double guiScale = minecraft.getWindow().getGuiScale();
        double[] at = powerButtonForTest();
        mouseClicked(at[0] / guiScale, at[1] / guiScale, GLFW.GLFW_MOUSE_BUTTON_LEFT);
        mouseReleased(at[0] / guiScale, at[1] / guiScale, GLFW.GLFW_MOUSE_BUTTON_LEFT);
    }

    /** For the client test: the text on the screen, line after line. */
    public String textForTest() {
        StringBuilder out = new StringBuilder();
        for (ScreenState.Text t : state.texts()) out.append(t.text).append('\n');
        return out.toString();
    }

    private boolean isOn() {
        return powerState == Messages.STATE_RUNNING && missingMessage == null;
    }

    /** Applies a screen update from the server. */
    void applyUpdate(byte[] update) {
        state.apply(update);
    }

    /**
     * Records the computer's power state ({@code Messages.STATE_*}), and why it stopped: an
     * error's report, or empty.
     */
    void setPowerState(int state, String message) {
        this.powerState = state;
        if (state == Messages.STATE_RUNNING) {
            dark = false;
        } else if (state == Messages.STATE_OFF && message.isEmpty()) {
            dark = true;
            // Nothing of the last picture comes back when the computer starts again.
            this.state.clear();
        }
    }

    @Override
    protected void init() {
        super.init();
        layout();
    }

    private void layout() {
        int rawW = minecraft.getWindow().getWidth();
        int rawH = minecraft.getWindow().getHeight();
        int w = state.width(), h = state.height();
        bezel = BEZEL_GUI_PIXELS * Math.max(1, (int) minecraft.getWindow().getGuiScale());
        // The screen covers at most 80% of the window, and its bezel must still fit.
        scale = Math.max(1, Math.min((int) (rawW * MAX_FRACTION) / w, (int) (rawH * MAX_FRACTION) / h));
        while (scale > 1 && (opening(w * scale) + 2 * BEZEL_SIDE) * bezel > rawW
            || scale > 1 && (opening(h * scale) + BEZEL_SIDE + BEZEL_CHIN) * bezel > rawH) {
            scale--;
        }
        openingW = opening(w * scale);
        openingH = opening(h * scale);
        // The screen and its bezel are centred together; the chin makes the bezel deeper below.
        openingX = (rawW - (openingW + 2 * BEZEL_SIDE) * bezel) / 2 + BEZEL_SIDE * bezel;
        openingY = (rawH - (openingH + BEZEL_SIDE + BEZEL_CHIN) * bezel) / 2 + BEZEL_SIDE * bezel;
        // The screen is centred in the opening, which is in whole bezel pixels: what is left
        // over is a thin black margin.
        originX = openingX + (openingW * bezel - w * scale) / 2;
        originY = openingY + (openingH * bezel - h * scale) / 2;
    }

    /** How many bezel pixels the bezel's opening needs to hold {@code windowPixels} of screen. */
    private int opening(int windowPixels) {
        return (windowPixels + bezel - 1) / bezel;
    }

    /** The power button's top-left corner, in bezel pixels from the opening's. */
    private int buttonX() {
        return openingW - BUTTON_INSET - BUTTON_SIZE;
    }

    private int buttonY() {
        return openingH + BUTTON_GAP;
    }

    /** Whether the mouse, at a GUI coordinate, is over the power button of a computer that has its parts. */
    private boolean overButton(double mouseX, double mouseY) {
        if (missingMessage != null) return false;
        double guiScale = minecraft.getWindow().getGuiScale();
        double x = (mouseX * guiScale - openingX) / bezel - buttonX();
        double y = (mouseY * guiScale - openingY) / bezel - buttonY();
        return x >= 0 && x < BUTTON_SIZE && y >= 0 && y < BUTTON_SIZE;
    }

    @Override
    public void render(GuiGraphics g, int mouseX, int mouseY, float partialTick) {
        renderBackground(g, mouseX, mouseY, partialTick);
        layout();
        float guiScale = (float) minecraft.getWindow().getGuiScale();
        g.pose().pushPose();
        // Work in window pixels so screen pixels map to whole blocks of them.
        g.pose().scale(1 / guiScale, 1 / guiScale, 1);
        int w = state.width(), h = state.height();
        // The bezel belongs to the GUI, not the program.
        boolean hovered = overButton(mouseX, mouseY);
        drawBezel(g, hovered);
        if (missingMessage != null || dark) g.fill(originX, originY, originX + w * scale, originY + h * scale, 0xFF000000);
        else view.draw(g, font, originX, originY, scale);
        g.pose().popPose();
        if (missingMessage != null) drawMissing(g, guiScale, w * scale, h * scale);
        if (hovered) {
            g.renderTooltip(font, Component.translatable(isOn() ? "gui.compute.turn_off" : "gui.compute.turn_on"),
                mouseX, mouseY);
        }
    }

    /** Draws the bezel and its power button around the screen, in bezel pixels. */
    private void drawBezel(GuiGraphics g, boolean hovered) {
        g.pose().pushPose();
        g.pose().translate(openingX, openingY, 0);
        g.pose().scale(bezel, bezel, 1);
        g.blitSprite(BEZEL, -BEZEL_SIDE, -BEZEL_SIDE, openingW + 2 * BEZEL_SIDE, openingH + BEZEL_SIDE + BEZEL_CHIN);
        // Behind the screen, which the program draws, and the margin around it.
        g.fill(0, 0, openingW, openingH, 0xFF000000);
        ResourceLocation button = isOn() ? (hovered ? BUTTON_ON_HOVER : BUTTON_ON)
            : (hovered ? BUTTON_OFF_HOVER : BUTTON_OFF);
        g.blitSprite(button, buttonX(), buttonY(), BUTTON_SIZE, BUTTON_SIZE);
        g.pose().popPose();
    }

    /** The missing-parts message, white on the black screen, centred, in the GUI's text size. */
    private void drawMissing(GuiGraphics g, float guiScale, int screenW, int screenH) {
        int left = (int) Math.ceil(originX / guiScale), top = (int) Math.ceil(originY / guiScale);
        int width = (int) (screenW / guiScale), height = (int) (screenH / guiScale);
        List<FormattedCharSequence> lines = font.split(missingMessage, Math.max(20, width - 16));
        int y = top + (height - lines.size() * font.lineHeight) / 2;
        for (FormattedCharSequence line : lines) {
            g.drawString(font, line, left + (width - font.width(line)) / 2, y, 0xFFFFFF, false);
            y += font.lineHeight;
        }
    }

    @Override
    protected void renderBg(GuiGraphics g, float partialTick, int mouseX, int mouseY) {
    }

    @Override
    protected void renderLabels(GuiGraphics g, int mouseX, int mouseY) {
    }

    @Override
    public void removed() {
        super.removed();
        // Nothing is kept: the server sends the whole screen whenever one opens.
        view.release();
    }

    // ---- input ----

    private void sendEvent(Object... event) {
        // A computer that couldn't turn on has nothing to send input to.
        if (missingMessage != null) return;
        byte[] encoded = Values.encode(Arrays.asList(event));
        if (encoded.length > ComputerInputPayload.MAX_SIZE) return;
        minecraft.getConnection().send(new ServerboundCustomPayloadPacket(new ComputerInputPayload(computer(), encoded)));
    }

    @Override
    public boolean keyPressed(int keyCode, int scanCode, int modifiers) {
        if (keyCode == GLFW.GLFW_KEY_ESCAPE) {
            onClose();
            return true;
        }
        if (isPaste(keyCode)) {
            String clip = minecraft.keyboardHandler.getClipboard();
            if (clip.length() > MAX_PASTE) clip = clip.substring(0, MAX_PASTE);
            if (!clip.isEmpty()) sendEvent("paste", clip);
            return true;
        }
        boolean repeat = !heldKeys.add(keyCode);
        sendEvent("key", (long) keyCode, repeat);
        return true;
    }

    @Override
    public boolean keyReleased(int keyCode, int scanCode, int modifiers) {
        if (heldKeys.remove(keyCode)) sendEvent("key_up", (long) keyCode);
        return true;
    }

    @Override
    public boolean charTyped(char c, int modifiers) {
        if (hasControlDown()) return true;
        sendEvent("char", String.valueOf(c));
        return true;
    }

    /** Converts a GUI coordinate to a screen pixel, or -1 if outside the screen. */
    private int toPixel(double gui, int origin, int size) {
        double raw = gui * minecraft.getWindow().getGuiScale();
        int p = (int) Math.floor((raw - origin) / scale);
        return p >= 0 && p < size ? p : -1;
    }

    @Override
    public boolean mouseClicked(double mouseX, double mouseY, int button) {
        if (button == GLFW.GLFW_MOUSE_BUTTON_LEFT && overButton(mouseX, mouseY)) {
            minecraft.getSoundManager().play(SimpleSoundInstance.forUI(SoundEvents.UI_BUTTON_CLICK, 1.0F));
            // It asks for the opposite of what the screen shows, so a double click turns the
            // computer on or off once.
            minecraft.getConnection().send(new ServerboundCustomPayloadPacket(new ComputerPowerPayload(computer(), !isOn())));
            return true;
        }
        int x = toPixel(mouseX, originX, state.width()), y = toPixel(mouseY, originY, state.height());
        if (x >= 0 && y >= 0) {
            sendEvent("mouse_click", (long) button, (long) x, (long) y);
            lastDragX = x;
            lastDragY = y;
        }
        return true;
    }

    @Override
    public boolean mouseReleased(double mouseX, double mouseY, int button) {
        int x = toPixel(mouseX, originX, state.width()), y = toPixel(mouseY, originY, state.height());
        if (x >= 0 && y >= 0) sendEvent("mouse_up", (long) button, (long) x, (long) y);
        lastDragX = lastDragY = -1;
        return true;
    }

    @Override
    public boolean mouseDragged(double mouseX, double mouseY, int button, double dragX, double dragY) {
        int x = toPixel(mouseX, originX, state.width()), y = toPixel(mouseY, originY, state.height());
        if (x >= 0 && y >= 0 && (x != lastDragX || y != lastDragY)) {
            sendEvent("mouse_drag", (long) button, (long) x, (long) y);
            lastDragX = x;
            lastDragY = y;
        }
        return true;
    }

    @Override
    public boolean mouseScrolled(double mouseX, double mouseY, double scrollX, double scrollY) {
        int x = toPixel(mouseX, originX, state.width()), y = toPixel(mouseY, originY, state.height());
        if (x >= 0 && y >= 0 && scrollY != 0) {
            sendEvent("mouse_scroll", scrollY > 0 ? -1L : 1L, (long) x, (long) y);
        }
        return true;
    }
}
