package io.github.midori0.compute.network;

import java.util.function.Consumer;

/**
 * Where clientbound payloads go. Common code can't refer to client classes (they don't
 * exist on dedicated servers), so the client sets these when it starts; until then, and on
 * servers, payloads are ignored.
 */
public final class ClientDispatch {
    public static volatile Consumer<ScreenUpdatePayload> screen = p -> {
    };
    public static volatile Consumer<ComputerStatePayload> state = p -> {
    };
    public static volatile Consumer<ServerDataPayload> serverData = p -> {
    };
    public static volatile Consumer<ProgrammerOpenPayload> programmerOpen = p -> {
    };
    public static volatile Consumer<ProgrammerReplyPayload> programmerReply = p -> {
    };
    public static volatile Consumer<ProgrammerStatusPayload> programmerStatus = p -> {
    };
    public static volatile Consumer<OpenRenamePayload> openRename = p -> {
    };
    public static volatile Consumer<MonitorUpdatePayload> monitor = p -> {
    };

    private ClientDispatch() {
    }
}
