package io.github.midori0.compute.programmer;

import io.github.midori0.compute.parts.ComputerSpecs;

import java.util.Objects;

/**
 * Whether a player may still use the editor session they opened: checked on the server
 * thread, from the player's inventory, before every request.
 */
public final class ProgrammerChecks {
    /**
     * What is in the Programmer's slot: a data disc or a Link Card by ID (and the stamp of
     * its last use), or a ROM disc.
     */
    public record DiscRef(int id, long stamp, String rom, boolean card) {
        public static DiscRef data(int id, long stamp) {
            return new DiscRef(id, stamp, null, false);
        }

        public static DiscRef rom(String id) {
            return new DiscRef(-1, 0L, id, false);
        }

        public static DiscRef card(int id, long stamp) {
            return new DiscRef(id, stamp, null, true);
        }
    }

    public static final String NOT_HOLDING = "Hold the Handheld Programmer to use its editor.";
    public static final String DISC_CHANGED = "The disc in the Programmer changed. Open the editor again.";
    public static final String READ_ONLY = "This disc is read-only.";
    /**
     * The exception name of a reply refused because the Link Card's link was removed. The
     * editor goes read-only on it, until the card is taken out.
     */
    public static final String LINK_REMOVED = "LinkRemoved";

    /** What the editor says when a card's link to its computer was removed. */
    public static String linkRemoved(int card, int computer) {
        return "Link Card #" + card + "'s link to Computer " + computer + " was removed. Link it again to use it.";
    }

    private ProgrammerChecks() {
    }

    /**
     * Null if the request may go ahead, else why not.
     *
     * @param holdingProgrammer whether the session's hand still holds a Handheld Programmer
     * @param held              the disc in it, or null if none
     * @param session           the disc the session was opened on
     * @param writes            whether the request changes files
     */
    public static String check(boolean holdingProgrammer, DiscRef held, DiscRef session, boolean writes) {
        if (!holdingProgrammer) return NOT_HOLDING;
        if (!Objects.equals(held, session)) return DISC_CHANGED;
        if (writes && session.rom() != null) return READ_ONLY;
        return null;
    }

    /** How near a player must be to a linked computer to run and stop its programs, in blocks. */
    public static final double RUN_RANGE = 128;

    /** Where a linked computer is, as Run and Stop see it. */
    public enum Place { NOT_PLACED, NOT_LOADED, OUT_OF_RANGE, IN_RANGE }

    /** Why Run and Stop can't reach the computer, or null if they can. */
    public static String unreachable(int computer, Place place) {
        return switch (place) {
            case NOT_PLACED -> "Computer " + computer + " isn't placed";
            case NOT_LOADED -> "Computer " + computer + " isn't loaded";
            case OUT_OF_RANGE -> "Computer " + computer + " is more than " + (int) RUN_RANGE + " blocks away.";
            case IN_RANGE -> null;
        };
    }

    /**
     * The computer's state for the status bar.
     *
     * @param on       whether the computer is on (its program hasn't ended)
     * @param atPrompt whether the terminal is at its prompt
     * @param program  the running program's path, or null
     */
    public static String state(int computer, Place place, boolean on, boolean atPrompt, String program) {
        String name = "Computer " + computer;
        if (place == Place.NOT_PLACED) return name + " isn't placed";
        if (place == Place.NOT_LOADED) return name + " is not loaded";
        if (!on) return name + " is off";
        if (program != null) return name + " is running " + fileName(program);
        return atPrompt ? name + " is at the terminal" : name + " is starting";
    }

    /**
     * For a Link Card's session: null while the computer still has the hard drive the
     * session was opened on, else why not. Its files are on that drive.
     *
     * @param driveNow the ID of the drive the computer has now, or -1 for none
     */
    public static String checkDrive(int computer, int driveNow, int sessionDrive) {
        if (driveNow == sessionDrive) return null;
        return driveNow < 0 ? noDrive(computer)
            : "Computer " + computer + " has a different hard drive now. Open the editor again.";
    }

    /** What the editor says when a card's computer has no hard drive to open. */
    public static String noDrive(int computer) {
        return "Computer " + computer + " has no hard drive.";
    }

    /** Why Run can't turn on a computer that is missing parts. */
    public static String needsParts(int computer, java.util.Set<ComputerSpecs.Part> missing) {
        java.util.List<String> names = new java.util.ArrayList<>();
        for (ComputerSpecs.Part p : missing) {
            names.add(switch (p) {
                case HARD_DRIVE -> "a hard drive";
                case MEMORY -> "memory";
                case GRAPHICS_CARD -> "a graphics card";
            });
        }
        String list = names.size() == 1 ? names.getFirst()
            : String.join(", ", names.subList(0, names.size() - 1)) + " and " + names.getLast();
        return "Computer " + computer + " needs " + list + " to turn on.";
    }

    /** Why Run is refused while a program runs, or null if it may run. */
    public static String refuseRun(int computer, String program) {
        return program == null ? null
            : "Computer " + computer + " is running " + fileName(program) + ". Press Stop first.";
    }

    private static String fileName(String path) {
        return path.substring(path.lastIndexOf('/') + 1);
    }

    /**
     * For a Link Card's session: null while the card is still linked to the computer the
     * session was opened on, else why not.
     *
     * @param linkedNow the computer the world now links the card to, or -1
     */
    public static String checkLink(int card, int linkedNow, int computer) {
        return linkedNow == computer ? null : linkRemoved(card, computer);
    }
}
