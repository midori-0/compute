# Devices: the blocks on the computer's cable network, such as chests and furnaces.
#
#     from devices import find, Inventory, Furnace
#     chest = find("storage")          # by name
#     furnace = find(Furnace)          # the first device of a type
#     barrel = find(lambda d: d.block == "minecraft:barrel")    # the first that passes a test
#     chests = [d for d in list() if d.block == "minecraft:chest"]  # every match
#
# Every call runs in Minecraft on the server thread, so it may take up to a tick to
# answer. Methods take timeout= (seconds, at most 60). A call that runs out of time raises
# TimeoutError, but what it did may still have happened, so check before trying again.
#
# Calls made inside a batch run together when its with block ends, in one tick, and each
# gives a Pending whose value exists after that:
#
#     with batch():
#         coal = chest.count("minecraft:coal")
#         chest.move(0, to=furnace.fuel, count=8)
#         progress = furnace.progress
#     print(coal.value, progress.value)
import host
import redstone
import time

# Slots read per call by items(), the VM's limit for one reply.
_PAGE = 128

# The batch whose with block is running, which collects calls instead of making them.
_batch = None


def _computer_call(method, args, timeout=None, convert=None):
    """Calls a method of the computer's own block, such as a redstone side, in Minecraft,
    or adds it to the batch being collected. convert, if given, turns its result into what
    the program sees."""
    if _batch is not None:
        return _batch._add([method] + args, convert)
    result = host.call("computer.call", timeout, method, *args)
    return result if convert is None else convert(result)


def _unbatched(what):
    """Fails inside a batch, for a call whose answer Python needs at once."""
    if _batch is not None:
        raise RuntimeError(what + " can't be batched, as its answer is needed at once")


class Device:
    """A device on the network, known by its name. While no device has that name, calls
    on the handle raise DeviceError. Once one does again, the handle works again."""
    _type = None
    _methods = ()

    def __init__(self, name, types, block):
        self._name = name
        self._types = tuple(types)
        self._block = block

    @property
    def name(self):
        """The device's name on the network, such as "chest_0"."""
        return self._name

    @property
    def types(self):
        """The device's types, such as ("inventory", "furnace")."""
        self._look()
        return self._types

    @property
    def block(self):
        """The ID of the block the device is now, such as "minecraft:chest". A cauldron
        that fills becomes "minecraft:water_cauldron" but keeps its name."""
        self._look()
        return self._block

    def _look(self):
        """Takes the device's types and block as they are now. While no device has its
        name, they stay as they were."""
        now = host.call("devices.get", self._name)
        if now is not None:
            self._types = tuple(now[0])
            self._block = now[1]

    @property
    def methods(self):
        """The names of the methods this device has."""
        return type(self)._methods

    def __repr__(self):
        return type(self).__name__ + "(" + repr(self._name) + ")"

    def _call(self, method, *args, timeout=None, convert=None):
        """Calls a method of the device in Minecraft, or adds it to the batch being
        collected. convert, if given, turns its result into what the program sees."""
        if _batch is not None:
            return _batch._add([method, self._name] + [a for a in args], convert)
        result = host.call("device.call", self._name, timeout, method, *args)
        return result if convert is None else convert(result)


class Item:
    """A stack of items in a slot."""

    def __init__(self, raw, tags):
        self.id = raw[0]
        self.count = raw[1]
        self.name = raw[2]
        self.durability = raw[3]
        self.max_durability = raw[4]
        self.max_count = raw[5]
        self.enchantments = raw[6]
        self.tags = set(tags)
        more = len(raw) > 7
        self.effects = [Effect(e[0], e[1], e[2]) for e in raw[7]] if more else []
        self.food = None if not more or raw[8] is None else Food(raw[8][0], raw[8][1])
        self.burn_time = raw[9] if more else None
        self.compost_chance = raw[10] if more else None
        self.lore = raw[11] if more else []
        self.title = raw[12] if more else None
        self.author = raw[13] if more else None

    def __repr__(self):
        return "Item(" + repr(self.id) + ", " + str(self.count) + ")"


def _item(raw):
    """An Item from a reply's [describe, tags], or None for an empty slot."""
    return None if raw is None else Item(raw[0], raw[1])


class Effect:
    """An effect a potion, tipped arrow or suspicious stew gives. It has an ID, a level from
    1, and how many seconds it lasts (None for ever)."""

    def __init__(self, id, level, seconds):
        self.id = id
        self.level = level
        self.seconds = seconds

    def __repr__(self):
        return "Effect(" + repr(self.id) + ", " + str(self.level) + ")"


class Food:
    """What eating an item gives, in hunger points (nutrition) and saturation."""

    def __init__(self, nutrition, saturation):
        self.nutrition = nutrition
        self.saturation = saturation

    def __repr__(self):
        return "Food(" + str(self.nutrition) + ", " + str(self.saturation) + ")"


