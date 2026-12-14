# Events: keys, typed characters, pastes and mouse input on the computer's screen,
# devices joining or leaving the computer's network, redstone, and what devices report,
# such as a player touching a monitor.
import host

_devices = None


def _devices_mod():
    global _devices
    if _devices is None:
        import devices
        _devices = devices
    return _devices


class Event:
    def __init__(self, name):
        self.name = name
        self.key = None
        self.repeat = None
        self.char = None
        self.text = None
        self.button = None
        self.x = None
        self.y = None
        self.direction = None
        self.device = None
        self.drive = None
        self.side = None
        self.level = None
        self.frequency = None
        self.page = None
        self.slot = None
        self.item = None
        self.player = None

    def __repr__(self):
        return "Event(" + repr(self.name) + ")"


def _event(raw):
    e = Event(raw[0])
    args = raw[1:]
    if e.name == "key":
        e.key, e.repeat = args[0], args[1]
    elif e.name == "key_up":
        e.key = args[0]
    elif e.name == "char":
        e.char = args[0]
    elif e.name == "paste":
        e.text = args[0]
    elif e.name in ("mouse_click", "mouse_up", "mouse_drag"):
        e.button, e.x, e.y = args[0], args[1], args[2]
    elif e.name == "mouse_scroll":
        e.direction, e.x, e.y = args[0], args[1], args[2]
    elif e.name in ("device_added", "device_removed"):
        e.device = _devices_mod()._handle(args[0], args[1], args[2])
    elif e.name == "redstone":
        e.device = _device(args[0])
        e.side, e.level = args[1], args[2]
    elif e.name in _DEVICE_EVENTS:
        e.device = _device(args[0])
        if e.name == "vibration":
            e.frequency = args[1]
        elif e.name == "sign_edited":
            e.side = args[1]
        elif e.name == "page_turned":
            e.page = args[1]
        elif e.name == "book_changed":
            e.slot = args[1]
        elif e.name == "crafted":
            e.item = None if args[1] is None else _devices_mod().Item(args[1][0], args[1][1])
        elif e.name in ("disc_inserted", "disc_removed"):
            e.drive = e.device
        elif e.name == "monitor_touched":
            e.x, e.y, e.player = args[1], args[2], args[3]
    return e


# Events about a device, which come with the device first.
_DEVICE_EVENTS = ("vibration", "jukebox_finished", "lightning", "sign_edited", "page_turned", "book_changed",
                  "crafted", "inventory_changed", "disc_inserted", "disc_removed", "monitor_touched",
                  "monitor_resized")


def _device(raw):
    """A device's handle from an event's [name, types, block], or None."""
    return None if raw is None else _devices_mod()._handle(raw[0], raw[1], raw[2])


def events():
    """Yields each event as it happens, waiting for the next one."""
    while True:
        yield _event(host.call("event.pull"))


def poll():
    """The next event if one is waiting, or None at once, for programs that must keep
    running, such as games."""
    raw = host.call("event.poll")
    return None if raw is None else _event(raw)


_handlers = {}


def on(name):
    """A decorator that calls the function with every event called `name` while run() runs."""
    def register(function):
        if name in _handlers:
            _handlers[name].append(function)
        else:
            _handlers[name] = [function]
        return function
    return register


def clear():
    """Removes every handler registered with @on."""
    _handlers.clear()


def run():
    """Dispatches events to the functions registered with @on, forever."""
    try:
        for event in events():
            for handler in _handlers.get(event.name, []):
                handler(event)
    finally:
        _handlers.clear()
