package io.github.midori0.compute.bridge;

import org.junit.jupiter.api.Test;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

import static org.junit.jupiter.api.Assertions.*;

class ValuesTest {
    @Test
    void valuesRoundTrip() throws Exception {
        Map<Object, Object> dict = new LinkedHashMap<>();
        dict.put("k", List.of());
        List<Object> value = new ArrayList<>(Arrays.asList(null, true, false, -5L, 1.5, "héllo", dict));
        assertEquals(value, Values.decode(Values.encode(value)));
        byte[] bytes = (byte[]) Values.decode(Values.encode(new byte[]{0, (byte) 255}));
        assertArrayEquals(new byte[]{0, (byte) 255}, bytes);
    }

    @Test
    void matchesTheRustEncoding() {
        // [None, True, 7, "a"] as encoded by compute-protocol's Value::encode.
        byte[] expected = {7, 4, 0, 0, 0, 0, 2, 3, 7, 0, 0, 0, 0, 0, 0, 0, 5, 1, 0, 0, 0, 'a'};
        assertArrayEquals(expected, Values.encode(Arrays.asList(null, true, 7L, "a")));
    }

    @Test
    void rejectsMalformed() {
        assertThrows(Values.DecodeException.class, () -> Values.decode(new byte[0]));
        assertThrows(Values.DecodeException.class, () -> Values.decode(new byte[]{9}));
        assertThrows(Values.DecodeException.class, () -> Values.decode(new byte[]{0, 0}));
        assertThrows(Values.DecodeException.class, () -> Values.decode(new byte[]{5, 10, 0, 0, 0, 'a'}));
        assertThrows(Values.DecodeException.class, () -> Values.decode(new byte[]{7, -1, -1, -1, -1}));
        // Invalid UTF-8 throws, and subsequent valid decodes on the same thread still succeed.
        assertThrows(Values.DecodeException.class, () -> Values.decode(new byte[]{5, 2, 0, 0, 0, (byte) 0xFF, (byte) 0xFE}));
        assertDoesNotThrow(() -> assertEquals("ok", Values.decode(Values.encode("ok"))));
    }

    @Test
    void encodedSizeAndRawListMatchEncode() throws Exception {
        Map<Object, Object> dict = new LinkedHashMap<>();
        dict.put("emoji", "\uD83D\uDE00");
        dict.put("unpaired", "\uD800");
        dict.put("cjk", "漢字");
        List<Object> items = new ArrayList<>(Arrays.asList(null, true, false, 42, -9L, 3.25, "", "abc", new byte[]{1, 2, 3}, dict));
        assertEquals(Values.encode(items).length, Values.encodedSize(items));

        List<byte[]> encodedItems = items.stream().map(Values::encode).toList();
        byte[] rawList = Values.encodeRawList(encodedItems);
        assertArrayEquals(Values.encode(items), rawList);
    }
}