class MapImage:
    """A filled map's picture. rgb is 128 x 128 pixels of RGB bytes, row by row, ready for
    screen.blit(x, y, 128, 128, image.rgb)."""

    def __init__(self, raw):
        self.id = raw[0]
        self.scale = raw[1]
        self.locked = raw[2]
        self.rgb = raw[3]

    def __repr__(self):
        return "MapImage(" + str(self.id) + ")"


def _matcher(match):
    """A test for items, which is an item ID, a "#tag", or a function taking an Item."""
    if isinstance(match, str):
        if match.startswith("#"):
            tag = match[1:]
            return lambda item: tag in item.tags
        return lambda item: item.id == match
    if callable(match):
        return match
    raise TypeError("match an item ID, a \"#tag\", or a function that takes an Item")


def _target(to):
    """The device name and slot view of a move's target."""
    if isinstance(to, Inventory):
        return to._name, to._view
    raise TypeError("move() needs an inventory to move to, such as a device or a slot view")


class Inventory(Device):
    """A block that holds items, seen through the face its connector touches.

    len(inv) is its number of slots, inv[slot] the Item in a slot or None, and
    "minecraft:coal" in inv says whether it holds any. Slots count from 0, and negative
    ones count from the end."""
    _type = "inventory"
    _methods = ("count", "find", "items", "map", "move", "pages", "sort")

    def __init__(self, name, types, block):
        super().__init__(name, types, block)
        self._view = None

    def __len__(self):
        _unbatched("len()")
        return self._call("inventory.size", self._view)

    def __getitem__(self, slot):
        if not isinstance(slot, int):
            raise TypeError("slots are ints")
        return self._call("inventory.get", self._view, slot, convert=_item)

    def __contains__(self, match):
        _unbatched("'in'")
        return self.find(match) is not None

    def items(self, timeout=None):
        """Yields (slot, item) for every slot that holds something."""
        _unbatched("items()")
        start = 0
        while True:
            size, slots, tags = self._call("inventory.list", self._view, start, _PAGE, timeout=timeout)
            for slot, raw in slots:
                yield slot, Item(raw, tags[raw[0]])
            start += _PAGE
            if start >= size:
                return

    def find(self, match, timeout=None):
        """The first slot holding a matching item, or None. match is an item ID, a
        "#tag", or a function that takes an Item and returns a bool."""
        if isinstance(match, str):
            return self._call("inventory.find", self._view, match, timeout=timeout)
        _unbatched("find() with a function")
        test = _matcher(match)
        for slot, item in self.items(timeout=timeout):
            if test(item):
                return slot
        return None

    def count(self, match, timeout=None):
        """How many matching items the inventory holds, in all its slots."""
        if isinstance(match, str):
            return self._call("inventory.count", self._view, match, timeout=timeout)
        _unbatched("count() with a function")
        test = _matcher(match)
        total = 0
        for slot, item in self.items(timeout=timeout):
            if test(item):
                total += item.count
        return total

    def move(self, slot, to, count=None, to_slot=None, timeout=None):
        """Moves up to count items (all of them if None) from slot to another inventory
        on the network, or a slot view such as furnace.fuel, into to_slot or wherever
        they fit. Returns how many moved."""
        name, view = _target(to)
        return self._call("inventory.move", self._view, slot, name, view, count, to_slot, timeout=timeout)

    def sort(self, timeout=None):
        """Merges stacks of the same item and puts them in order of ID, then name, with
        empty slots last. Slots whose items can't be taken out stay as they are."""
        self._call("inventory.sort", self._view, timeout=timeout)

    def pages(self, slot, timeout=None):
        """The pages of the book and quill or written book in slot, as a list of str."""
        return self._call("inventory.pages", self._view, slot, timeout=timeout)

    def map(self, slot, timeout=None):
        """The picture of the filled map in slot, as a MapImage."""
        return self._call("inventory.map", self._view, slot, timeout=timeout, convert=MapImage)


class SlotView(Inventory):
    """Some of a device's slots, by role, such as a furnace's fuel slot. It has the whole
    inventory API, and can be the target of move()."""

    def __init__(self, device, view):
        super().__init__(device._name, device._types, device._block)
        self._view = view

    def __repr__(self):
        return "SlotView(" + repr(self._name) + ", " + repr(self._view) + ")"


class Furnace(Inventory):
    """A furnace, blast furnace or smoker. Its slot views reach their slot whichever face
    its connector is on, and each still accepts only what the furnace allows there."""
    _type = "furnace"

    @property
    def progress(self):
        """How far the item being cooked is, from 0.0 to 1.0."""
        return self._call("furnace.progress")

    @property
    def fuel_time(self):
        """Seconds of burning left from the fuel already used."""
        return self._call("furnace.fuel_time")

    @property
    def burning(self):
        return self._call("furnace.burning")

    @property
    def input(self):
        """The slot holding what is cooked."""
        return SlotView(self, "input")

    @property
    def fuel(self):
        return SlotView(self, "fuel")

    @property
    def output(self):
        return SlotView(self, "output")


