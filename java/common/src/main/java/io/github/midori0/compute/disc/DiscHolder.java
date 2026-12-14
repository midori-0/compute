package io.github.midori0.compute.disc;

/** A block entity that can hold a data disc, such as a disc drive. */
public interface DiscHolder {
    /** The ID of the data disc it holds, or -1 if it holds none. */
    int discId();
}
