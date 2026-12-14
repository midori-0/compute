package io.github.midori0.compute.bridge;

import java.io.IOException;
import java.io.InputStream;
import java.nio.file.AtomicMoveNotSupportedException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
import java.util.HexFormat;
import java.util.Locale;
import java.util.Optional;

/**
 * Finds the {@code compute-vm} binary for this platform inside the mod jar and extracts it.
 *
 * <p>Binaries are packaged as {@code /natives/<platform>/compute-vm[.exe]}. Each one is
 * extracted to {@code <cacheDir>/<hash>/}, named by a prefix of its SHA-256, so different
 * versions never overwrite each other. An existing copy is reused only if its hash still
 * matches the one in the jar.
 */
public final class NativeBinaries {
    private static final String RESOURCE_ROOT = "/natives/";

    private NativeBinaries() {
    }

    /**
     * The platform ID for this machine, such as {@code linux-x86_64}, or empty if Compute
     * doesn't ship a binary for it.
     */
    public static Optional<String> platform() {
        return platform(System.getProperty("os.name"), System.getProperty("os.arch"));
    }

    static Optional<String> platform(String osName, String osArch) {
        String os = osName.toLowerCase(Locale.ROOT);
        String arch = osArch.toLowerCase(Locale.ROOT);

        String osId;
        if (os.startsWith("windows")) osId = "windows";
        else if (os.startsWith("mac") || os.startsWith("darwin")) osId = "macos";
        else if (os.startsWith("linux")) osId = "linux";
        else return Optional.empty();

        String archId = switch (arch) {
            case "amd64", "x86_64", "x64" -> "x86_64";
            case "aarch64", "arm64" -> "aarch64";
            default -> null;
        };
        if (archId == null) return Optional.empty();
        return Optional.of(osId + "-" + archId);
    }

    /** The executable's file name on this platform. */
    public static String executableName(String platform) {
        return platform.startsWith("windows") ? "compute-vm.exe" : "compute-vm";
    }

    /**
     * Extracts the binary for this platform into {@code cacheDir}.
     *
     * @throws VmStartException if this platform is unsupported or the jar has no binary for it
     */
    public static Path extract(Path cacheDir) throws VmStartException {
        String platform = platform().orElseThrow(() -> new VmStartException(
            "Compute has no VM binary for " + System.getProperty("os.name") + " on "
                + System.getProperty("os.arch")));
        String name = executableName(platform);
        String resource = RESOURCE_ROOT + platform + "/" + name;

        byte[] bytes;
        try (InputStream in = NativeBinaries.class.getResourceAsStream(resource)) {
            if (in == null) {
                throw new VmStartException("This Compute build doesn't include " + resource);
            }
            bytes = in.readAllBytes();
        } catch (IOException e) {
            throw new VmStartException("Cannot read " + resource, e);
        }

        byte[] digest = sha256(bytes);
        Path target = cacheDir.resolve(HexFormat.of().formatHex(digest).substring(0, 16)).resolve(name);
        try {
            // Re-check the hash of an existing copy so a damaged or altered file is replaced.
            if (!Files.isRegularFile(target) || !MessageDigest.isEqual(sha256(Files.readAllBytes(target)), digest)) {
                Files.createDirectories(target.getParent());
                Path temp = Files.createTempFile(target.getParent(), name, ".tmp");
                try {
                    Files.write(temp, bytes);
                    try {
                        Files.move(temp, target, StandardCopyOption.REPLACE_EXISTING, StandardCopyOption.ATOMIC_MOVE);
                    } catch (AtomicMoveNotSupportedException e) {
                        Files.move(temp, target, StandardCopyOption.REPLACE_EXISTING);
                    }
                } finally {
                    Files.deleteIfExists(temp);
                }
            }
            if (!Files.isExecutable(target) && !target.toFile().setExecutable(true)) {
                throw new VmStartException("Cannot mark " + target + " as executable");
            }
        } catch (IOException e) {
            throw new VmStartException("Cannot extract the VM binary to " + target, e);
        }
        return target;
    }

    private static byte[] sha256(byte[] bytes) {
        try {
            return MessageDigest.getInstance("SHA-256").digest(bytes);
        } catch (NoSuchAlgorithmException e) {
            throw new IllegalStateException("SHA-256 is always available", e);
        }
    }
}
