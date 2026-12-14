package io.github.midori0.compute.device;

import io.github.midori0.compute.cable.Connector;
import net.minecraft.core.component.DataComponents;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.network.chat.Component;
import net.minecraft.server.network.Filterable;
import net.minecraft.sounds.SoundEvent;
import net.minecraft.sounds.SoundEvents;
import net.minecraft.sounds.SoundSource;
import net.minecraft.world.item.DyeColor;
import net.minecraft.world.item.DyeItem;
import net.minecraft.world.item.GlowInkSacItem;
import net.minecraft.world.item.InkSacItem;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.component.WritableBookContent;
import net.minecraft.world.item.component.WrittenBookContent;
import net.minecraft.world.level.block.LecternBlock;
import net.minecraft.world.level.block.entity.LecternBlockEntity;
import net.minecraft.world.level.block.entity.SignBlockEntity;
import net.minecraft.world.level.block.entity.SignText;
import net.minecraft.world.level.gameevent.GameEvent;

import java.util.ArrayList;
import java.util.List;
import java.util.function.UnaryOperator;

/** Device types for blocks that hold text: signs and lecterns. */
final class TextMethods {
    /** The longest line a program may write on a sign; what doesn't fit on the sign is cut off, as for players. */
    static final int MAX_SIGN_LINE = 64;

    private TextMethods() {
    }

    static void register() {
        String t = DeviceTypes.SIGN;
        DeviceCalls.add(t, "waxed", c -> sign(c).isWaxed());
        DeviceCalls.add(t, "text", c -> {
            SignText text = sign(c).getText(c.bool(0));
            List<Object> lines = new ArrayList<>(SignText.LINES);
            for (int i = 0; i < SignText.LINES; i++) lines.add(text.getMessage(i, false).getString());
            return List.of(lines, text.getColor().getSerializedName(), text.hasGlowingText());
        });
        DeviceCalls.add(t, "set_lines", TextMethods::setLines);
        DeviceCalls.add(t, "use", TextMethods::use);

        t = DeviceTypes.LECTERN;
        DeviceCalls.add(t, "has_book", c -> lectern(c).hasBook());
        DeviceCalls.add(t, "pages", c -> (long) pages(lectern(c).getBook()).size());
        DeviceCalls.add(t, "page", c -> (long) lectern(c).getPage());
        DeviceCalls.add(t, "set_page", TextMethods::setPage);
        DeviceCalls.add(t, "text", c -> {
            LecternBlockEntity lectern = lectern(c);
            List<String> pages = pages(lectern.getBook());
            Long page = c.optionalInteger(0);
            int i = page == null ? lectern.getPage() : (int) (long) page;
            if (pages.isEmpty()) throw DeviceException.device("the lectern holds no book");
            if (i < 0 || i >= pages.size()) {
                throw new DeviceException("IndexError", "the book's pages are 0 to " + (pages.size() - 1));
            }
            return pages.get(i);
        });
    }

    private static SignBlockEntity sign(DeviceCall c) throws DeviceException {
        return c.blockEntity(SignBlockEntity.class, "a sign");
    }

    private static LecternBlockEntity lectern(DeviceCall c) throws DeviceException {
        return c.blockEntity(LecternBlockEntity.class, "a lectern");
    }

    /** {@code set_lines(front, lines)}: up to four lines; the rest become blank. */
    private static Object setLines(DeviceCall c) throws DeviceException {
        SignBlockEntity sign = sign(c);
        boolean front = c.bool(0);
        if (!(c.arg(1) instanceof List<?> lines)) throw new DeviceException("TypeError", "a sign's lines are a list of str");
        if (lines.size() > SignText.LINES) throw new DeviceException("ValueError", "a sign has " + SignText.LINES + " lines");
        Component[] text = new Component[SignText.LINES];
        for (int i = 0; i < SignText.LINES; i++) {
            Object line = i < lines.size() ? lines.get(i) : "";
            if (!(line instanceof String s)) throw new DeviceException("TypeError", "a sign's lines are a list of str");
            if (s.length() > MAX_SIGN_LINE) {
                throw new DeviceException("ValueError", "a sign's line is at most " + MAX_SIGN_LINE + " characters");
            }
            text[i] = Component.literal(s);
        }
        checkUnwaxed(c, sign);
        sign.updateText(t -> {
            SignText out = t;
            for (int i = 0; i < SignText.LINES; i++) out = out.setMessage(i, text[i]);
            return out;
        }, front);
        DeviceWatch.changedByProgram(sign);
        return null;
    }

