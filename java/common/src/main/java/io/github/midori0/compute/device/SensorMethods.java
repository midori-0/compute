package io.github.midori0.compute.device;

import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.util.Mth;
import net.minecraft.world.Container;
import net.minecraft.world.entity.vehicle.AbstractMinecart;
import net.minecraft.world.inventory.AbstractContainerMenu;
import net.minecraft.world.level.LightLayer;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.CalibratedSculkSensorBlock;
import net.minecraft.world.level.block.DaylightDetectorBlock;
import net.minecraft.world.level.block.DetectorRailBlock;
import net.minecraft.world.level.block.LightningRodBlock;
import net.minecraft.world.level.block.SculkSensorBlock;
import net.minecraft.world.level.block.entity.SculkSensorBlockEntity;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.gameevent.GameEvent;
import net.minecraft.world.phys.AABB;

import java.util.List;

/**
 * Device types for blocks that sense things: sculk sensors, daylight detectors,
 * lightning rods and detector rails. The daylight detector also reports the world as seen
 * from where it stands: the time, the weather, the moon, the biome and the dimension.
 */
final class SensorMethods {
    private SensorMethods() {
    }

    static void register() {
        String t = DeviceTypes.SCULK_SENSOR;
        DeviceCalls.add(t, "phase", c -> sculkSensor(c).getValue(SculkSensorBlock.PHASE).getSerializedName());
        DeviceCalls.add(t, "frequency", c -> (long) c.blockEntity(SculkSensorBlockEntity.class, "a sculk sensor")
            .getLastVibrationFrequency());
        DeviceCalls.add(t, "calibration", c -> {
            BlockState state = sculkSensor(c);
            if (!(state.getBlock() instanceof CalibratedSculkSensorBlock)) return null;
            // As the calibrated sensor itself reads it: the signal reaching its back.
            Direction back = state.getValue(CalibratedSculkSensorBlock.FACING).getOpposite();
            BlockPos from = c.pos().relative(back);
            return (long) (c.level().isLoaded(from) ? c.level().getSignal(from, back) : 0);
        });

        t = DeviceTypes.DAYLIGHT_DETECTOR;
        DeviceCalls.add(t, "light", c -> {
            daylightDetector(c);
            return (long) c.level().getMaxLocalRawBrightness(c.pos());
        });
        DeviceCalls.add(t, "sky_light", c -> {
            daylightDetector(c);
            return (long) c.level().getBrightness(LightLayer.SKY, c.pos());
        });
        DeviceCalls.add(t, "block_light", c -> {
            daylightDetector(c);
            return (long) c.level().getBrightness(LightLayer.BLOCK, c.pos());
        });
        DeviceCalls.add(t, "output", c -> (long) daylightDetector(c).getValue(DaylightDetectorBlock.POWER));
        DeviceCalls.add(t, "inverted", c -> daylightDetector(c).getValue(DaylightDetectorBlock.INVERTED));
        DeviceCalls.add(t, "set_inverted", c -> {
            BlockState state = daylightDetector(c);
            boolean inverted = c.bool(0);
            if (state.getValue(DaylightDetectorBlock.INVERTED) != inverted) {
                // As a player's click: switch it, then put out the signal it now gives.
                BlockState now = state.setValue(DaylightDetectorBlock.INVERTED, inverted);
                c.level().setBlock(c.pos(), now, Block.UPDATE_CLIENTS);
                c.level().gameEvent(GameEvent.BLOCK_CHANGE, c.pos(), GameEvent.Context.of(now));
                updateSignal(now, c.level(), c.pos());
            }
            return null;
        });
        DeviceCalls.add(t, "time", c -> {
            daylightDetector(c);
            return Math.floorMod(c.level().getDayTime(), 24000L);
        });
        DeviceCalls.add(t, "day", c -> {
            daylightDetector(c);
            return Math.floorDiv(c.level().getDayTime(), 24000L);
        });
        DeviceCalls.add(t, "raining", c -> {
            daylightDetector(c);
            return c.level().isRaining();
        });
        DeviceCalls.add(t, "thundering", c -> {
            daylightDetector(c);
            return c.level().isThundering();
        });
        DeviceCalls.add(t, "moon", c -> {
            daylightDetector(c);
            return (long) c.level().getMoonPhase();
        });
        DeviceCalls.add(t, "biome", c -> {
            daylightDetector(c);
            return c.level().getBiome(c.pos()).unwrapKey().map(k -> k.location().toString()).orElse(null);
        });
        DeviceCalls.add(t, "dimension", c -> {
            daylightDetector(c);
            return c.level().dimension().location().toString();
        });

        DeviceCalls.add(DeviceTypes.LIGHTNING_ROD, "powered",
            c -> WorkstationMethods.state(c, LightningRodBlock.class, "a lightning rod").getValue(LightningRodBlock.POWERED));

        t = DeviceTypes.DETECTOR_RAIL;
        DeviceCalls.add(t, "cart", c -> {
            AbstractMinecart cart = cart(c);
            return cart == null ? null : BuiltInRegistries.ENTITY_TYPE.getKey(cart.getType()).toString();
        });
        DeviceCalls.add(t, "fill", c -> {
            AbstractMinecart cart = cart(c);
            return (long) (cart instanceof Container container ? AbstractContainerMenu.getRedstoneSignalFromContainer(container) : 0);
        });
    }

    private static BlockState sculkSensor(DeviceCall c) throws DeviceException {
        return WorkstationMethods.state(c, SculkSensorBlock.class, "a sculk sensor");
    }

    private static BlockState daylightDetector(DeviceCall c) throws DeviceException {
        return WorkstationMethods.state(c, DaylightDetectorBlock.class, "a daylight detector");
    }

    /**
     * The signal a daylight detector gives now, put out at once, as vanilla's detector works
     * it out when a player switches it (otherwise it only does so once a second).
     */
    private static void updateSignal(BlockState state, ServerLevel level, BlockPos pos) {
        int signal = level.getBrightness(LightLayer.SKY, pos) - level.getSkyDarken();
        float angle = level.getSunAngle(1.0f);
        if (state.getValue(DaylightDetectorBlock.INVERTED)) {
            signal = 15 - signal;
        } else if (signal > 0) {
            float toward = angle < (float) Math.PI ? 0.0f : (float) (Math.PI * 2);
            angle += (toward - angle) * 0.2f;
            signal = Math.round(signal * Mth.cos(angle));
        }
        signal = Mth.clamp(signal, 0, 15);
        if (state.getValue(DaylightDetectorBlock.POWER) != signal) {
            level.setBlock(pos, state.setValue(DaylightDetectorBlock.POWER, signal), Block.UPDATE_ALL);
        }
    }

    /** The minecart on a detector rail, found as the rail finds it, or null. */
    private static AbstractMinecart cart(DeviceCall c) throws DeviceException {
        WorkstationMethods.state(c, DetectorRailBlock.class, "a detector rail");
        BlockPos p = c.pos();
        AABB area = new AABB(p.getX() + 0.2, p.getY(), p.getZ() + 0.2, p.getX() + 0.8, p.getY() + 0.8, p.getZ() + 0.8);
        List<AbstractMinecart> carts = c.level().getEntitiesOfClass(AbstractMinecart.class, area, e -> e.isAlive());
        return carts.isEmpty() ? null : carts.getFirst();
    }
}
