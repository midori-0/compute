# Redstone on the computer's own sides. Each side reads the signal reaching it, and sends
# one out, both from 0 to 15:
#
#     import redstone
#     redstone.left.output = 15        # power the block on the computer's left
#     if redstone.back.input:          # the signal reaching its back
#         ...
#
# Sides are relative to the way the computer faces: its front, and its left and right as
# seen from the computer. They send a signal as a redstone block does, which powers dust
# and mechanisms next to them, but not through a solid block. Every side goes back to 0
# when the program stops. A Redstone Interface's sides work the same way (see devices).
# The "redstone" event comes when an input changes (see events).

SIDES = ("front", "back", "left", "right", "top", "bottom")


class Side:
    """One side of the computer, or of a Redstone Interface."""

    def __init__(self, side, device=None):
        self._side = side
        self._device = device

    def _call(self, computer_method, device_method, *args):
        if self._device is None:
            # Imported here, as devices imports this module.
            import devices
            return devices._computer_call(computer_method, [self._side] + [a for a in args])
        return self._device._call(device_method, self._side, *args)

    @property
    def name(self):
        """The side's name, such as "left"."""
        return self._side

    @property
    def input(self):
        """The signal reaching this side, from 0 to 15."""
        return self._call("computer.redstone_input", "redstone_interface.input")

    @property
    def output(self):
        """The signal this side sends out, from 0 to 15. Assign to change it."""
        return self._call("computer.redstone_output", "redstone_interface.output")

    @output.setter
    def output(self, level):
        self._call("computer.set_redstone_output", "redstone_interface.set_output", level)

    def __repr__(self):
        return "Side(" + repr(self._side) + ")"


front = Side("front")
back = Side("back")
left = Side("left")
right = Side("right")
top = Side("top")
bottom = Side("bottom")
