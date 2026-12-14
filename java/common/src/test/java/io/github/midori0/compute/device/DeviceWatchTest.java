package io.github.midori0.compute.device;

import org.junit.jupiter.api.Test;

import java.util.List;

import static org.junit.jupiter.api.Assertions.*;

class DeviceWatchTest {
    @Test
    void needsLookSkipsUnwatchedDevicesAndIncludesWatchedTypes() {
        assertFalse(DeviceWatch.needsLook(List.of()));
        assertFalse(DeviceWatch.needsLook(List.of(DeviceTypes.INVENTORY)));
        assertFalse(DeviceWatch.needsLook(List.of(DeviceTypes.MONITOR)));
        assertFalse(DeviceWatch.needsLook(List.of(DeviceTypes.FURNACE, DeviceTypes.INVENTORY)));
        assertFalse(DeviceWatch.needsLook(List.of(DeviceTypes.DRIVE, DeviceTypes.REDSTONE_INTERFACE)));
        assertFalse(DeviceWatch.needsLook(List.of(DeviceTypes.FLUID_TANK, DeviceTypes.ENERGY_STORAGE)));

        assertTrue(DeviceWatch.needsLook(List.of(DeviceTypes.SCULK_SENSOR)));
        assertTrue(DeviceWatch.needsLook(List.of(DeviceTypes.JUKEBOX)));
        assertTrue(DeviceWatch.needsLook(List.of(DeviceTypes.LIGHTNING_ROD)));
        assertTrue(DeviceWatch.needsLook(List.of(DeviceTypes.SIGN)));
        assertTrue(DeviceWatch.needsLook(List.of(DeviceTypes.LECTERN)));
        assertTrue(DeviceWatch.needsLook(List.of(DeviceTypes.CHISELED_BOOKSHELF)));
        assertTrue(DeviceWatch.needsLook(List.of(DeviceTypes.INVENTORY, DeviceTypes.CRAFTER)));
    }

    @Test
    void changedByProgramIgnoresNullSafely() {
        assertDoesNotThrow(() -> DeviceWatch.changedByProgram(null));
        assertDoesNotThrow(DeviceWatch::clear);
    }
}
