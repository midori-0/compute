package io.github.midori0.compute.device;

import net.minecraft.sounds.SoundEvents;
import net.minecraft.world.entity.decoration.ItemFrame;
import net.minecraft.world.level.gameevent.GameEvent;

/** The {@code item_frame} device type: an item frame's rotation. Its item is its inventory. */
final class ItemFrameMethods {
    private ItemFrameMethods() {
    }

    static void register() {
        String t = DeviceTypes.ITEM_FRAME;
        DeviceCalls.add(t, "rotation", c -> (long) frame(c).getRotation());
        DeviceCalls.add(t, "set_rotation", c -> {
            ItemFrame frame = frame(c);
            long rotation = c.integer(0);
            if (rotation < 0 || rotation > 7) throw new DeviceException("ValueError", "a rotation is from 0 to 7, not " + rotation);
            if (frame.getRotation() != rotation) {
                // As a player's clicks turn it.
                frame.setRotation((int) rotation);
                frame.playSound(SoundEvents.ITEM_FRAME_ROTATE_ITEM, 1.0f, 1.0f);
                frame.gameEvent(GameEvent.BLOCK_CHANGE);
            }
            return null;
        });
    }

    static ItemFrame frame(DeviceCall c) throws DeviceException {
        ItemFrame frame = ItemFrames.at(c.level(), c.pos(), c.side());
        if (frame == null) throw DeviceException.device("'" + c.device().name() + "' is no longer an item frame");
        return frame;
    }
}
