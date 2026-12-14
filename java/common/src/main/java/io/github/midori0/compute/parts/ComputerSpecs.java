package io.github.midori0.compute.parts;

import java.util.EnumSet;
import java.util.Set;

/**
 * What a computer's parts give it. A computer needs all three parts to turn on.
 *
 * @param width         screen width in pixels, from its graphics card
 * @param height        screen height in pixels
 * @param memoryLimit   memory cap in bytes, from its memory
 * @param drive         the ID of its hard drive, whose files it uses
 * @param diskCapacity  the hard drive's capacity in bytes
 */
public record ComputerSpecs(int width, int height, long memoryLimit, int drive, long diskCapacity) {
    /** A part a computer needs, in the order a message lists them. */
    public enum Part { HARD_DRIVE, MEMORY, GRAPHICS_CARD }

    /** The specs, or (with null specs) the parts that are missing. */
    public record Check(ComputerSpecs specs, Set<Part> missing) {
        public boolean complete() {
            return specs != null;
        }
    }

    /**
     * The specs of a computer with these parts.
     *
     * @param drive         its hard drive's ID, or -1 if it has none
     * @param memoryLevel   its memory's level, or 0 if it has none
     * @param graphicsLevel its graphics card's level, or 0 if it has none
     */
    public static Check of(int drive, long driveCapacity, int memoryLevel, int graphicsLevel) {
        EnumSet<Part> missing = EnumSet.noneOf(Part.class);
        if (drive < 0) missing.add(Part.HARD_DRIVE);
        if (memoryLevel <= 0) missing.add(Part.MEMORY);
        if (graphicsLevel <= 0) missing.add(Part.GRAPHICS_CARD);
        if (!missing.isEmpty()) return new Check(null, missing);
        return new Check(new ComputerSpecs(Parts.width(graphicsLevel), Parts.height(graphicsLevel),
            Parts.memory(memoryLevel), drive, driveCapacity), Set.of());
    }

    /** The missing parts as bits (1 << ordinal), for sending to clients. */
    public static int mask(Set<Part> missing) {
        int bits = 0;
        for (Part p : missing) bits |= 1 << p.ordinal();
        return bits;
    }

    public static Set<Part> unmask(int bits) {
        EnumSet<Part> missing = EnumSet.noneOf(Part.class);
        for (Part p : Part.values()) if ((bits & 1 << p.ordinal()) != 0) missing.add(p);
        return missing;
    }
}
