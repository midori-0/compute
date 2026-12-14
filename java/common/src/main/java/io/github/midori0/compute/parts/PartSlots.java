package io.github.midori0.compute.parts;

import net.minecraft.world.item.ItemStack;

/** Which part goes in which slot of a computer. */
public final class PartSlots {
    private PartSlots() {
    }

    /** Whether {@code stack} belongs in slot {@code slot} ({@link Parts#HARD_DRIVE} and so on). */
    public static boolean accepts(int slot, ItemStack stack) {
        return switch (slot) {
            case Parts.HARD_DRIVE -> stack.getItem() instanceof HardDriveItem;
            case Parts.MEMORY -> stack.getItem() instanceof MemoryItem;
            case Parts.GRAPHICS_CARD -> stack.getItem() instanceof GraphicsCardItem;
            default -> false;
        };
    }
}