def _read(method):
    """A property that asks the device, with its method's name."""
    def get(self):
        return self._call(method)
    return property(get)


def _write(method, setter):
    """A property that asks the device, and that assigning to changes."""
    def get(self):
        return self._call(method)

    def put(self, value):
        self._call(setter, value)
    return property(get, put)


def _payment(inventory, slot):
    """An inventory and slot that pays for something, as (device name, slot view, slot)."""
    if not isinstance(inventory, Inventory):
        raise TypeError("pay with an inventory on the network and a slot in it")
    return inventory._name, inventory._view, slot


class Fluid:
    """What a tank holds, as the fluid's ID and how many millibuckets it holds and can hold
    (a bucket is 1000)."""

    def __init__(self, raw):
        self.id = raw[0]
        self.amount = raw[1]
        self.capacity = raw[2]

    def __repr__(self):
        return "Fluid(" + repr(self.id) + ", " + str(self.amount) + ")"


class FluidTank(Device):
    """A block that holds fluids, such as a cauldron. len(tank) is its number of tanks,
    and tank[i] the Fluid in one, or None if it is empty."""
    _type = "fluid_tank"
    _methods = ("move",)

    def __len__(self):
        _unbatched("len()")
        return self._call("fluid_tank.size")

    def __getitem__(self, i):
        if not isinstance(i, int):
            raise TypeError("tanks are ints")
        return self._call("fluid_tank.get", i, convert=lambda raw: None if raw is None else Fluid(raw))

    def move(self, to, amount=None, fluid=None, timeout=None):
        """Moves up to amount millibuckets (all of it if None) of a fluid ID (any if None)
        to another tank on the network. Returns how much moved."""
        if not isinstance(to, FluidTank):
            raise TypeError("move() needs a tank to move to")
        return self._call("fluid_tank.move", to._name, amount, fluid, timeout=timeout)


class EnergyStorage(Device):
    """A block that stores energy, such as a modded battery or machine, read through the
    loader's energy API. Numbers are in that API's own unit, FE on NeoForge."""
    _type = "energy_storage"
    # The energy it holds now.
    energy = _read("energy_storage.energy")
    # The most it can hold.
    capacity = _read("energy_storage.capacity")
    # Whether it takes in energy at all, as a battery or a machine does.
    can_insert = _read("energy_storage.can_insert")
    # Whether it gives out energy at all, as a battery or a generator does.
    can_extract = _read("energy_storage.can_extract")


class BrewingStand(Inventory):
    """A brewing stand. Its slot views are bottles (three slots), ingredient and fuel (blaze
    powder), and they reach their slots whichever face its connector is on."""
    _type = "brewing_stand"
    # How far the brew is, from 0.0 to 1.0.
    progress = _read("brewing_stand.progress")
    # Brews left from blaze powder already used, 0 to 20.
    fuel_left = _read("brewing_stand.fuel_left")

    @property
    def bottles(self):
        return SlotView(self, "bottles")

    @property
    def ingredient(self):
        return SlotView(self, "ingredient")

    @property
    def fuel(self):
        return SlotView(self, "fuel")


class NoteBlock(Device):
    """A note block."""
    _type = "note_block"
    _methods = ("play",)
    # Its instrument, such as "harp" or "bass".
    instrument = _read("note_block.instrument")
    # Its note, 0 to 24. Assign to retune it.
    note = _write("note_block.note", "note_block.set_note")

    def play(self, timeout=None):
        """Plays it as a player hitting it would. Returns whether it sounded. It needs air
        above, unless a head on it chooses the sound."""
        return self._call("note_block.play", timeout=timeout)


class Jukebox(Inventory):
    """A jukebox. Its one slot holds the disc. Moving a disc in starts the music, and
    moving it out stops it."""
    _type = "jukebox"
    # The song's name as players see it, or None.
    song = _read("jukebox.song")
    # The song's length in seconds, or None.
    length = _read("jukebox.length")
    # Seconds since the song started (0.0 when not playing).
    elapsed = _read("jukebox.elapsed")
    # Whether it is playing.
    playing = _read("jukebox.playing")


