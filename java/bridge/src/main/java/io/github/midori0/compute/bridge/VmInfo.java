package io.github.midori0.compute.bridge;

/**
 * What the VM reported about itself during the handshake.
 *
 * @param pid             the VM's process ID, or 0 if it doesn't run as a local process
 * @param version         the VM's version string
 * @param protocolVersion the bridge protocol version both sides agreed on
 */
public record VmInfo(long pid, String version, int protocolVersion) {
}
