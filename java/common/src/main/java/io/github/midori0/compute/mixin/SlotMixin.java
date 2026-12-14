package io.github.midori0.compute.mixin;

import io.github.midori0.compute.client.CreativeSections;
import net.minecraft.world.inventory.Slot;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfoReturnable;

/**
 * The creative grid's slots under a section header are inactive: the screen doesn't draw
 * them, highlight them or let them be clicked (see {@link CreativeSections}).
 */
@Mixin(Slot.class)
public abstract class SlotMixin {
    @Inject(method = "isActive", at = @At("HEAD"), cancellable = true)
    private void compute$hiddenUnderHeader(CallbackInfoReturnable<Boolean> cir) {
        if (CreativeSections.hides((Slot) (Object) this)) cir.setReturnValue(false);
    }
}