class Disc:
    """A data or ROM disc, as drive.disc gives it. Its files are at path, such as
    "/discs/drive_0", while it stays in the drive. capacity, used and free are in bytes,
    as the computer sees them now."""

    def __init__(self, drive, raw):
        self._drive = drive
        self.id = raw[0]
        self._label = raw[1]
        self.path = "/discs/" + drive._name

    @property
    def label(self):
        """The disc's label, or None. Assign a str of at most 32 characters, or None, to
        change it. A ROM disc's label can't be changed."""
        return self._label

    @label.setter
    def label(self, label):
        if label is not None and not isinstance(label, str):
            raise TypeError("a label is a str or None")
        self._drive._call("drive.set_label", self.id, label, convert=self._labelled)

    def _labelled(self, label):
        self._label = label
        return label

    def _usage(self):
        return host.call("fs.usage", self.path)

    @property
    def capacity(self):
        return self._usage()[1]

    @property
    def used(self):
        return self._usage()[0]

    @property
    def free(self):
        used, capacity = self._usage()
        return max(0, capacity - used)

    @property
    def read_only(self):
        """Whether programs can only read it, as a ROM disc, or a data disc holding more
        than its capacity after the server's config changed."""
        if self.id is None:
            return True
        used, capacity = self._usage()
        return used > capacity

    def __repr__(self):
        return "Disc(" + repr(self.id) + ")"


class Drive(Inventory):
    """A disc drive. Its one slot holds a data disc, a ROM disc, or a music disc to burn.
    The files of the disc in it are at disc.path, such as "/discs/drive_0", and the events
    disc_inserted and disc_removed say when a disc goes in or comes out."""
    _type = "drive"
    _methods = Inventory._methods + ("burn", "eject")

    @property
    def item(self):
        """The Item in the drive, or None."""
        return self[0]

    @property
    def disc(self):
        """A Disc when the drive holds a data or ROM disc, else None."""
        return self._call("drive.disc", convert=lambda raw: None if raw is None else Disc(self, raw))

    def burn(self):
        """Turns the music disc in the drive into a blank data disc, and returns once it is
        done, after the server's disc.burn_time (5 seconds unless changed). Raises
        DeviceError if the drive is empty or holds a data disc, or if the disc is taken out
        before it is done."""
        _unbatched("burn()")
        number, left = self._call("drive.burn")
        while left > 0:
            time.sleep(min(left, 0.25))
            left = self._call("drive.burn_left", number)

    def eject(self):
        """Drops the item in the drive out of its front. Does nothing when it is empty."""
        self._call("drive.eject")


class Monitor(Device):
    """A monitor wall, a screen to draw on. It has the screen module's drawing methods,
    with the same names and arguments, so code can draw on either. Every computer on its
    network draws on the same picture, which stays after programs stop. When the wall
    changes shape its picture clears, and the event monitor_resized says so. A player
    right-clicking it sends monitor_touched, with the pixel touched."""
    _type = "monitor"
    _methods = ("clear", "clear_text", "pixel", "get_pixel", "rect", "blit", "text", "measure", "set_text_color",
                "set_text_scale", "scroll")

    def _size(self):
        return host.call("monitor.size", self._name)

    @property
    def width(self):
        """The wall's width in pixels."""
        return self._size()[0]

    @property
    def height(self):
        """The wall's height in pixels."""
        return self._size()[1]

    @property
    def size(self):
        """The wall's size in blocks, such as (3, 2)."""
        size = self._size()
        return (size[2], size[3])

    @property
    def viewers(self):
        """How many players are looking at the wall now. Nothing drawn is sent while
        nobody looks, so a program can draw less then."""
        return host.call("monitor.viewers", self._name)

    def clear(self, color=0x000000):
        host.call("monitor.clear", self._name, color)

    def clear_text(self):
        """Removes all text, leaving the pixels."""
        host.call("monitor.clear_text", self._name)

    def pixel(self, x, y, color):
        host.call("monitor.pixel", self._name, x, y, color)

    def get_pixel(self, x, y):
        return host.call("monitor.get_pixel", self._name, x, y)

    def rect(self, x, y, w, h, color):
        host.call("monitor.rect", self._name, x, y, w, h, color)

    def blit(self, x, y, w, h, data):
        host.call("monitor.blit", self._name, x, y, w, h, data)

    def text(self, x, y, text):
        return host.call("monitor.text", self._name, x, y, text)

    def measure(self, text):
        return host.call("monitor.measure", self._name, text)

    def set_text_color(self, color):
        host.call("monitor.set_text_color", self._name, color)

    def set_text_scale(self, height):
        host.call("monitor.set_text_scale", self._name, height)

    def scroll(self, dy):
        host.call("monitor.scroll", self._name, dy)


