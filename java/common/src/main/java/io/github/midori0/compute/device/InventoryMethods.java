package io.github.midori0.compute.device;

import io.github.midori0.compute.cable.Connector;
import io.github.midori0.compute.ComputeCommon;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Holder;
import net.minecraft.core.component.DataComponents;
import net.minecraft.network.chat.Component;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.tags.TagKey;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.effect.MobEffect;
import net.minecraft.world.effect.MobEffectInstance;
import net.minecraft.world.food.FoodProperties;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.MapItem;
import net.minecraft.world.item.alchemy.PotionContents;
import net.minecraft.world.item.component.ItemLore;
import net.minecraft.world.item.component.SuspiciousStewEffects;
import net.minecraft.world.item.component.WrittenBookContent;
import net.minecraft.world.item.enchantment.ItemEnchantments;
import net.minecraft.world.level.material.MapColor;
import net.minecraft.world.level.saveddata.maps.MapId;
import net.minecraft.world.level.saveddata.maps.MapItemSavedData;
import net.minecraft.world.level.block.Block;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.Comparator;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.function.Consumer;
import java.util.function.Predicate;

/**
 * The {@code inventory} device type: reading slots, moving items between
 * inventories on the same network, and sorting.
 *
 * <p>Every method's first argument is a slot view's name, or None for the inventory as its
 * connector sees it. An item is sent as described in {@link #describe}, and the tags of the
 * items in a reply are sent once per item ID beside them.
 */
final class InventoryMethods {
    /** The most slots one {@code list} call reads; the ROM asks again for more. */
    static final int PAGE = 128;
    /** The most slots scanned by {@code find}, {@code count} and {@code sort} in one call. */
    static final int MAX_SLOTS = 2048;

    private InventoryMethods() {
    }

    static void register() {
        String t = DeviceTypes.INVENTORY;
        DeviceCalls.add(t, "size", c -> (long) open(c, 0).size());
        DeviceCalls.add(t, "get", InventoryMethods::get);
        DeviceCalls.add(t, "list", InventoryMethods::list);
        DeviceCalls.add(t, "move", InventoryMethods::move);
        // find() and count() by item ID or tag, in one call, so they can be batched; the ROM
        // tests other matches itself.
        DeviceCalls.add(t, "find", c -> {
            ItemAccess items = open(c, 0);
            Predicate<ItemStack> match = matcher(c.string(1));
            int limit = Math.min(items.size(), MAX_SLOTS);
            for (int i = 0; i < limit; i++) {
                if (match.test(items.get(i))) return (long) i;
            }
            return null;
        });
        DeviceCalls.add(t, "count", c -> {
            ItemAccess items = open(c, 0);
            Predicate<ItemStack> match = matcher(c.string(1));
            long n = 0;
            int limit = Math.min(items.size(), MAX_SLOTS);
            for (int i = 0; i < limit; i++) {
                ItemStack stack = items.get(i);
                if (match.test(stack)) n += stack.getCount();
            }
            return n;
        });
        DeviceCalls.add(t, "sort", c -> {
            sort(open(c, 0), spill(c.level(), c.pos()));
            return null;
        });
        DeviceCalls.add(t, "pages", c -> {
            ItemAccess items = open(c, 0);
            ItemStack stack = items.get(slot(c, 1, items));
            if (stack.get(DataComponents.WRITTEN_BOOK_CONTENT) == null && stack.get(DataComponents.WRITABLE_BOOK_CONTENT) == null) {
                throw new DeviceException("ValueError", "slot " + c.integer(1) + " holds no book");
            }
            return TextMethods.pages(stack);
        });
        DeviceCalls.add(t, "map", c -> {
            ItemAccess items = open(c, 0);
            ItemStack stack = items.get(slot(c, 1, items));
            MapId id = stack.get(DataComponents.MAP_ID);
            MapItemSavedData data = id == null ? null : MapItem.getSavedData(id, c.level());
            if (data == null) throw new DeviceException("ValueError", "slot " + c.integer(1) + " holds no filled map");
            return List.of((long) id.id(), (long) data.scale, data.locked, mapPixels(data));
        });
    }

    /**
     * A test for stacks matching {@code match}, an item ID or a {@code "#tag"}, compared as
     * the ROM compares them: the whole ID as written, so {@code "coal"} matches nothing.
     */
    private static Predicate<ItemStack> matcher(String match) {
        if (match.startsWith("#")) {
            String name = match.substring(1);
            ResourceLocation id = ResourceLocation.tryParse(name);
            if (id == null || !id.toString().equals(name)) return stack -> false;
            TagKey<Item> tag = TagKey.create(Registries.ITEM, id);
            return stack -> !stack.isEmpty() && stack.is(tag);
        }
        return stack -> !stack.isEmpty() && id(stack.getItem()).equals(match);
    }

