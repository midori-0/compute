package io.github.midori0.compute.cable;

import net.minecraft.util.StringRepresentable;

/** What a cable block shows on one of its faces. */
public enum CableSide implements StringRepresentable {
    NONE("none"),
    /** An arm joining the cable next to it. */
    CABLE("cable"),
    /** A connector whose light is off: it is off, or no computer is on its network. */
    CONNECTOR("connector"),
    /** A connector that is on, with a computer on its network. */
    CONNECTOR_LIT("connector_lit");

    private final String name;

    CableSide(String name) {
        this.name = name;
    }

    public boolean isConnector() {
        return this == CONNECTOR || this == CONNECTOR_LIT;
    }

    @Override
    public String getSerializedName() {
        return name;
    }
}