class SignSide:
    """One side of a sign, with its four lines, their colour, and whether they glow."""

    def __init__(self, sign, front):
        self._sign = sign
        self._front = front

    @property
    def name(self):
        return "front" if self._front else "back"

    def _text(self, part):
        return self._sign._call("sign.text", self._front, convert=lambda text: text[part])

    @property
    def lines(self):
        """The four lines, as a list of str. Assign a list of up to four to change them,
        unless the sign is waxed."""
        return self._text(0)

    @lines.setter
    def lines(self, lines):
        self._sign._call("sign.set_lines", self._front, [str(line) for line in lines])

    @property
    def color(self):
        """The dye colour of the text, such as "black"."""
        return self._text(1)

    @property
    def glowing(self):
        return self._text(2)

    def use(self, inventory, slot, timeout=None):
        """Uses one item from a slot of an inventory on the network on this side, as a
        player would. A dye colours the text, a glow ink sac makes it glow, and an ink sac
        stops it glowing. Returns whether it changed anything (the item is only used then)."""
        name, view, slot = _payment(inventory, slot)
        return self._sign._call("sign.use", self._front, name, view, slot, timeout=timeout)

    def __repr__(self):
        return "SignSide(" + repr(self._sign.name) + ", " + repr(self.name) + ")"


class Sign(Device):
    """A sign or hanging sign. Waxed signs can't be changed."""
    _type = "sign"
    # Whether it is waxed.
    waxed = _read("sign.waxed")

    @property
    def front(self):
        return SignSide(self, True)

    @property
    def back(self):
        return SignSide(self, False)


class Lectern(Device):
    """A lectern. Pages count from 0."""
    _type = "lectern"
    _methods = ("text",)
    # Whether it holds a book.
    has_book = _read("lectern.has_book")
    # How many pages its book has.
    pages = _read("lectern.pages")
    # The open page. Assign to turn to another, with the redstone pulse a player's turn gives.
    page = _write("lectern.page", "lectern.set_page")

    def text(self, page=None, timeout=None):
        """A page's text, or the open page's if page is None."""
        return self._call("lectern.text", page, timeout=timeout)


class Beacon(Device):
    """A beacon."""
    _type = "beacon"
    _methods = ("set_effects",)
    # Its pyramid's tiers, 0 to 4.
    level = _read("beacon.level")
    # Whether its beam is showing.
    active = _read("beacon.active")
    # The primary effect's ID, such as "minecraft:speed", or None.
    primary = _read("beacon.primary")
    # The secondary effect's ID, or None.
    secondary = _read("beacon.secondary")

    def set_effects(self, primary, secondary=None, pay=None, timeout=None):
        """Chooses its effects, as its screen does. pay=(inventory, slot) names a slot of an
        inventory on the network holding an iron, gold or netherite ingot, an emerald or a
        diamond, of which one is used. An effect its pyramid doesn't allow raises ValueError."""
        if pay is None:
            raise TypeError("set_effects() needs pay=(inventory, slot)")
        name, view, slot = _payment(pay[0], pay[1])
        self._call("beacon.set_effects", primary, secondary, name, view, slot, timeout=timeout)


class Crafter(Inventory):
    """A crafter."""
    _type = "crafter"
    _methods = Inventory._methods + ("craft", "lock", "unlock")

    @property
    def locked(self):
        """The numbers of its locked slots, as a set."""
        return self._call("crafter.locked", convert=set)

    @property
    def result(self):
        """The Item it would craft now, or None."""
        return self._call("crafter.result", convert=_item)

    def lock(self, slot, timeout=None):
        """Locks an empty slot, as clicking it in the crafter's screen does."""
        self._call("crafter.lock", slot, timeout=timeout)

    def unlock(self, slot, timeout=None):
        self._call("crafter.unlock", slot, timeout=timeout)

    def craft(self, timeout=None):
        """Crafts once, as a redstone pulse would."""
        self._call("crafter.craft", timeout=timeout)


class Dispenser(Inventory):
    """A dispenser or dropper."""
    _type = "dispenser"
    _methods = Inventory._methods + ("fire",)

    def fire(self, timeout=None):
        """Does what a redstone pulse would. A dispenser dispenses, and a dropper drops."""
        self._call("dispenser.fire", timeout=timeout)


class Hopper(Inventory):
    """A hopper."""
    _type = "hopper"
    # False while a redstone signal locks it.
    enabled = _read("hopper.enabled")


class Composter(Inventory):
    """A composter. Compostables go in through a connector on top, and bone meal comes out
    through one underneath, as with hoppers."""
    _type = "composter"
    # Its level, 0 to 8. At 8 bone meal is ready.
    level = _read("composter.level")


class Cauldron(FluidTank):
    """A cauldron, empty or filled. Unless it holds powder snow it is also a tank, so water
    and lava move in and out as with any other. It stays the same device, with the same
    name, as it fills and empties."""
    _type = "cauldron"
    # "water", "lava", "powder_snow", or None.
    contents = _read("cauldron.contents")
    # How full it is, 0 to 3.
    level = _read("cauldron.level")


class Beehive(Device):
    """A beehive or bee nest."""
    _type = "beehive"
    # Its honey level, 0 to 5.
    honey = _read("beehive.honey")
    # How many bees are inside, 0 to 3.
    bees = _read("beehive.bees")
    # Whether a campfire below is calming the bees.
    smoked = _read("beehive.smoked")