    static ItemAccess open(DeviceCall call, int i) throws DeviceException {
        return open(call.level(), call.device(), call.optionalString(i));
    }

    /** The inventory of {@code device}, or of its slot view {@code view} if not null. */
    static ItemAccess open(ServerLevel level, Connector device, String view) throws DeviceException {
        BlockPos pos = BlockPos.of(device.targetPos());
        DeviceCalls.checkLoaded(level, device);
        if (view != null) return SlotViews.open(level, device, pos, view);
        ItemAccess items = Inventories.open(level, pos, device.face().getOpposite());
        if (items == null) throw DeviceException.device("'" + device.name() + "' has no inventory any more");
        return items;
    }

    /** Argument {@code i} as a slot of {@code items}, counting from the end if negative. */
    private static int slot(DeviceCall call, int i, ItemAccess items) throws DeviceException {
        long slot = call.integer(i);
        int size = items.size();
        if (slot < 0) slot += size;
        if (slot < 0 || slot >= size) {
            throw new DeviceException("IndexError", "slot " + call.integer(i) + " is out of range, as '"
                + call.device().name() + "' has " + size + " slots");
        }
        return (int) slot;
    }

    private static Object get(DeviceCall call) throws DeviceException {
        ItemAccess items = open(call, 0);
        ItemStack stack = items.get(slot(call, 1, items));
        if (stack.isEmpty()) return null;
        return List.of(describe(stack), tags(stack.getItem()));
    }

    /** {@code list(view, start, count)}: {@code [size, [[slot, item], ...], {id: tags}]}. */
    private static Object list(DeviceCall call) throws DeviceException {
        ItemAccess items = open(call, 0);
        int size = items.size();
        long rawStart = Math.max(0L, call.integer(1));
        int count = (int) Math.clamp(call.integer(2), 0L, PAGE);
        int start = (int) Math.min(rawStart, size);
        int end = (int) Math.min((long) start + count, size);
        List<Object> slots = new ArrayList<>();
        Map<String, Object> tags = new LinkedHashMap<>();
        for (int slot = start; slot < end; slot++) {
            ItemStack stack = items.get(slot);
            if (stack.isEmpty()) continue;
            slots.add(List.of((long) slot, describe(stack)));
            tags.computeIfAbsent(id(stack.getItem()), k -> tags(stack.getItem()));
        }
        return List.of((long) size, slots, tags);
    }

    /** {@code move(view, slot, to, to_view, count, to_slot)}: how many items moved. */
    private static Object move(DeviceCall call) throws DeviceException {
        ItemAccess from = open(call, 0);
        int slot = slot(call, 1, from);
        String toName = call.string(2);
        Connector target = call.network().device(toName);
        if (target == null) throw DeviceException.device("no device named '" + toName + "' on this network");
        String toView = call.optionalString(3);
        if (toView == null && !target.types().contains(DeviceTypes.INVENTORY)) {
            throw DeviceException.device("'" + toName + "' has no inventory");
        }
        ItemAccess to = open(call.level(), target, toView);
        Long count = call.optionalInteger(4);
        if (count != null && count < 0) throw new DeviceException("ValueError", "count must not be negative");
        Long toSlot = call.optionalInteger(5);
        Integer into = null;
        if (toSlot != null) {
            if (!to.hasFixedSlots()) {
                throw DeviceException.device("'" + toName + "' has no fixed slots. Move without to_slot");
            }
            long s = toSlot < 0 ? toSlot + to.size() : toSlot;
            if (s < 0 || s >= to.size()) {
                throw new DeviceException("IndexError", "slot " + toSlot + " is out of range, as '" + toName
                    + "' has " + to.size() + " slots");
            }
            into = (int) s;
        }
        int max = count == null ? Integer.MAX_VALUE : (int) Math.min(count, Integer.MAX_VALUE);
        return (long) move(from, slot, to, into, max, spill(call.level(), call.pos()));
    }

    /** Where items go that can't be put back after a failed move: dropped at the block. */
    private static Consumer<ItemStack> spill(ServerLevel level, BlockPos pos) {
        return stack -> Block.popResource(level, pos, stack);
    }

