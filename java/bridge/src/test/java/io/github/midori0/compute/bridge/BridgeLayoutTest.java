package io.github.midori0.compute.bridge;

import org.junit.jupiter.api.Test;

import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.StandardCharsets;

import static org.junit.jupiter.api.Assertions.assertEquals;

class BridgeLayoutTest {
    @Test
    void magicSpellsName() {
        byte[] bytes = ByteBuffer.allocate(8).order(ByteOrder.LITTLE_ENDIAN).putLong(BridgeLayout.MAGIC).array();
        assertEquals("CMPTSHM\0", new String(bytes, StandardCharsets.US_ASCII));
    }
}