class Campfire(Inventory):
    """A campfire or soul campfire. Food goes into its four spots by moving it there (only
    what a campfire cooks, one per spot). Cooked food drops out as usual, so nothing can be
    taken out."""
    _type = "campfire"
    # Whether it is lit.
    lit = _read("campfire.lit")
    # Whether its smoke rises high, from a hay bale below.
    signal = _read("campfire.signal")
    # How far each spot's food is, 0.0 to 1.0, or None for an empty spot.
    progress = _read("campfire.progress")


class SculkSensor(Device):
    """A sculk sensor or calibrated sculk sensor."""
    _type = "sculk_sensor"
    # "inactive", "active" or "cooldown".
    phase = _read("sculk_sensor.phase")
    # The frequency of the last vibration, 1 to 15, or 0.
    frequency = _read("sculk_sensor.frequency")
    # A calibrated sensor's frequency, from the signal at its back (0 for all), or None for a plain
    # sensor.
    calibration = _read("sculk_sensor.calibration")


class DaylightDetector(Device):
    """A daylight detector, which also tells the world as seen from where it stands."""
    _type = "daylight_detector"
    # The light level where it stands, 0 to 15.
    light = _read("daylight_detector.light")
    # Light from the sky there, 0 to 15.
    sky_light = _read("daylight_detector.sky_light")
    # Light from blocks there, 0 to 15.
    block_light = _read("daylight_detector.block_light")
    # The signal it puts out, 0 to 15.
    output = _read("daylight_detector.output")
    # Whether it is inverted. Assign to switch it, as a player's click does.
    inverted = _write("daylight_detector.inverted", "daylight_detector.set_inverted")
    # The time of day in ticks, 0 to 23999. 0 is sunrise and 6000 is noon.
    time = _read("daylight_detector.time")
    # Days since the world began.
    day = _read("daylight_detector.day")
    # Whether it is raining.
    raining = _read("daylight_detector.raining")
    # Whether it is thundering.
    thundering = _read("daylight_detector.thundering")
    # The moon's phase, 0 to 7, where 0 is full.
    moon = _read("daylight_detector.moon")
    # The ID of the biome it is in.
    biome = _read("daylight_detector.biome")
    # The ID of the dimension it is in.
    dimension = _read("daylight_detector.dimension")


class Bell(Device):
    """A bell."""
    _type = "bell"
    _methods = ("ring",)
    # Whether its ringing found raiders nearby, who now glow.
    resonating = _read("bell.resonating")

    def ring(self, timeout=None):
        """Rings it as a player would. Returns whether it rang."""
        return self._call("bell.ring", timeout=timeout)


class ChiseledBookshelf(Inventory):
    """A chiseled bookshelf."""
    _type = "chiseled_bookshelf"
    # The slot last put into or taken from, or None.
    last_slot = _read("chiseled_bookshelf.last_slot")


class Spawner(Device):
    """A monster spawner."""
    _type = "spawner"
    # The ID of what it spawns, or None.
    entity = _read("spawner.entity")
    # Seconds to its next try.
    delay = _read("spawner.delay")
    # Mobs it spawns per try.
    count = _read("spawner.count")
    # How far away it spawns them, in blocks.
    range = _read("spawner.range")
    # How near a player must be for it to spawn.
    player_range = _read("spawner.player_range")


class TrialSpawner(Device):
    """A trial spawner."""
    _type = "trial_spawner"
    # "inactive", "waiting_for_players", "active", "waiting_for_reward_ejection", "ejecting_reward"
    # or "cooldown".
    state = _read("trial_spawner.state")
    # Whether it is ominous.
    ominous = _read("trial_spawner.ominous")
    # How many players it has detected.
    players = _read("trial_spawner.players")


class Vault(Device):
    """A vault."""
    _type = "vault"
    # "inactive", "active", "unlocking" or "ejecting".
    state = _read("vault.state")
    # Whether it is ominous.
    ominous = _read("vault.ominous")


class Conduit(Device):
    """A conduit."""
    _type = "conduit"
    # Whether it is active.
    active = _read("conduit.active")
    # How many blocks its prismarine frame has.
    frame = _read("conduit.frame")
    # Whether it is attacking a mob.
    hunting = _read("conduit.hunting")


class EnchantingTable(Device):
    """An enchanting table."""
    _type = "enchanting_table"
    # How many bookshelves count toward its power, 0 to 15.
    bookshelves = _read("enchanting_table.bookshelves")


class DecoratedPot(Inventory):
    """A decorated pot."""
    _type = "decorated_pot"
    # A dict of "back", "left", "right" and "front" to item IDs. Plain sides are bricks.
    sherds = _read("decorated_pot.sherds")


class RespawnAnchor(Device):
    """A respawn anchor."""
    _type = "respawn_anchor"
    # Its charges, 0 to 4.
    charges = _read("respawn_anchor.charges")


