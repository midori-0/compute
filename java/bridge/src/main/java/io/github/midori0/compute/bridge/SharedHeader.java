package io.github.midori0.compute.bridge;

import java.io.IOException;
import java.lang.invoke.MethodHandles;
import java.lang.invoke.VarHandle;
import java.nio.ByteOrder;
import java.nio.MappedByteBuffer;
import java.nio.channels.FileChannel;
import java.nio.charset.StandardCharsets;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.nio.file.attribute.FileAttribute;
import java.nio.file.attribute.PosixFilePermissions;
import java.util.Set;

import static io.github.midori0.compute.bridge.BridgeLayout.*;

/**
 * The header page of a bridge file, mapped into memory together with the rings after it.
 *
 * <p>Every field is read and written through {@link VarHandle}s so the VM process can touch
 * the page concurrently. The VM publishes {@link BridgeLayout#STATE_READY} with a release
 * store; {@link #state()} reads it with an acquire load, which makes the VM's earlier writes
 * to {@code vm_pid} and {@code vm_version} visible.
 */
final class SharedHeader {
    private static final VarHandle INT =
        MethodHandles.byteBufferViewVarHandle(int[].class, ByteOrder.LITTLE_ENDIAN);
    private static final VarHandle LONG =
        MethodHandles.byteBufferViewVarHandle(long[].class, ByteOrder.LITTLE_ENDIAN);

    private final MappedByteBuffer buffer;

    private SharedHeader(MappedByteBuffer buffer) {
        this.buffer = buffer;
    }

    /**
     * Creates the file at {@code path}, which must not exist yet, sized for two rings of
     * {@code ringCapacity} bytes, maps it, and writes the JVM's fields.
     */
    static SharedHeader create(Path path, long nonce, int ringCapacity) throws IOException {
        // Only this user may read or write it: it carries the nonce and every message. A new
        // file, so that nothing planted at the path (such as a symbolic link) is used.
        FileAttribute<?>[] ownerOnly = path.getFileSystem().supportedFileAttributeViews().contains("posix")
            ? new FileAttribute<?>[] {PosixFilePermissions.asFileAttribute(PosixFilePermissions.fromString("rw-------"))}
            : new FileAttribute<?>[0];
        MappedByteBuffer buffer;
        try (FileChannel channel = FileChannel.open(path, Set.of(StandardOpenOption.CREATE_NEW,
            StandardOpenOption.READ, StandardOpenOption.WRITE), ownerOnly)) {
            // Mapping READ_WRITE beyond the end of the file extends it, filled with zeros.
            buffer = channel.map(FileChannel.MapMode.READ_WRITE, 0, Ring.fileSize(ringCapacity));
        }
        SharedHeader header = new SharedHeader(buffer);
        LONG.set(buffer, OFFSET_MAGIC, MAGIC);
        INT.set(buffer, OFFSET_PROTOCOL_VERSION, PROTOCOL_VERSION);
        INT.set(buffer, OFFSET_RING_CAPACITY, ringCapacity);
        LONG.set(buffer, OFFSET_NONCE, nonce);
        INT.setRelease(buffer, OFFSET_STATE, STATE_INIT);
        buffer.force();
        return header;
    }

    /** The whole mapped bridge file. */
    MappedByteBuffer buffer() {
        return buffer;
    }

    int state() {
        return (int) INT.getAcquire(buffer, OFFSET_STATE);
    }

    /** The VM's process ID. Only meaningful once {@link #state()} is READY. */
    int vmPid() {
        return (int) INT.getAcquire(buffer, OFFSET_VM_PID);
    }

    /** The VM's version string. Only meaningful once {@link #state()} is READY. */
    String vmVersion() {
        byte[] bytes = new byte[VM_VERSION_LEN];
        int len = 0;
        while (len < VM_VERSION_LEN) {
            byte b = buffer.get(OFFSET_VM_VERSION + len);
            if (b == 0) break;
            bytes[len++] = b;
        }
        return new String(bytes, 0, len, StandardCharsets.UTF_8);
    }
}
