package io.github.midori0.compute.client;

import io.github.midori0.compute.ComputeContent;
import net.minecraft.client.gui.Font;
import net.minecraft.client.gui.GuiGraphics;
import net.minecraft.network.chat.Component;
import net.minecraft.world.inventory.Slot;
import net.minecraft.world.item.CreativeModeTab;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;

import java.util.ArrayList;
import java.util.Collections;
import java.util.EnumMap;
import java.util.HashMap;
import java.util.IdentityHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;

/**
 * The mod's creative tab in sections (the owner's design of 2026-10-14): Devices, Parts and
 * Tools, each under a header that takes a row of the grid, and each starting on a row of
 * its own. The tab holds the same items as ever; only the creative screen's grid is laid
 * out differently, so the search tab and other mods see the tab as it is. The slots in a
 * header row are hidden, so they show no highlight and take no clicks.
 *
 * <p>The creative screen calls in through the mixins in {@code io.github.midori0.compute.mixin}.
 * Client thread only.
 */
public final class CreativeSections {
    public enum Section {
        DEVICES, PARTS, TOOLS;

        Component title() {
            return Component.translatable("itemGroup.compute." + name().toLowerCase(java.util.Locale.ROOT));
        }
    }

    private static final int COLUMNS = 9, VISIBLE_ROWS = 5, SLOT = 18;
    /** The creative inventory's panel grey and the dark grey of vanilla's labels on it. */
    private static final int PANEL = 0xFFC6C6C6, LABEL = 0xFF404040;

    /** The header rows of the grid being shown, by row; empty while another tab shows. */
    private static final Map<Integer, Section> headers = new HashMap<>();
    /** The grid's slots in header rows, which are hidden. */
    private static final Set<Slot> hidden = Collections.newSetFromMap(new IdentityHashMap<>());
    /** The grid's first row in view. */
    private static int firstRow;

    private CreativeSections() {
    }

    public static boolean isOurs(CreativeModeTab tab) {
        return tab == ComputeContent.CREATIVE_TAB.get();
    }

    /** Which section an item of the tab is in. */
    static Section sectionOf(ItemStack stack) {
        Item item = stack.getItem();
        if (item == ComputeContent.COMPUTER_ITEM.get() || item == ComputeContent.DISC_DRIVE_ITEM.get()
            || item == ComputeContent.REDSTONE_INTERFACE_ITEM.get() || item == ComputeContent.CABLE_ITEM.get()
            || item == ComputeContent.CONNECTOR.get() || item == ComputeContent.MONITOR_ITEM.get()) {
            return Section.DEVICES;
        }
        if (item == ComputeContent.SCREWDRIVER.get() || item == ComputeContent.PROGRAMMER.get()) return Section.TOOLS;
        return Section.PARTS;
    }

    /**
     * Lays out the grid's {@code items} in sections when {@code tab} is the mod's, keeping
     * their order within each, or forgets the sections when another tab shows.
     */
    public static void lay(CreativeModeTab tab, List<ItemStack> items) {
        headers.clear();
        hidden.clear();
        if (!isOurs(tab)) return;
        Map<Section, List<ItemStack>> bySection = new EnumMap<>(Section.class);
        for (ItemStack stack : items) bySection.computeIfAbsent(sectionOf(stack), s -> new ArrayList<>()).add(stack);
        items.clear();
        for (Map.Entry<Section, List<ItemStack>> e : bySection.entrySet()) {
            headers.put(items.size() / COLUMNS, e.getKey());
            for (int i = 0; i < COLUMNS; i++) items.add(ItemStack.EMPTY);
            items.addAll(e.getValue());
            while (items.size() % COLUMNS != 0) items.add(ItemStack.EMPTY);
        }
    }

    /** The grid now shows from row {@code first}, in the first slots of {@code slots}: those in header rows hide. */
    public static void scrolled(List<Slot> slots, int first) {
        hidden.clear();
        firstRow = first;
        for (int row = 0; row < VISIBLE_ROWS && !headers.isEmpty(); row++) {
            if (!headers.containsKey(first + row)) continue;
            for (int column = 0; column < COLUMNS; column++) hidden.add(slots.get(row * COLUMNS + column));
        }
    }

    /** Whether {@code slot} is in a header row, and so hidden. */
    public static boolean hides(Slot slot) {
        return !hidden.isEmpty() && hidden.contains(slot);
    }

    /**
     * For the client tests: null when the creative screen's hooks are in place and a header
     * row's slots are inactive, else what is wrong. It lays out a grid as the mod's tab, so
     * call it with no creative screen open.
     */
    public static String selfTest() {
        for (Class<?> c : List.of(net.minecraft.client.gui.screens.inventory.CreativeModeInventoryScreen.class,
            net.minecraft.client.gui.screens.inventory.CreativeModeInventoryScreen.ItemPickerMenu.class)) {
            boolean hooked = java.util.Arrays.stream(c.getDeclaredMethods()).anyMatch(m -> m.getName().contains("compute$"));
            if (!hooked) return c.getSimpleName() + " has no hooks";
        }
        List<ItemStack> items = new ArrayList<>(List.of(new ItemStack(ComputeContent.COMPUTER_ITEM.get())));
        lay(ComputeContent.CREATIVE_TAB.get(), items);
        net.minecraft.world.SimpleContainer container = new net.minecraft.world.SimpleContainer(VISIBLE_ROWS * COLUMNS);
        List<Slot> slots = new ArrayList<>();
        for (int i = 0; i < VISIBLE_ROWS * COLUMNS; i++) slots.add(new Slot(container, i, 0, 0));
        scrolled(slots, 0);
        boolean ok = !slots.get(0).isActive() && slots.get(COLUMNS).isActive();
        lay(null, new ArrayList<>());
        return ok ? null : "a header row's slots are still active";
    }

    /**
     * Draws the headers in view over their rows' empty slots, as vanilla draws a label: dark
     * grey on the panel. {@code left} and {@code top} are the screen's corner.
     */
    public static void draw(GuiGraphics g, Font font, int left, int top) {
        for (int row = 0; row < VISIBLE_ROWS; row++) {
            Section section = headers.get(firstRow + row);
            if (section == null) continue;
            // The grid's slots start at (9, 18), each with a frame one pixel around it.
            int x = left + 8, y = top + 17 + row * SLOT;
            g.fill(x, y, x + COLUMNS * SLOT, y + SLOT, PANEL);
            g.drawString(font, section.title(), x + 1, y + (SLOT - font.lineHeight) / 2 + 1, LABEL, false);
        }
    }
}
