package io.github.midori0.compute.mixin;

import io.github.midori0.compute.client.CreativeSections;
import net.minecraft.client.gui.GuiGraphics;
import net.minecraft.client.gui.screens.inventory.CreativeModeInventoryScreen;
import net.minecraft.client.gui.screens.inventory.EffectRenderingInventoryScreen;
import net.minecraft.network.chat.Component;
import net.minecraft.world.entity.player.Inventory;
import net.minecraft.world.item.CreativeModeTab;
import net.minecraft.world.item.ItemStack;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.Shadow;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

import java.util.Collection;

/** Lays out the mod's creative tab in sections, and draws their headers (see {@link CreativeSections}). */
@Mixin(CreativeModeInventoryScreen.class)
public abstract class CreativeModeInventoryScreenMixin extends EffectRenderingInventoryScreen<CreativeModeInventoryScreen.ItemPickerMenu> {
    @Shadow
    private static CreativeModeTab selectedTab;
    @Shadow
    private float scrollOffs;

    protected CreativeModeInventoryScreenMixin(CreativeModeInventoryScreen.ItemPickerMenu menu, Inventory inventory,
                                               Component title) {
        super(menu, inventory, title);
    }

    /** A tab was chosen and its items put in the grid, which is laid out again for the mod's. */
    @Inject(method = "selectTab", at = @At("TAIL"))
    private void compute$layOut(CreativeModeTab tab, CallbackInfo ci) {
        CreativeSections.lay(selectedTab, this.menu.items);
        if (CreativeSections.isOurs(selectedTab)) {
            this.scrollOffs = 0;
            this.menu.scrollTo(0);
        }
    }

    /** The tab's items were made again, as when the world's features change. */
    @Inject(method = "refreshCurrentTabContents", at = @At("TAIL"))
    private void compute$layOutAgain(Collection<ItemStack> items, CallbackInfo ci) {
        if (!CreativeSections.isOurs(selectedTab)) return;
        CreativeSections.lay(selectedTab, this.menu.items);
        this.menu.scrollTo(this.scrollOffs);
    }

    @Inject(method = "renderBg", at = @At("TAIL"))
    private void compute$drawHeaders(GuiGraphics g, float partialTick, int mouseX, int mouseY, CallbackInfo ci) {
        if (CreativeSections.isOurs(selectedTab)) CreativeSections.draw(g, this.font, this.leftPos, this.topPos);
    }
}