class EndPortalFrame(Device):
    """An end portal frame."""
    _type = "end_portal_frame"
    # Whether it holds an eye of ender.
    eye = _read("end_portal_frame.eye")


class LightningRod(Device):
    """A lightning rod. The "lightning" event comes when lightning strikes it."""
    _type = "lightning_rod"
    # Whether it was struck a moment ago, while its signal is on.
    powered = _read("lightning_rod.powered")


class CopperBlock(Device):
    """A copper block that ages, waxed or not. It stays the same device, with the same
    name, as it ages or is waxed."""
    _type = "copper"
    # "unaffected", "exposed", "weathered" or "oxidized".
    oxidation = _read("copper.oxidation")
    # Whether it is waxed.
    waxed = _read("copper.waxed")


class CopperBulb(CopperBlock):
    """A copper bulb."""
    _type = "copper_bulb"
    # Whether it is lit.
    lit = _read("copper_bulb.lit")
    # Whether a redstone signal reaches it.
    powered = _read("copper_bulb.powered")


class Cake(Device):
    """A cake, or a cake with a candle. It stays the same device, with the same name, when
    it takes a candle."""
    _type = "cake"
    # Slices left, 1 to 7.
    slices = _read("cake.slices")
    # The candle's item ID, or None.
    candle = _read("cake.candle")
    # Whether its candle is lit.
    lit = _read("cake.lit")


class DetectorRail(Device):
    """A detector rail."""
    _type = "detector_rail"
    # The ID of the minecart on it, such as "minecraft:chest_minecart", or None.
    cart = _read("detector_rail.cart")
    # How full that cart's inventory is, 0 to 15, as a comparator reads it.
    fill = _read("detector_rail.fill")


class ItemFrame(Inventory):
    """An item frame or glow item frame. It is an entity, not a block. A connector facing
    the space it hangs in attaches it, and its block is its entity ID. Its one slot holds
    the item, and items go in and out by moving them."""
    _type = "item_frame"
    # How far the item is turned, 0 to 7. Assign to turn it, as a player's clicks do.
    rotation = _write("item_frame.rotation", "item_frame.set_rotation")


class RedstoneInterface(Device):
    """A Redstone Interface, for redstone on six sides away from the computer. Its sides are
    relative to the way it faces, and work like the computer's (see redstone)."""
    _type = "redstone_interface"

    @property
    def front(self):
        return redstone.Side("front", self)

    @property
    def back(self):
        return redstone.Side("back", self)

    @property
    def left(self):
        return redstone.Side("left", self)

    @property
    def right(self):
        return redstone.Side("right", self)

    @property
    def top(self):
        return redstone.Side("top", self)

    @property
    def bottom(self):
        return redstone.Side("bottom", self)


# The names of the classes by device type. The most specific one a device has makes its
# handle. A class is looked up by name once a device of its type turns up, so a program
# only builds the classes of the devices it meets.
_classes = {"inventory": "Inventory", "fluid_tank": "FluidTank", "energy_storage": "EnergyStorage",
            "furnace": "Furnace", "redstone_interface": "RedstoneInterface", "brewing_stand": "BrewingStand",
            "note_block": "NoteBlock", "jukebox": "Jukebox", "sign": "Sign", "lectern": "Lectern",
            "beacon": "Beacon", "crafter": "Crafter", "dispenser": "Dispenser", "hopper": "Hopper",
            "composter": "Composter", "cauldron": "Cauldron", "beehive": "Beehive", "campfire": "Campfire",
            "sculk_sensor": "SculkSensor", "daylight_detector": "DaylightDetector", "bell": "Bell",
            "chiseled_bookshelf": "ChiseledBookshelf", "spawner": "Spawner", "trial_spawner": "TrialSpawner",
            "vault": "Vault", "conduit": "Conduit", "enchanting_table": "EnchantingTable",
            "decorated_pot": "DecoratedPot", "respawn_anchor": "RespawnAnchor",
            "end_portal_frame": "EndPortalFrame", "lightning_rod": "LightningRod", "copper": "CopperBlock",
            "copper_bulb": "CopperBulb", "cake": "Cake", "detector_rail": "DetectorRail",
            "item_frame": "ItemFrame", "drive": "Drive", "monitor": "Monitor"}


def _handle(name, types, block):
    import devices
    cls = Device
    for t in types:
        c = _classes.get(t)
        if c is not None:
            c = getattr(devices, c)
            if issubclass(c, cls):
                cls = c
    return cls(name, types, block)


def list():
    """Every device the computer can use, sorted by name."""
    return [_handle(name, types, block) for name, types, block in host.call("devices.list")]