    /**
     * Moves up to {@code max} items from {@code slot} of {@code from} into {@code to}, at
     * {@code toSlot} or wherever they fit. Only what the target accepts is taken out; if it
     * then takes less after all, the rest goes back, or is dropped if even that fails.
     * Returns how many moved.
     */
    static int move(ItemAccess from, int slot, ItemAccess to, Integer toSlot, int max, Consumer<ItemStack> spill) {
        ItemStack held = from.get(slot);
        if (held.isEmpty() || max <= 0) return 0;
        ItemStack out = from.extract(slot, Math.min(max, held.getCount()), true);
        if (out.isEmpty()) return 0;
        int accepted = toSlot == null ? to.insertAny(out, true) : to.insert(toSlot, out, true);
        if (accepted <= 0) return 0;
        ItemStack taken = from.extract(slot, accepted, false);
        int put = toSlot == null ? to.insertAny(taken, false) : to.insert(toSlot, taken, false);
        if (put < taken.getCount()) giveBack(from, slot, taken.copyWithCount(taken.getCount() - put), spill);
        return put;
    }

    private static void giveBack(ItemAccess inv, int slot, ItemStack rest, Consumer<ItemStack> spill) {
        int back = inv.insert(slot, rest, false);
        if (back < rest.getCount()) back += inv.insertAny(rest.copyWithCount(rest.getCount() - back), false);
        if (back < rest.getCount()) spill.accept(rest.copyWithCount(rest.getCount() - back));
    }

    /**
     * Sorts {@code inv}: merges stacks of the same item and puts them in order of ID, then
     * name, with empty slots last. Slots whose items can't all be taken out stay as they
     * are. Where the inventory can undo changes (Fabric), a sort that can't put everything
     * back changes nothing; elsewhere what doesn't fit back is dropped.
     */
    static void sort(ItemAccess inv, Consumer<ItemStack> spill) throws DeviceException {
        if (!inv.hasFixedSlots()) throw DeviceException.device("this inventory has no fixed slots to sort");
        int size = inv.size();
        if (size > MAX_SLOTS) {
            throw DeviceException.device("this inventory has more than " + MAX_SLOTS + " slots and can't be sorted");
        }
        List<Integer> slots = new ArrayList<>();
        for (int i = 0; i < size; i++) {
            ItemStack s = inv.get(i);
            if (!s.isEmpty() && inv.extract(i, s.getCount(), true).getCount() != s.getCount()) continue;
            slots.add(i);
        }
        final class Merged {
            final ItemStack prototype;
            long count;

            Merged(ItemStack prototype, long count) {
                this.prototype = prototype;
                this.count = count;
            }
        }
        List<ItemStack> unplaced = new ArrayList<>();
        boolean sorted = inv.atomically(() -> {
            unplaced.clear();
            List<Merged> merged = new ArrayList<>();
            Map<Integer, List<Merged>> byHash = new HashMap<>();
            for (int i : slots) {
                ItemStack s = inv.get(i);
                if (s.isEmpty()) continue;
                // Accumulate from what was actually extracted so modded inventories that
                // extract less than simulated can never duplicate items.
                ItemStack taken = inv.extract(i, s.getCount(), false);
                if (taken.isEmpty()) continue;
                int hash = ItemStack.hashItemAndComponents(taken);
                List<Merged> bucket = byHash.computeIfAbsent(hash, k -> new ArrayList<>(1));
                Merged same = null;
                for (Merged candidate : bucket) {
                    if (ItemStack.isSameItemSameComponents(candidate.prototype, taken)) {
                        same = candidate;
                        break;
                    }
                }
                if (same != null) {
                    same.count += taken.getCount();
                } else {
                    Merged entry = new Merged(taken.copyWithCount(1), taken.getCount());
                    merged.add(entry);
                    bucket.add(entry);
                }
            }
            merged.sort(Comparator.comparing((Merged m) -> id(m.prototype.getItem()))
                .thenComparing(m -> m.prototype.getHoverName().getString()));
            List<ItemStack> leftover = new ArrayList<>();
            int next = 0;
            for (Merged stack : merged) {
                long left = stack.count;
                while (left > 0 && next < slots.size()) {
                    int batch = (int) Math.min(left, Integer.MAX_VALUE);
                    left -= inv.insert(slots.get(next++), stack.prototype.copyWithCount(batch), false);
                }
                while (left > 0) {
                    int batch = (int) Math.min(left, Integer.MAX_VALUE);
                    leftover.add(stack.prototype.copyWithCount(batch));
                    left -= batch;
                }
            }
            for (ItemStack rest : leftover) {
                int put = inv.insertAny(rest, false);
                if (put < rest.getCount()) unplaced.add(rest.copyWithCount(rest.getCount() - put));
            }
            return unplaced.isEmpty();
        });
        if (sorted) return;
        if (inv.canUndo()) throw DeviceException.device("the items don't fit back in order, so nothing was moved");
        unplaced.forEach(spill);
        throw DeviceException.device("some items didn't fit back and were dropped");
    }

