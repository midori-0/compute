package io.github.midori0.compute.device;

import net.minecraft.core.BlockPos;
import net.minecraft.core.Holder;
import net.minecraft.tags.EntityTypeTags;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.item.JukeboxSong;
import net.minecraft.world.level.block.BellBlock;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.NoteBlock;
import net.minecraft.world.level.block.entity.BellBlockEntity;
import net.minecraft.world.level.block.entity.JukeboxBlockEntity;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.state.properties.NoteBlockInstrument;
import net.minecraft.world.level.gameevent.GameEvent;
import net.minecraft.world.phys.AABB;

import java.util.Optional;

/** Device types for blocks that make sounds: note blocks, jukeboxes and bells. */
final class MusicMethods {
    /** How near a raider must be for a ringing bell to reveal it, in blocks, as vanilla's bell. */
    private static final double RAIDER_RANGE = 32;

    private MusicMethods() {
    }

    static void register() {
        String t = DeviceTypes.NOTE_BLOCK;
        DeviceCalls.add(t, "instrument", c -> noteBlock(c).getValue(NoteBlock.INSTRUMENT).getSerializedName());
        DeviceCalls.add(t, "note", c -> (long) noteBlock(c).getValue(NoteBlock.NOTE));
        DeviceCalls.add(t, "set_note", c -> {
            BlockState state = noteBlock(c);
            long note = c.integer(0);
            if (note < 0 || note > 24) throw new DeviceException("ValueError", "a note is from 0 to 24, not " + note);
            if (state.getValue(NoteBlock.NOTE) != note) {
                c.level().setBlock(c.pos(), state.setValue(NoteBlock.NOTE, (int) note), Block.UPDATE_ALL);
                c.level().gameEvent(GameEvent.BLOCK_CHANGE, c.pos(), GameEvent.Context.of(state));
            }
            return null;
        });
        DeviceCalls.add(t, "play", c -> {
            // As a player hitting it: it only sounds with air above, unless a head chooses the sound.
            BlockState state = noteBlock(c);
            NoteBlockInstrument instrument = state.getValue(NoteBlock.INSTRUMENT);
            if (!instrument.worksAboveNoteBlock() && !c.level().getBlockState(c.pos().above()).isAir()) return false;
            c.level().blockEvent(c.pos(), state.getBlock(), 0, 0);
            c.level().gameEvent(null, GameEvent.NOTE_BLOCK_PLAY, c.pos());
            return true;
        });

        t = DeviceTypes.JUKEBOX;
        DeviceCalls.add(t, "song", c -> song(c).map(s -> s.value().description().getString()).orElse(null));
        DeviceCalls.add(t, "length", c -> song(c).map(s -> (Object) (double) s.value().lengthInSeconds()).orElse(null));
        DeviceCalls.add(t, "playing", c -> jukebox(c).getSongPlayer().isPlaying());
        DeviceCalls.add(t, "elapsed", c -> {
            var player = jukebox(c).getSongPlayer();
            return player.isPlaying() ? player.getTicksSinceSongStarted() / 20.0 : 0.0;
        });

        t = DeviceTypes.BELL;
        DeviceCalls.add(t, "ring", c -> {
            c.blockEntity(BellBlockEntity.class, "a bell");
            BlockState state = c.state();
            if (!(state.getBlock() instanceof BellBlock bell)) throw DeviceException.device("'" + c.device().name() + "' is no longer a bell");
            return bell.attemptToRing(c.level(), c.pos(), null);
        });
        DeviceCalls.add(t, "resonating", c -> {
            // Vanilla keeps whether a ring found raiders to itself; this asks the same question
            // the bell does: is it ringing, with a raider near enough to be revealed?
            BellBlockEntity bell = c.blockEntity(BellBlockEntity.class, "a bell");
            if (!bell.shaking) return false;
            BlockPos pos = c.pos();
            return !c.level().getEntitiesOfClass(LivingEntity.class, new AABB(pos).inflate(RAIDER_RANGE),
                e -> e.isAlive() && e.getType().is(EntityTypeTags.RAIDERS)
                    && pos.closerToCenterThan(e.position(), RAIDER_RANGE)).isEmpty();
        });
    }

    private static BlockState noteBlock(DeviceCall c) throws DeviceException {
        return WorkstationMethods.state(c, NoteBlock.class, "a note block");
    }

    private static JukeboxBlockEntity jukebox(DeviceCall c) throws DeviceException {
        return c.blockEntity(JukeboxBlockEntity.class, "a jukebox");
    }

    /** The song of the disc in the jukebox, playing or not. */
    private static Optional<Holder<JukeboxSong>> song(DeviceCall c) throws DeviceException {
        return JukeboxSong.fromStack(c.level().registryAccess(), jukebox(c).getTheItem());
    }
}
