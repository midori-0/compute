package io.github.midori0.compute.network;

import io.netty.buffer.Unpooled;
import net.minecraft.network.RegistryFriendlyByteBuf;
import org.junit.jupiter.api.Test;

import java.nio.charset.StandardCharsets;

import static org.junit.jupiter.api.Assertions.*;

class ComputerStatePayloadTest {
    @Test
    void truncatesOverlongAsciiAndMultiByteMessagesWithinCodecLimit() {
        String longAscii = "x".repeat(5000);
        ComputerStatePayload ascii = new ComputerStatePayload(7, 2, longAscii);
        assertTrue(ascii.message().endsWith("..."));
        assertTrue(ascii.message().length() <= ComputerStatePayload.MAX_MESSAGE_BYTES);
        assertTrue(ascii.message().getBytes(StandardCharsets.UTF_8).length <= ComputerStatePayload.MAX_MESSAGE_BYTES);

        // 3-byte UTF-8 characters: 2000 chars = 6000 bytes > 4096 bytes.
        String longCjk = "漢".repeat(2000);
        ComputerStatePayload cjk = new ComputerStatePayload(8, 2, longCjk);
        assertTrue(cjk.message().endsWith("..."));
        assertTrue(cjk.message().getBytes(StandardCharsets.UTF_8).length <= ComputerStatePayload.MAX_MESSAGE_BYTES);

        // 4-byte supplementary emoji: never splits a UTF-16 surrogate pair.
        String longEmoji = "\uD83D\uDE00".repeat(1500);
        ComputerStatePayload emoji = new ComputerStatePayload(9, 2, longEmoji);
        assertTrue(emoji.message().endsWith("..."));
        assertTrue(emoji.message().getBytes(StandardCharsets.UTF_8).length <= ComputerStatePayload.MAX_MESSAGE_BYTES);
        for (int i = 0; i < emoji.message().length(); i++) {
            char ch = emoji.message().charAt(i);
            if (Character.isHighSurrogate(ch)) {
                assertTrue(i + 1 < emoji.message().length() && Character.isLowSurrogate(emoji.message().charAt(i + 1)));
                i++;
            } else {
                assertFalse(Character.isLowSurrogate(ch));
            }
        }

        // Null becomes empty string.
        assertEquals("", new ComputerStatePayload(1, 0, null).message());

        // Round-trips cleanly through the Netty StreamCodec without throwing EncoderException.
        for (ComputerStatePayload p : new ComputerStatePayload[]{ascii, cjk, emoji}) {
            RegistryFriendlyByteBuf buf = new RegistryFriendlyByteBuf(Unpooled.buffer(), null);
            ComputerStatePayload.CODEC.encode(buf, p);
            assertEquals(p, ComputerStatePayload.CODEC.decode(buf));
        }
    }
}