    // ---- items ----

    static String id(Item item) {
        return BuiltInRegistries.ITEM.getKey(item).toString();
    }

    /**
     * {@code [id, count, name, durability, max_durability, max_count, enchantments, effects,
     * food, burn_time, compost_chance, lore, title, author]}: effects as
     * {@code [[id, level, seconds], ...]}, food as {@code [nutrition, saturation]} or None,
     * burn_time in seconds or None, compost_chance from 0 to 1 or None, lore as a list of str,
     * and a written book's title and author or None.
     */
    static List<Object> describe(ItemStack stack) {
        boolean wears = stack.isDamageableItem();
        Map<String, Object> enchantments = new LinkedHashMap<>();
        for (ItemEnchantments e : List.of(stack.getOrDefault(DataComponents.ENCHANTMENTS, ItemEnchantments.EMPTY),
            stack.getOrDefault(DataComponents.STORED_ENCHANTMENTS, ItemEnchantments.EMPTY))) {
            for (var entry : e.entrySet()) {
                entry.getKey().unwrapKey().ifPresent(k -> enchantments.put(k.location().toString(), (long) entry.getIntValue()));
            }
        }
        FoodProperties food = stack.get(DataComponents.FOOD);
        int burn = ComputeCommon.platform().burnTime(stack);
        float compost = ComputeCommon.platform().compostChance(stack);
        WrittenBookContent book = stack.get(DataComponents.WRITTEN_BOOK_CONTENT);
        List<Object> lore = new ArrayList<>();
        for (Component line : stack.getOrDefault(DataComponents.LORE, ItemLore.EMPTY).lines()) lore.add(line.getString());
        return Arrays.asList(
            id(stack.getItem()),
            (long) stack.getCount(),
            stack.getHoverName().getString(),
            wears ? (long) (stack.getMaxDamage() - stack.getDamageValue()) : null,
            wears ? (long) stack.getMaxDamage() : null,
            (long) stack.getMaxStackSize(),
            enchantments,
            effects(stack),
            food == null ? null : List.of((long) food.nutrition(), asWritten(food.saturation())),
            burn > 0 ? burn / 20.0 : null,
            compost > 0 ? asWritten(compost) : null,
            lore,
            book == null ? null : book.title().raw(),
            book == null ? null : book.author());
    }

    /** A float as it is written, so 0.3f reads as 0.3 rather than 0.30000001192092896. */
    private static double asWritten(float f) {
        return Double.parseDouble(Float.toString(f));
    }

    /** The effects a potion, tipped arrow or suspicious stew gives, as {@code [id, level, seconds]}. */
    private static List<Object> effects(ItemStack stack) {
        List<Object> out = new ArrayList<>();
        PotionContents potion = stack.get(DataComponents.POTION_CONTENTS);
        if (potion != null) {
            for (MobEffectInstance e : potion.getAllEffects()) {
                out.add(Arrays.asList(effectId(e.getEffect()), (long) e.getAmplifier() + 1,
                    e.isInfiniteDuration() ? null : e.getDuration() / 20.0));
            }
        }
        SuspiciousStewEffects stew = stack.get(DataComponents.SUSPICIOUS_STEW_EFFECTS);
        if (stew != null) {
            for (SuspiciousStewEffects.Entry e : stew.effects()) {
                out.add(Arrays.asList(effectId(e.effect()), 1L, e.duration() / 20.0));
            }
        }
        return out;
    }

    private static String effectId(Holder<MobEffect> effect) {
        return effect.unwrapKey().map(k -> k.location().toString()).orElse("");
    }

    /** A map's 128 × 128 picture as RGB bytes, row by row, in the colours players see. */
    private static byte[] mapPixels(MapItemSavedData data) {
        byte[] rgb = new byte[128 * 128 * 3];
        for (int i = 0; i < 128 * 128; i++) {
            // MapColor gives ABGR, as Minecraft's textures store it.
            int abgr = MapColor.getColorFromPackedId(data.colors[i] & 0xFF);
            rgb[i * 3] = (byte) abgr;
            rgb[i * 3 + 1] = (byte) (abgr >> 8);
            rgb[i * 3 + 2] = (byte) (abgr >> 16);
        }
        return rgb;
    }

    /** The item's tags, sorted. */
    static List<String> tags(Item item) {
        return item.builtInRegistryHolder().tags().map(t -> t.location().toString()).sorted().toList();
    }
}
