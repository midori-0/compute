package io.github.midori0.compute.computer;

import io.github.midori0.compute.bridge.Values;
import org.junit.jupiter.api.Test;

import java.util.Arrays;
import java.util.List;

import static org.junit.jupiter.api.Assertions.*;

class ServerComputersTest {
    private static boolean valid(Object... event) {
        return ServerComputers.isValidEvent(Values.encode(Arrays.asList(event)));
    }

    @Test
    void acceptsOnlyKnownEventsWithTheRightArguments() {
        assertTrue(valid("key", 257L, false));
        assertTrue(valid("key_up", 257L));
        assertTrue(valid("char", "a"));
        assertTrue(valid("char", "\uD83D\uDE00"));
        assertTrue(valid("paste", "hello world"));
        assertTrue(valid("paste", "x".repeat(4096)));
        assertTrue(valid("mouse_click", 1L, 10L, 20L));
        assertTrue(valid("mouse_up", 1L, 10L, 20L));
        assertTrue(valid("mouse_drag", 1L, 10L, 20L));
        assertTrue(valid("mouse_scroll", -1L, 10L, 20L));
        assertTrue(valid("terminate"));

        // Unknown names, wrong argument counts, wrong per-event types, and oversized strings.
        assertFalse(valid("shutdown"));
        assertFalse(valid("key", 257L));
        assertFalse(valid("key", "257", false));
        assertFalse(valid("key", 257L, 1L));
        assertFalse(valid("key_up", "a"));
        assertFalse(valid("char", ""));
        assertFalse(valid("char", "ab"));
        assertFalse(valid("char", 65L));
        assertFalse(valid("char", "a", "b"));
        assertFalse(valid("char", List.of("nested")));
        assertFalse(valid("paste", ""));
        assertFalse(valid("paste", "x".repeat(4097)));
        assertFalse(valid("paste", 123L));
        assertFalse(valid("mouse_click", "1", 10L, 20L));
        assertFalse(valid("mouse_scroll", true, 10L, 20L));
        assertFalse(valid("terminate", 1L));
        assertFalse(valid(42L));
        assertFalse(ServerComputers.isValidEvent(Values.encode(List.of())));
        assertFalse(ServerComputers.isValidEvent(Values.encode("key")));
        assertFalse(ServerComputers.isValidEvent(new byte[] {7, 1}));
    }

    @Test
    void clampsComputerLabelsTo32CodePoints() {
        assertNull(ComputerBlockEntity.clampLabel(null));
        String emojis = "\uD83D\uDE00".repeat(32);
        assertEquals(emojis, ComputerBlockEntity.clampLabel(emojis));
        assertEquals(emojis, ComputerBlockEntity.clampLabel(emojis + "extra"));
        assertEquals("a".repeat(32), ComputerBlockEntity.clampLabel("a".repeat(50)));
    }
}