def find(what):
    """The first matching device, in name order, like an inventory's find(). find("name")
    gives the device with that name, find(Class) the first of that type, such as
    find(Furnace), and find(function) the first one the function returns True for. When
    nothing matches it raises DeviceError. For every match, filter list() with a list
    comprehension."""
    if isinstance(what, str):
        info = host.call("devices.get", what)
        if info is not None:
            return _handle(what, info[0], info[1])
        # Surface the device-limit error when over limit without building handles.
        host.call("devices.list")
        missing = "no device named " + repr(what)
    # A class is callable too, so it is checked before functions.
    elif isinstance(what, type) and issubclass(what, Device):
        for name, types, block in host.call("devices.list"):
            if what._type is None or what._type in types:
                return _handle(name, types, block)
        missing = "no " + what.__name__ + " devices"
    elif callable(what):
        for name, types, block in host.call("devices.list"):
            device = _handle(name, types, block)
            if what(device):
                return device
        missing = "no devices match"
    else:
        raise TypeError(
            "find() takes a device's name, a device class such as Inventory, or a function that takes a device"
        )
    raise DeviceError(missing)


class Pending:
    """The result of a call made inside a batch, which exists once the batch has run.
    Reading value before then raises RuntimeError, and for a call that failed it raises
    that call's error."""

    def __init__(self, convert):
        self._convert = convert
        self._done = False
        self._value = None
        self._error = None

    @property
    def value(self):
        if self._error is not None:
            raise self._error
        if not self._done:
            raise RuntimeError("the batch hasn't run yet, as it runs when its with block ends")
        return self._value

    def _finish(self, result):
        self._value = result if self._convert is None else self._convert(result)
        self._done = True

    def _fail(self, error):
        self._error = error

    def __repr__(self):
        if self._error is not None:
            return "Pending(failed)"
        return "Pending(" + repr(self._value) + ")" if self._done else "Pending()"


class BatchError(Exception):
    """Calls in a batch failed. errors lists them as (index, error) pairs, where index
    counts the batch's calls from 0 in the order they were made."""

    def __init__(self, errors, total):
        index, first = errors[0]
        super().__init__(str(len(errors)) + " of " + str(total) + " calls in the batch failed, the first (call "
                         + str(index) + ") with " + type(first).__name__ + " (" + str(first) + ")")
        self.errors = errors


# Errors from Minecraft by name. Any other name is a DeviceError.
_ERRORS = {"AttributeError": AttributeError, "DeviceError": DeviceError, "IndexError": IndexError,
           "KeyError": KeyError, "PermissionError": PermissionError, "RuntimeError": RuntimeError,
           "TimeoutError": TimeoutError, "TypeError": TypeError, "ValueError": ValueError}


def batch(timeout=None, raise_errors=True, stop_on_error=False):
    """Collects the device calls made in a with block, and runs them together when it
    ends, in one tick, so no other computer's calls come between them. Each call gives a
    Pending, whose value exists once the block ends. Calls whose answer
    Python needs at once, len(), in, items(), and count() or find() given a function, raise
    RuntimeError inside a batch. A batch isn't undone when a call fails. When the block
    ends, BatchError lists every failure, unless raise_errors is False, and with
    stop_on_error the calls after the first failure don't run. timeout is the whole
    batch's, in seconds (at most 60), as each call's own timeout doesn't apply inside it.
    If the block raises an error, the calls collected so far are dropped and none run."""
    return _Batch(timeout, raise_errors, stop_on_error)


class _Batch:
    def __init__(self, timeout, raise_errors, stop_on_error):
        self._timeout = timeout
        self._raise_errors = raise_errors
        self._stop_on_error = stop_on_error
        self._calls = []
        self._pending = []

    def _add(self, call, convert):
        pending = Pending(convert)
        self._calls.append(call)
        self._pending.append(pending)
        return pending

    def __enter__(self):
        global _batch
        if _batch is not None:
            raise RuntimeError("batches can't be nested")
        _batch = self
        return self

    def __exit__(self, kind, error, trace):
        global _batch
        _batch = None
        if kind is not None:
            dropped = RuntimeError("the call didn't run, as its batch's with block raised an error")
            for pending in self._pending:
                pending._fail(dropped)
            return False
        if not self._calls:
            return False
        try:
            results = host.call("device.batch", self._timeout, self._stop_on_error, self._calls)
        except BaseException as e:
            for pending in self._pending:
                pending._fail(e)
            raise
        errors = []
        for i in range(len(self._pending)):
            pending = self._pending[i]
            if i < len(results):
                result = results[i]
                if result[0]:
                    pending._finish(result[1])
                    continue
                e = _ERRORS.get(result[1], DeviceError)(result[2])
            else:
                # Minecraft stops a batch after a failure: the last result's.
                if results:
                    e = DeviceError("the call didn't run, as the batch stopped when call "
                                    + str(len(results) - 1) + " failed")
                else:
                    e = DeviceError("the call didn't run, as the batch stopped early")
            pending._fail(e)
            errors.append((i, e))
        if errors and self._raise_errors:
            raise BatchError(errors, len(self._calls))
        return False
