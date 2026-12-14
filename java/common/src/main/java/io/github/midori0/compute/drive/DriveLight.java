package io.github.midori0.compute.drive;

import net.minecraft.util.StringRepresentable;

/** The light on a drive's front: off when empty, green with a disc in it, blinking amber while burning. */
public enum DriveLight implements StringRepresentable {
    OFF("off"),
    DISC("disc"),
    BURNING("burning");

    private final String name;

    DriveLight(String name) {
        this.name = name;
    }

    @Override
    public String getSerializedName() {
        return name;
    }
}
