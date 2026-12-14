package io.github.midori0.compute.client;

import io.github.midori0.compute.cable.Renaming;
import io.github.midori0.compute.network.OpenRenamePayload;
import io.github.midori0.compute.network.RenameDevicePayload;
import net.minecraft.client.gui.GuiGraphics;
import net.minecraft.client.gui.components.Button;
import net.minecraft.client.gui.components.EditBox;
import net.minecraft.client.gui.screens.Screen;
import net.minecraft.network.chat.CommonComponents;
import net.minecraft.network.chat.Component;
import net.minecraft.network.protocol.common.ServerboundCustomPayloadPacket;
import org.lwjgl.glfw.GLFW;

/** The box for typing a device's new name. A blank name goes back to the automatic one. */
public final class RenameDeviceScreen extends Screen {
    private final OpenRenamePayload device;
    private EditBox name;

    public RenameDeviceScreen(OpenRenamePayload device) {
        super(Component.translatable("gui.compute.rename_device"));
        this.device = device;
    }

    @Override
    protected void init() {
        int x = width / 2 - 100;
        int y = height / 2 - 20;
        name = new EditBox(font, x, y, 200, 20, title);
        name.setMaxLength(Renaming.MAX_LENGTH);
        name.setValue(device.name());
        addRenderableWidget(name);
        setInitialFocus(name);
        addRenderableWidget(Button.builder(CommonComponents.GUI_DONE, b -> done()).bounds(x, y + 28, 98, 20).build());
        addRenderableWidget(Button.builder(CommonComponents.GUI_CANCEL, b -> onClose()).bounds(x + 102, y + 28, 98, 20).build());
    }

    private void done() {
        if (minecraft != null && minecraft.getConnection() != null) {
            RenameDevicePayload payload = new RenameDevicePayload(device.pos(), device.face(), name.getValue());
            minecraft.getConnection().send(new ServerboundCustomPayloadPacket(payload));
        }
        onClose();
    }

    @Override
    public boolean keyPressed(int key, int scanCode, int modifiers) {
        if (key == GLFW.GLFW_KEY_ENTER || key == GLFW.GLFW_KEY_KP_ENTER) {
            done();
            return true;
        }
        return super.keyPressed(key, scanCode, modifiers);
    }

    @Override
    public void render(GuiGraphics g, int mouseX, int mouseY, float partialTick) {
        super.render(g, mouseX, mouseY, partialTick);
        g.drawCenteredString(font, title, width / 2, height / 2 - 36, 0xFFFFFF);
    }

    @Override
    public boolean isPauseScreen() {
        return false;
    }
}