    /**
     * {@code use(front, inventory, view, slot)}: uses one item from an inventory slot on a
     * side of a sign as a player would. A dye colours the text, a glow ink sac makes it glow,
     * and an ink sac stops it glowing. Returns whether it changed anything (the item is only
     * used then).
     */
    private static Object use(DeviceCall c) throws DeviceException {
        SignBlockEntity sign = sign(c);
        boolean front = c.bool(0);
        String name = c.string(1);
        Connector from = c.network().device(name);
        if (from == null) throw DeviceException.device("no device named '" + name + "' on this network");
        ItemAccess items = InventoryMethods.open(c.level(), from, c.optionalString(2));
        long slot = c.integer(3);
        if (slot < 0) slot += items.size();
        if (slot < 0 || slot >= items.size()) throw new DeviceException("IndexError", "slot " + c.integer(3) + " is out of range");
        ItemStack stack = items.get((int) slot);
        SignText text = sign.getText(front);
        UnaryOperator<SignText> change;
        SoundEvent sound;
        if (stack.getItem() instanceof DyeItem dye) {
            DyeColor color = dye.getDyeColor();
            if (text.getColor() == color) return false;
            change = t -> t.setColor(color);
            sound = SoundEvents.DYE_USE;
        } else if (stack.getItem() instanceof GlowInkSacItem) {
            if (text.hasGlowingText()) return false;
            change = t -> t.setHasGlowingText(true);
            sound = SoundEvents.GLOW_INK_SAC_USE;
        } else if (stack.getItem() instanceof InkSacItem) {
            if (!text.hasGlowingText()) return false;
            change = t -> t.setHasGlowingText(false);
            sound = SoundEvents.INK_SAC_USE;
        } else {
            throw new DeviceException("ValueError", "a sign takes a dye, a glow ink sac or an ink sac");
        }
        checkUnwaxed(c, sign);
        if (items.extract((int) slot, 1, false).isEmpty()) throw DeviceException.device("the item can't be taken out");
        sign.updateText(change, front);
        c.level().playSound(null, c.pos(), sound, SoundSource.BLOCKS, 1.0f, 1.0f);
        c.level().gameEvent(GameEvent.BLOCK_CHANGE, c.pos(), GameEvent.Context.of(c.state()));
        DeviceWatch.changedByProgram(sign);
        return true;
    }

    /** Waxed signs are meant to stay as they are, for programs as for players. */
    private static void checkUnwaxed(DeviceCall c, SignBlockEntity sign) throws DeviceException {
        if (sign.isWaxed()) throw DeviceException.device("'" + c.device().name() + "' is waxed, so it can't be changed");
    }

    /** Turns a lectern to {@code page}, with the redstone pulse a player's turn gives. */
    private static Object setPage(DeviceCall c) throws DeviceException {
        LecternBlockEntity lectern = lectern(c);
        int count = pages(lectern.getBook()).size();
        long page = c.integer(0);
        if (count == 0) throw DeviceException.device("the lectern holds no book");
        if (page < 0 || page >= count) throw new DeviceException("IndexError", "the book's pages are 0 to " + (count - 1));
        if (page == lectern.getPage()) return null;
        // The page can only be set through the lectern's saved form outside its own class.
        var registries = c.level().registryAccess();
        CompoundTag tag = lectern.saveCustomOnly(registries);
        tag.putInt("Page", (int) page);
        lectern.loadCustomOnly(tag, registries);
        lectern.setChanged();
        LecternBlock.signalPageChange(c.level(), c.pos(), c.state());
        DeviceWatch.changedByProgram(lectern);
        return null;
    }

    /** The pages of a book and quill or written book, as plain text. */
    static List<String> pages(ItemStack book) {
        List<String> out = new ArrayList<>();
        WrittenBookContent written = book.get(DataComponents.WRITTEN_BOOK_CONTENT);
        if (written != null) {
            for (Filterable<Component> page : written.pages()) out.add(page.raw().getString());
            return out;
        }
        WritableBookContent writable = book.get(DataComponents.WRITABLE_BOOK_CONTENT);
        if (writable != null) {
            for (Filterable<String> page : writable.pages()) out.add(page.raw());
        }
        return out;
    }
}
