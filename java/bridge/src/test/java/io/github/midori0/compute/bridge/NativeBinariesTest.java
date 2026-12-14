package io.github.midori0.compute.bridge;

import org.junit.jupiter.api.Test;

import java.util.Optional;

import static org.junit.jupiter.api.Assertions.assertEquals;

class NativeBinariesTest {
    @Test
    void mapsSupportedPlatforms() {
        assertEquals(Optional.of("linux-x86_64"), NativeBinaries.platform("Linux", "amd64"));
        assertEquals(Optional.of("linux-aarch64"), NativeBinaries.platform("Linux", "aarch64"));
        assertEquals(Optional.of("windows-x86_64"), NativeBinaries.platform("Windows 11", "amd64"));
        assertEquals(Optional.of("macos-aarch64"), NativeBinaries.platform("Mac OS X", "aarch64"));
        assertEquals(Optional.of("macos-x86_64"), NativeBinaries.platform("Mac OS X", "x86_64"));
    }

    @Test
    void rejectsUnsupportedPlatforms() {
        assertEquals(Optional.empty(), NativeBinaries.platform("FreeBSD", "amd64"));
        assertEquals(Optional.empty(), NativeBinaries.platform("Linux", "riscv64"));
    }

    @Test
    void windowsBinaryHasExeSuffix() {
        assertEquals("compute-vm.exe", NativeBinaries.executableName("windows-x86_64"));
        assertEquals("compute-vm", NativeBinaries.executableName("linux-x86_64"));
    }
}
