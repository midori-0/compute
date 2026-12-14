package io.github.midori0.compute.mixin;

import io.github.midori0.compute.client.CreativeSections;
import net.minecraft.client.gui.screens.inventory.CreativeModeInventoryScreen;
import net.minecraft.world.inventory.AbstractContainerMenu;
import net.minecraft.world.inventory.MenuType;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.Shadow;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

/** Tells {@link CreativeSections} which rows of the creative grid are in view, so it hides the headers' slots. */
@Mixin(CreativeModeInventoryScreen.ItemPickerMenu.class)
public abstract class ItemPickerMenuMixin extends AbstractContainerMenu {
    protected ItemPickerMenuMixin(MenuType<?> type, int id) {
        super(type, id);
    }

    @Shadow
    protected abstract int getRowIndexForScroll(float scroll);

    @Inject(method = "scrollTo", at = @At("TAIL"))
    private void compute$hideHeaders(float scroll, CallbackInfo ci) {
        CreativeSections.scrolled(this.slots, getRowIndexForScroll(scroll));
    }
}
