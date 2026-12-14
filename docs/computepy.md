# ComputePy

ComputePy is the language Compute programs are written in. It is a subset of Python 3:
programs that stay inside the subset behave as they would in CPython, and anything outside
it is rejected with an error that says so.

The compiler and interpreter live in `rust/compute-lang`. To try it outside Minecraft:

```sh
cd rust
cargo run -p compute-lang --bin computepy -- path/to/program.py
cargo run -p compute-lang --bin computepy -- --stats --memory 1048576 program.py
```

## What's supported

- **Statements:** assignment (including tuple unpacking with `*rest`, chained and augmented
  assignment), `if`/`elif`/`else`, `while` and `for` with `else`, `break`, `continue`,
  `pass`, `return`, `del`, `assert`, `global`, `nonlocal`, `try`/`except`/`else`/`finally`,
  `raise ... from ...`, `with` (several items), `import` and `from ... import`.
- **Functions:** default, keyword-only, `*args` and `**kwargs` parameters, closures,
  lambdas, decorators, generators (`yield`, `yield from`, `send`), and recursion up to 400
  calls deep.
- **Classes:** single inheritance, `super()`, properties (with setters), `@staticmethod`,
  `@classmethod`, and special methods: arithmetic (including reflected and in-place),
  comparisons, `__len__`, `__bool__`, `__iter__`, `__next__`, `__getitem__`,
  `__setitem__`, `__delitem__`, `__contains__`, `__call__`, `__enter__`/`__exit__`,
  `__str__`, `__repr__`, `__format__`, `__getattr__`.
- **Expressions:** the full operator set (except `@`), chained comparisons, conditional
  expressions, `:=`, slices, list/dict/set comprehensions and generator expressions,
  f-strings (conversions, nested format specs, `{x=}`), `%` formatting and `str.format`.
- **Types:** `int`, `float`, `bool`, `str`, `bytes`, `list`, `tuple`, `dict` (insertion
  ordered), `set`, `range`, `slice`, `None`, and the standard exception hierarchy.
- **Builtins:** `print`, `len`, `range`, `enumerate`, `zip`, `map`, `filter`, `sorted`,
  `reversed`, `min`, `max`, `sum`, `any`, `all`, `abs`, `round`, `divmod`, `pow`, `isinstance`,
  `issubclass`, `type`, `iter`, `next`, `repr`, `format`, `hash`, `id`, `ord`, `chr`, `hex`,
  `oct`, `bin`, `getattr`, `setattr`, `hasattr`, `delattr`, `callable`, `object`, and the type
  constructors.
- **Modules:** `math`, `computer` (memory use and limit), `traceback`, and modules from the
  computer's files, plus the computer modules below (`screen`, `events`, `fs`, `time`,
  `devices`).

## Differences from Python

| Rule | Why |
|---|---|
| A class has a fixed set of attributes: those assigned as `self.name = ...` in its methods, or declared as `name: type` in its body. Assigning any other attribute raises `AttributeError`. | Instances have a fixed layout with no per-object header or `__dict__`. |
| `int` is 64-bit. Results outside the 64-bit range raise `OverflowError`. | Integers stay small and fast. |
| Classes can't define `__hash__`. Instances hash by identity; a class with `__eq__` is unhashable. | Dict operations never need to run Python code. |
| One base class at most, and it can't be a built-in type other than `object` or an exception class. | Fixed instance layouts. |
| No `async`/`await`. Calls to Minecraft look like normal calls and simply wait. | The VM pauses the program for you. |
| No `eval`, `exec`, metaclasses, `match`, `from ... import *`, relative imports, complex numbers, the `@` operator, or `except*`. | Kept out of the subset. |
| A top-level `def` or `class` runs the first time its name is used, not at import. Its default values, decorators, base class and class body run then and see the module as it is then, and an error in them shows up at that use. If it fails, the next use tries again. Everything else at the top level runs at import, in order, as in Python. This holds for every module and for the program being run. | A program only spends memory on the functions and classes it uses, so importing a large module such as `devices` costs about 50 KB. |
| No CPython standard library. | Compute provides its own modules. |
| `generator.close()` doesn't run the generator's `finally` blocks. | Not yet implemented. |
| Dotted imports (`import a.b`) treat `a` as a namespace for `a/b.py`; `a.py` is not loaded. | Simple file-based modules. |

## Limits

- Each computer has a memory cap, set by its memory (1, 2 or 4 MiB). Running out raises
  `MemoryError`, which programs can catch.
- The ROM's code is shared by every computer and doesn't count against the cap. What a
  computer builds from it does.
- Programs are paused and resumed regularly so that no computer can starve others; this is
  invisible to the program.
- Code can't nest without end. As in CPython, at most 200 brackets can be open at once,
  blocks can be indented at most 99 levels, and format specs nest at most two deep
  (`f"{x:{w:{n}}}"`). Expressions and blocks can also be at most about 1,000 levels deep,
  which limits chains such as `a + b + ...`, `a.b.c...` and `elif` to about 1,000 links.
  Code past a limit is a `SyntaxError`.

## Building a computer

Every computer is the same block, the **Computer**. Its specs come from three parts, put in
with a **Screwdriver**: using the Screwdriver on a computer that is off opens its parts
screen, with a slot for each part. A computer needs all three to turn on; without them its
screen says which are missing. The parts stay inside when the computer is broken.

A computer that has been placed has an ID, which goes with the item when it is broken.
Placing a computer with an ID takes it out of your hand even in creative mode, as in
survival, since that computer is now the block.

Using a computer turns it on and opens its screen. The power button at the right of the
bezel's chin turns it off, as `computer.shutdown()` does, and on again, and its symbol is
green while the computer runs. A computer that is off has a dark screen, except one that
stopped on an error, whose report stays on the screen.

| Part | Gives |
|---|---|
| Hard Drive | the computer's files, which live on the drive and go wherever it goes |
| Memory | the memory cap: 1, 2 or 4 MiB |
| Graphics Card | the screen: 128×72, 192×108, 256×144 or 320×180 pixels, as the card is upgraded |

A **Hard Drive Casing** is crafted from 4 iron ingots on the edges and 4 iron nuggets in the
corners, with the centre empty. A casing with 1 to 8 data discs anywhere in the crafting
grid makes a hard drive that holds what the discs held, and a drive with more discs holds
more, keeping its files. The discs are used up, with their files. A drive holds at most 32
MiB (a server setting). Recipes for memory, graphics cards and the Screwdriver come later;
for now they are in the creative tab.

## Example

[`examples/demo.py`](examples/demo.py) is a short wordless show of what a computer can
draw, made to be run in front of people rather than read. It loops until Q is pressed. It
needs 2 MiB of memory or more, and fits every graphics card.

## Computer modules

These talk to the computer the program runs on. Colours are `0xRRGGBB` integers, and
coordinates are screen pixels with (0, 0) at the top-left corner.

### `screen`

The screen is a pixel layer with text drawn over it by Minecraft's font. Later drawing wins
where they overlap; text has no background and changes only the area its glyphs cover.
`print()` writes at the console cursor and scrolls the text (not the pixels) when it reaches
the bottom;
`input()` reads a line typed by the user.

Players see the screen each time the program waits, such as in `time.sleep()`, `input()` or
while waiting for an event, so a frame drawn between two waits appears all at once. A
program that runs for a while without waiting has its screen shown about 30 times a second.

| Call | Does |
|---|---|
| `screen.width`, `screen.height` | the resolution in pixels |
| `screen.clear(color=0x000000)` | fills the screen with a colour and removes all text |
| `screen.clear_text()` | removes all text, leaving the pixels, and moves the console cursor to the top-left |
| `screen.pixel(x, y, color)` | sets one pixel |
| `screen.get_pixel(x, y)` | reads one pixel |
| `screen.rect(x, y, w, h, color)` | fills a rectangle |
| `screen.blit(x, y, w, h, data)` | copies `w × h` pixels of RGB `bytes` onto the screen |
| `screen.text(x, y, text)` | draws text with its top-left corner at `(x, y)` and returns its width |
| `screen.measure(text)` | the width `text` would take |
| `screen.set_text_color(color)` | colour of later text (white at boot) |
| `screen.set_text_scale(height)` | height in pixels of a line of later text (6 at boot) |
| `screen.set_cursor(x, y)` | moves the console cursor, so `print()` and `input()` continue at `(x, y)` |
| `screen.get_cursor()` | the console cursor's position as `(x, y)` |
| `screen.scroll(dy)` | moves the text up by `dy` pixels (down if negative), leaving the pixels where they are |

### `events`

```python
from events import events, on, run

for event in events():          # waits for each event in turn
    if event.name == "key":
        print(event.key)

@on("char")                     # or register handlers...
def typed(event):
    print(event.char, end="")

run()                           # ...and dispatch events to them forever
```

`poll()` returns the next event if one is waiting, or `None` straight away, for programs
that must keep running between events, such as games.

Every event has `.name`. The others depend on it: `key` (`.key`, `.repeat`), `key_up`
(`.key`), `char` (`.char`), `paste` (`.text`), `mouse_click` and `mouse_up` (`.button`,
`.x`, `.y`), `mouse_drag` (`.button`, `.x`, `.y`), `mouse_scroll` (`.direction`, `.x`,
`.y`), `device_added` and `device_removed` (`.device`, the device's handle; after
`device_removed` it still has its name, types and block, but calls on it fail). Key codes are
named in the `keys` module, such as `keys.ENTER`.

Redstone and devices send events of their own, each to every running computer on the
device's network:

| Event | Comes when | Has |
|---|---|---|
| `redstone` | a redstone input changes (see [`redstone`](#redstone)) | `.device` (a Redstone Interface, or `None` for the computer's own sides), `.side`, `.level` |
| `vibration` | a sculk sensor picks up a vibration | `.device`, `.frequency` |
| `jukebox_finished` | a jukebox's song ends | `.device` |
| `lightning` | lightning strikes a lightning rod | `.device` |
| `sign_edited` | a player changes a sign's text | `.device`, `.side` (`"front"` or `"back"`) |
| `page_turned` | a player turns a lectern's page | `.device`, `.page` |
| `book_changed` | a book goes into or out of a chiseled bookshelf | `.device`, `.slot` |
| `crafted` | a crafter crafts | `.device`, `.item` (the `Item` it made) |
| `inventory_changed` | an inventory's contents change | `.device`, at most once per device per tick |
| `disc_inserted` | an item goes into a disc drive | `.drive` (also as `.device`) |
| `disc_removed` | the item comes out of a disc drive | `.drive` (also as `.device`) |
| `monitor_touched` | a player right-clicks a monitor wall's screen | `.device`, `.x` and `.y` (the pixel touched), `.player` (the player's name) |
| `monitor_resized` | a monitor wall changes shape, and its picture clears | `.device` |

A program's own changes to a sign or a lectern's page don't send `sign_edited` or
`page_turned`, which are for players' edits. Several redstone changes on one side in one
tick give one event, with the last level. On a network with many inventories,
`inventory_changed` can come a few ticks after the change, as they are compared a share at
a time.

### `devices`

A computer reaches the blocks around it through cables. A connector on a cable attaches
the block it faces, and the computer itself joins through a connector too; every computer on
the network can use every device on it. Each device has a name on the network: its block's
ID and the lowest free number, such as `chest_0`, unless a player renamed it by
shift-right-clicking its connector.

Cauldrons, copper and cakes change block as they fill and empty, age or are waxed, or take
a candle, but stay the same device. They are named after their plain form, so a water
cauldron is `cauldron_0` too, and their handles keep working as they change. Their
attributes say what they are now, such as a cauldron's `contents` and `level`, and they
send no `device_removed` or `device_added` events.

```python
from devices import find, Inventory

storage = find("storage")              # by name
for slot, item in storage.items():
    if item.id == "minecraft:cobblestone":
        storage.move(slot, to=find("dump"))
```

| Call | Gives |
|---|---|
| `find("storage")` | the device with that name |
| `find(Furnace)` | the first device of that type, in name order |
| `find(function)` | the first device the function returns `True` for, such as `find(lambda d: d.block == "minecraft:chest")` |
| `list()` | every device, sorted by name |

`find()` gives one device, the first match, like an inventory's `find()`, and raises
`DeviceError` when nothing matches. For every match, filter `list()` with a list
comprehension:

```python
import devices

inventories = [d for d in devices.list() if isinstance(d, devices.Inventory)]
chests = [d for d in devices.list() if d.block == "minecraft:chest"]
```

The module exports a class for each
device type (`Inventory`, `Furnace`, `Beacon` and the rest below, and `Device` for any
device); handles are instances of them. A handle
has `.name`, `.types` (such as `("inventory",)`), `.methods`, and `.block`, the ID of the
block it is now (such as `"minecraft:chest"`), which stays the same when the device is renamed.
It refers to its device by name: while no device has that name, calls raise `DeviceError`,
and when one comes back (for example when its chunk loads again), the handle works again.

Device calls run in Minecraft, on the server thread, so each takes up to a tick to answer.
Methods take `timeout=` in seconds (10 by default, at most 60); reads such as `inv[3]` use
the default. A call that runs out of time raises `TimeoutError`, but what it did may still
have happened, so check before trying again. A computer can use 64 devices (a server
setting); with more on the network, `find()`, `list()` and
calls raise `DeviceError` saying so.

#### Inventories

Chests, barrels, hoppers, shulker boxes, furnaces and any modded block that holds items
are `Inventory` devices. An inventory is seen through the face its connector touches, so
the block's rules for that side apply: its slots are the ones that face offers, numbered
from 0.

| Call | Does |
|---|---|
| `len(inv)` | the number of slots |
| `inv[slot]` | the `Item` in a slot, or `None`; negative slots count from the end |
| `inv.items()` | yields `(slot, item)` for every slot that holds something |
| `inv.find(match)` | the first slot holding a matching item, or `None` |
| `inv.count(match)` | how many matching items it holds in all |
| `match in inv` | whether it holds a matching item |
| `inv.move(slot, to, count=None, to_slot=None)` | moves up to `count` items (all if `None`) to another inventory on the network, into `to_slot` or wherever they fit; returns how many moved |
| `inv.sort()` | merges stacks of the same item and orders them by ID, then name, with empty slots last |
| `inv.pages(slot)` | the pages of the book and quill or written book in a slot, as a list of str |
| `inv.map(slot)` | the picture of the filled map in a slot, as a `MapImage` |

A `match` is an item ID (`"minecraft:coal"`), a tag (`"#minecraft:logs"`), or a function
that takes an `Item` and returns a bool. An `Item` has `id`, `count`, `name` (as players
see it), `durability` (uses left, or `None` for items that don't wear), `max_durability`,
`max_count` (the most in one stack), `enchantments` (a dict of enchantment ID to level),
and `tags` (a set of tag IDs). A slot that doesn't exist raises `IndexError`.

An `Item` also has:

| Attribute | Is |
|---|---|
| `effects` | the effects a potion, tipped arrow or suspicious stew gives, as a list of `Effect`, each with `id`, `level` (from 1) and `seconds` (`None` for ever) |
| `food` | what eating it gives, as a `Food` with `nutrition` and `saturation`, or `None` |
| `burn_time` | seconds it burns as furnace fuel, or `None` |
| `compost_chance` | the chance it raises a composter's level, from 0.0 to 1.0, or `None` |
| `lore` | its lore lines, as a list of str |
| `title`, `author` | a written book's title and author, else `None` |

A `MapImage` has `id`, `scale`, `locked`, and `rgb`, 128 × 128 pixels of RGB `bytes`, row
by row, ready for `screen.blit(x, y, 128, 128, image.rgb)`.

#### Furnaces

Furnaces, blast furnaces and smokers are `Furnace` devices, which are also inventories.

| Attribute | Is |
|---|---|
| `furnace.progress` | how far the item being cooked is, from 0.0 to 1.0 |
| `furnace.fuel_time` | seconds of burning left from fuel already used |
| `furnace.burning` | whether it is burning |
| `furnace.input`, `furnace.fuel`, `furnace.output` | slot views: inventories of one slot each |

Slot views have the whole inventory API and can be the target of a move, as in
`chest.move(slot, to=furnace.fuel)`. They reach their slot whichever face the furnace's
connector is on; each still accepts only what the furnace allows there.

#### Fluid tanks

Anything that holds fluids the way the loader's fluid API sees them is a `FluidTank`
device, including modded tanks and every cauldron but a powder snow one. Amounts are in
millibuckets (a bucket is 1000); on Fabric, finer amounts are rounded down.

| Call | Does |
|---|---|
| `len(tank)` | the number of tanks it has |
| `tank[i]` | the `Fluid` in a tank, with `id`, `amount` and `capacity`, or `None` if it is empty |
| `tank.move(to, amount=None, fluid=None)` | moves up to `amount` (all if `None`) of a fluid ID (any if `None`) to another tank on the network; returns how much moved |

#### Energy storage

A block that stores energy, such as a modded battery, generator or machine, is an
`EnergyStorage` device, read through the loader's energy API. On Fabric that is Team Reborn
Energy's, which most energy mods use, when one of them is installed. Numbers are in that
API's own unit, FE on NeoForge.

| Attribute | Is |
|---|---|
| `cell.energy` | the energy it holds now |
| `cell.capacity` | the most it can hold |
| `cell.can_insert` | whether it takes in energy at all, as a battery or a machine does |
| `cell.can_extract` | whether it gives out energy at all, as a battery or a generator does |

#### Blocks

Only the blocks below are devices, each with its own class, beside the inventories and
tanks above; a connector facing any other block attaches nothing. Each class is exported by
`devices`, so `find(Beacon)` works, and those marked *inventory* have the whole inventory
API too.

A computer can do what a player or a redstone signal could make the block do, but can't
skip a cost or get past a protection. A beacon's payment, and the dye or ink sac a sign
takes, come from an inventory on the network, and a waxed sign can't be changed. Reading
is not limited. Attributes marked *assign* change the block when assigned, such as
`note.note = 12`.

| Class | Blocks | Attributes | Methods |
|---|---|---|---|
| `BrewingStand` (inventory) | brewing stand | `progress` (0.0 to 1.0), `fuel_left` (brews left from blaze powder already used, 0 to 20), and the slot views `bottles` (3 slots), `ingredient` and `fuel` | |
| `NoteBlock` | note block | `instrument` (`"harp"`, `"bass"`, ...), `note` (0 to 24, *assign* to retune it) | `play()` plays it as a player hitting it would, and returns whether it sounded (it needs air above, unless a head on it chooses the sound) |
| `Jukebox` (inventory, 1 slot) | jukebox | `song` (its name as players see it, or `None`), `length` and `elapsed` (seconds), `playing` | discs go in and out by moving them, which starts and stops the music |
| `Sign` | every sign and hanging sign | `waxed`, and `front` and `back`, each with `lines` (4 str, *assign* to change them unless the sign is waxed, at most 64 characters each), `color` (a dye name) and `glowing` | `sign.front.use(inv, slot)` uses one item from an inventory slot on that side, as a player would. A dye colours the text, a glow ink sac makes it glow and an ink sac stops it glowing. It returns whether it changed anything, and the item is used only then |
| `Lectern` | lectern | `has_book`, `pages` (how many), `page` (the open page from 0, *assign* to turn to another, with the same redstone pulse as a player's turn) | `text(page=None)` gives a page's text, the open page's by default |
| `Beacon` | beacon | `level` (its pyramid's tiers, 0 to 4), `active` (its beam is showing), `primary` and `secondary` (effect IDs such as `"minecraft:speed"`, or `None`) | `set_effects(primary, secondary=None, pay=(inv, slot))` chooses its effects as its screen does, using one iron, gold or netherite ingot, emerald or diamond from that slot. An effect its pyramid doesn't allow raises `ValueError` |
| `Crafter` (inventory, 9 slots) | crafter | `locked` (a set of slot numbers), `result` (the `Item` it would make now, or `None`) | `lock(slot)` and `unlock(slot)` lock and unlock an empty slot, as in its screen. `craft()` crafts once, as a redstone pulse would |
| `Dispenser` (inventory) | dispenser, dropper | | `fire()` does what a redstone pulse would. A dispenser dispenses, and a dropper drops |
| `Hopper` (inventory) | hopper | `enabled` (`False` while a redstone signal locks it) | |
| `Composter` (inventory) | composter | `level` (0 to 8, and at 8 bone meal is ready) | compostables go in through a connector on top, and bone meal comes out through one underneath, as with hoppers |
| `Cauldron` (also a `FluidTank`, unless it holds powder snow) | every cauldron | `contents` (`"water"`, `"lava"`, `"powder_snow"`, or `None`), `level` (0 to 3) | |
| `Beehive` | beehive, bee nest | `honey` (0 to 5), `bees` (0 to 3 inside), `smoked` (a campfire below is calming them) | |
| `Campfire` (inventory, 4 slots) | campfire, soul campfire | `lit`, `signal` (its smoke rises high, from a hay bale below), `progress` (how far each spot's food is, 0.0 to 1.0, or `None` for an empty spot) | food goes in by moving it there, only what a campfire cooks and one per spot. Cooked food drops out as usual, so nothing can be taken out |
| `SculkSensor` | sculk sensor, calibrated sculk sensor | `phase` (`"inactive"`, `"active"` or `"cooldown"`), `frequency` (of the last vibration, 1 to 15, or 0), `calibration` (for a calibrated sensor, the frequency it listens for from the signal at its back, 0 for all, else `None`) | |
| `DaylightDetector` | daylight detector | `light` (the light level where it stands), `sky_light`, `block_light`, `output` (its signal), `inverted` (*assign* to switch it, as a player's click does), and the world as seen from it. `time` is the time of day in ticks, 0 to 23999 (0 is sunrise and 6000 is noon), `day` the days since the world began, then `raining`, `thundering`, `moon` (its phase, 0 to 7, where 0 is full), `biome` and `dimension` (IDs) | |
| `Bell` | bell | `resonating` (its last ring found raiders nearby, who now glow) | `ring()` rings it as a player would, and returns whether it rang |
| `ChiseledBookshelf` (inventory, 6 slots) | chiseled bookshelf | `last_slot` (the slot last put into or taken from, or `None`) | |
| `Spawner` | monster spawner | `entity` (the ID of what it spawns, or `None`), `delay` (seconds to its next try), `count` (mobs per try), `range` (how far away it spawns them, in blocks), `player_range` (how near a player must be) | |
| `TrialSpawner` | trial spawner | `state` (`"inactive"`, `"waiting_for_players"`, `"active"`, `"waiting_for_reward_ejection"`, `"ejecting_reward"` or `"cooldown"`), `ominous`, `players` (how many it has detected) | |
| `Vault` | vault | `state` (`"inactive"`, `"active"`, `"unlocking"` or `"ejecting"`), `ominous` | |
| `Conduit` | conduit | `active`, `frame` (how many blocks its prismarine frame has), `hunting` (it is attacking a mob) | |
| `EnchantingTable` | enchanting table | `bookshelves` (how many count toward its power, 0 to 15) | |
| `DecoratedPot` (inventory, 1 slot) | decorated pot | `sherds` (a dict of `"back"`, `"left"`, `"right"` and `"front"` to item IDs, and plain sides are `"minecraft:brick"`) | |
| `RespawnAnchor` | respawn anchor | `charges` (0 to 4) | |
| `EndPortalFrame` | end portal frame | `eye` (it holds an eye of ender) | |
| `LightningRod` | lightning rod | `powered` (it was struck a moment ago, while its signal is on) | |
| `CopperBlock` | every copper block that ages, waxed or not | `oxidation` (`"unaffected"`, `"exposed"`, `"weathered"` or `"oxidized"`), `waxed` | |
| `CopperBulb` (also a `CopperBlock`) | copper bulbs | `lit`, `powered` (a redstone signal reaches it) | |
| `Cake` | cake, and cakes with a candle | `slices` (1 to 7 left), `candle` (the candle's item ID, or `None`), `lit` | |
| `DetectorRail` | detector rail | `cart` (the ID of the minecart on it, such as `"minecraft:chest_minecart"`, or `None`), `fill` (how full that cart's inventory is, 0 to 15, as a comparator reads it) | |
| `ItemFrame` (inventory, 1 slot) | item frame, glow item frame | `rotation` (0 to 7, *assign* to turn the item, as a player's clicks do) | items go in and out by moving them |
| `Drive` (inventory, 1 slot) | Compute's disc drive | `item`, `disc` | `burn()` and `eject()`, see [The disc drive](#the-disc-drive) |
| `Monitor` | Compute's monitor wall | `width`, `height`, `size`, `viewers` | the `screen` module's drawing calls, see [Monitors](#monitors) |

An item frame is an entity, not a block. A connector facing the space a frame hangs in
attaches it, and its `.block` is its entity ID, such as `"minecraft:glow_item_frame"`.

```python
from devices import find, Beacon, Lectern

beacon = find(Beacon)
if beacon.level == 4 and beacon.primary is None:
    beacon.set_effects("minecraft:haste", "minecraft:regeneration", pay=(find("vault_chest"), 0))

lectern = find(Lectern)
for page in range(lectern.pages):
    print(lectern.text(page))
```

#### Batches

Each device call waits for its own turn on the server thread, so a program making many in a
row waits for each. `batch()` collects the calls made in a `with` block and runs them all
when it ends, in one message and one tick, so no other computer's calls come between them
and they see one state of the world. In the smoke test, 100 reads took about 2 ms in a batch
against 350 to 500 ms one at a time.

```python
from devices import batch, find, Furnace

chest, furnace = find("chest_0"), find(Furnace)
with batch():
    coal = chest.count("minecraft:coal")      # a Pending, not yet a number
    chest.move(0, to=furnace.fuel, count=8)
    progress = furnace.progress
print(coal.value, progress.value)             # the results, once the block has ended
```

| Call | Does |
|---|---|
| `devices.batch(timeout=None, raise_errors=True, stop_on_error=False)` | collects the calls made in its `with` block and runs them together when it ends |
| `pending.value` | a batched call's result once the batch has run, or its error raised |

- **What batches:** every device method and attribute, assignments such as
  `note.note = 12`, the computer's redstone sides, and recipe lookups. Each gives a
  `Pending`. Other calls, such as drawing and files, run as usual inside the block.
- **What can't:** calls whose answer Python needs at once raise `RuntimeError` inside a
  batch. These are `len(inv)`, `x in inv`, `inv.items()`, and `count()` or `find()` given a
  function rather than an item ID or `"#tag"`.
- **Errors:** a batch isn't undone when a call fails. Reading that call's `value` raises its
  error, and when the block ends `BatchError` lists every failure in `.errors`, as `(index,
  error)` pairs, unless the batch has `raise_errors=False`. With `stop_on_error=True` the
  calls after the first failure don't run. If the block itself raises an error, the calls
  collected so far are dropped and none run.
- **Limits:** `timeout` is the whole batch's, in seconds (at most 60), and a call's own
  `timeout=` doesn't apply inside it. A batch holds at most 256 calls (a server setting) and
  must fit in one message. Batches can't be nested.

### `redstone`

```python
import redstone
from devices import find, RedstoneInterface

redstone.left.output = 15          # power the block on the computer's left
if redstone.back.input:            # the signal reaching the computer's back
    print("powered")
door = find(RedstoneInterface)
door.top.output = 15               # the same, on a Redstone Interface's sides
```

| Attribute | Is |
|---|---|
| `redstone.front`, `.back`, `.left`, `.right`, `.top`, `.bottom` | the computer's sides, relative to the way it faces, with left and right as seen from the computer |
| `side.input` | the signal reaching that side, 0 to 15 |
| `side.output` | the signal that side sends out, 0 to 15. Assign to change it |

A side sends its signal as a redstone block does, so it powers dust and mechanisms next to
it, but not through a solid block. The computer's sides go back to 0 when its program starts
or stops.

The **Redstone Interface** is a block that joins a network through a connector, and gives
programs redstone away from the computer. It is a `RedstoneInterface` device with the same
six sides, relative to the way it faces (it faces the player who placed it). Its outputs go
back to 0 when no program runs on its network.

### `recipes`

```python
import recipes

for r in recipes.making("minecraft:torch"):
    print(r.kind, r.count, r.ingredients)
```

| Call | Gives |
|---|---|
| `recipes.making(item)` | the recipes whose result is that item ID (or potion ID, for brewing) |
| `recipes.using(item)` | the recipes that take that item ID as an ingredient, or brew that potion ID further |

A `Recipe` has `id`, and `kind`, which is `"crafting"`, `"smelting"`, `"blasting"`,
`"smoking"`, `"campfire"`, `"stonecutting"`, `"smithing"` or `"brewing"`. It makes `count`
of `result` from `ingredients`, each a list of the item IDs that can fill it. Shaped
crafting has a `shape` of `(width, height)`, with its ingredients in row order and `None`
for an empty cell; other recipes' `shape` is `None`. Cooking recipes have `cook_time` in
seconds and the `experience` they give. Brewing turns `base`, a potion ID such as
`"minecraft:awkward"`, into `result`, which is an item ID instead when the bottle changes
(a potion to a splash potion). Recipes that work out their result from what is put in, such
as cloning a map or trimming armour, aren't listed.

### Files

`open(path, mode="r")` returns a file object that works with `with`, in modes `r`, `w`,
`a`, and their binary forms `rb`, `wb`, `ab`. The `fs` module has `listdir`, `exists`,
`isdir`, `makedirs`, `remove`, `rename`, `copy`, `getcwd`, `chdir`, `getsize`, and
`free`. Paths are Unix-style; `/rom` holds the read-only built-in programs and libraries,
and `/discs` the discs in the disc drives the computer reaches, each at `/discs/<drive
name>` (see [The disc drive](#the-disc-drive)). The files are on the computer's hard drive,
so they go wherever the drive goes. Each file and directory takes 512 bytes of the drive on
top of its contents.

### The terminal

A computer runs `/startup.py` when it starts, if it has one. Otherwise it runs the built-in
terminal (`/rom/programs/terminal.py`): it shows `ComputeOS` and the mod's version, then a
`> ` prompt. Typing the name of any program on the computer (any `.py` file on its disk,
without the `.py`) runs it, with the rest of the line in `argv`. While typing, the rest of
the best-matching name appears in grey; Tab completes it. When two programs share a name,
each is typed as its path instead, such as `games/snake`.

The built-in programs run the same way. A program on the disk with the same name runs
instead, and the built-in one is then typed as `rom/` and its name, such as `rom/edit`.

A program that stops with an error shows Python's traceback, then the prompt comes back:

```
Traceback (most recent call last):
  File "/sorter.py", line 9, in <module>
    sort(chest)
  File "/sorter.py", line 4, in sort
    for slot, item in inv.itemz():
AttributeError: 'Inventory' object has no attribute 'itemz'
```

Each step shows its line of source, read from the file when the error is shown. Steps inside
the ROM's libraries are shown too, such as `/rom/lib/devices.py`; the terminal's own are left
out. A `startup.py` that stops with an error shows the same, and the computer then turns off.

| Program | Does |
|---|---|
| `edit thing.py` | edits a file, creating it when first saved |
| `clear` | blanks the screen and puts the prompt back at the top |
| `link` | shows and changes the computer's links to Link Cards (see [Link Cards](#link-cards)) |

In `edit`, the arrow keys, Home, End, Page Up and Page Down move the cursor, and the mouse
places it and scrolls. Enter keeps the line's indent, and adds one after a line ending in
`:`. While a word is being typed, the rest of the best match appears in grey, from the
file's own words, Python's keywords and builtins, and the computer's modules; Tab takes it,
and with nothing suggested, Tab indents. Keywords, strings, comments and numbers are
coloured. Save and Exit are the buttons at the bottom; Exit asks again if there are unsaved
changes. Tabs in a file become four spaces.

### `time` and `computer`

`time.time()`, `time.monotonic()`, `time.sleep(seconds)`, and `time.time_ns()` and
`time.monotonic_ns()`, which give whole nanoseconds as ints.

`computer.id()`, `computer.version()` (the mod's version), `computer.label()`, `computer.set_label(name)`, `computer.shutdown()`,
`computer.reboot()`, `computer.memory_used()`, `computer.memory_limit()`,
`computer.memory_peak()`.

### `traceback`

`traceback.print_exc(limit=None, file=None, chain=True)` prints the exception being handled
and where it happened, as the terminal does. Call it in an `except` block to report an error
and carry on:

```python
import time
import traceback

while True:
    try:
        sort_chests()
    except Exception:
        traceback.print_exc()
    time.sleep(5)
```

`traceback.format_exc(limit=None, chain=True)` returns the same text as a string. Both work
as in CPython: a positive `limit` keeps the first steps and a negative one the last, `file`
is anything with a `write` method, and `chain` includes the exceptions that led to this one
(`raise ... from` and errors raised while handling another). With no exception being
handled, they give `NoneType: None`. Unlike CPython, source lines have no `^` markers, and
an exception class from an imported module is named without its module.

## Monitors

A Monitor is a screen in the world. It faces the player who places it, so looking down
while placing it puts it on the floor facing up, and looking up puts it on the ceiling. On
the floor the top of its picture is the edge furthest from that player, and on the ceiling
the edge nearest them, so either way it reads the right way up from where they stood.
Monitors placed side by side, facing the same way with their tops the same way, join into
one wall by themselves, up to 10 blocks wide and 6 high, with one bezel round the
outside. Breaking one splits its wall into the largest rectangles left. Each block is 64 by
64 pixels, so a 3 by 2 wall is 192 by 128 (see [Server settings](#server-settings)). The
screen glows, so it reads at night. There is no recipe yet; the monitor is in the creative
tab.

Computers reach a wall as a device through a connector on any of its blocks, as
`find(Monitor)` or by its name, such as `monitor_0`. A `Monitor` has the
[`screen`](#screen) module's drawing calls, with the same names and arguments, so code can
draw on either:

```python
from devices import find, Monitor

mon = find(Monitor)
mon.clear(0x101820)
mon.rect(0, 0, mon.width, 11, 0x285A96)
mon.set_text_color(0xF0F4FA)
mon.text(2, 1, "Storage")
```

| `Monitor` | Is |
|---|---|
| `mon.width`, `mon.height` | the wall's size in pixels |
| `mon.size` | its size in blocks, such as `(3, 2)` |
| `mon.viewers` | how many players are looking at it now |
| `clear()`, `clear_text()`, `pixel()`, `get_pixel()`, `rect()`, `blit()`, `text()`, `measure()`, `set_text_color()`, `set_text_scale()`, `scroll()` | as the `screen` calls of the same names, on the wall. Text is 9 pixels high, one font pixel per screen pixel, until `set_text_scale()` changes it |

A monitor has no console cursor, so `print()` and `input()` stay on the computer's screen.

Every computer on the wall's network draws on the same picture. Players see it as they see a
computer's screen, each time the drawing program waits and at most 30 times a second, and
it stays after the program stops. It shows to players within 64 blocks who have the wall in
view; further away the screen is dark. Nothing is sent while nobody looks, so `viewers`
lets a program skip drawing then. After the server restarts, a wall is dark until a program
draws on it.

When a wall changes shape, because a monitor joined it or was broken out of it, its picture
clears and the computers using it get `monitor_resized`, so a program can draw again at the
new size. Right-clicking a wall's screen, with or without an item in hand, touches it (sneak
to place blocks against it instead): the computers get `monitor_touched`, with the pixel
touched in `.x` and `.y` and the player's name in `.player`.

```python
from devices import find, Monitor
from events import events

mon = find(Monitor)

def draw():
    mon.clear(0x101820)
    mon.set_text_color(0xF0F4FA)
    mon.text(2, 2, "Touch me")

draw()
for e in events():
    if e.name == "monitor_resized":
        draw()
    elif e.name == "monitor_touched":
        mon.rect(e.x - 1, e.y - 1, 3, 3, 0xFFFFFF)
        print(e.player, "touched", e.x, e.y)
```

## Discs and the Handheld Programmer

Discs carry files from place to place: a disc's files stay with the item when it is moved,
dropped or traded. The Handheld Programmer is an editor for the files on a disc.

### Data discs

- **Files:** a data disc holds files under the same rules as a hard drive: Unix-style
  paths, and 512 bytes per file and folder on top of their contents. They are kept with
  the world, in `<world>/compute/discs/<id>/`.
- **Getting one:** a data disc is burned from any music disc (anything tagged
  `c:music_discs`, modded discs too) in a disc drive, by a program calling `drive.burn()`
  (see [The disc drive](#the-disc-drive)), and keeps that disc's look with a small white
  label. Blank data discs are in the creative tab too.
- **Capacity:** 32 KiB to start. Crafting a disc with 1 to 8 redstone dust around it (each
  touching it, diagonals too) adds 32 KiB per dust, up to 2 MiB; a craft that would pass
  2 MiB isn't allowed. The server can change all three sizes (see
  [Server settings](#server-settings)). A disc stores how many dust it took, not a size, so
  a change applies to every disc.
- **Over capacity:** a disc left holding more than its capacity after a settings change
  is read-only until enough is deleted. Writes raise
  `PermissionError: the disc is over its capacity. Delete files to free space`.
- **Labels:** renaming a disc in an anvil labels it (32 characters at most), and the disc
  is then named by its label. The tooltip shows the capacity, the ID and what the disc was
  burned from.
- **IDs:** the world gives each disc its ID, as it does for computers. A disc is checked
  each time it goes into a drive or a Programmer, or is opened in the editor: a disc whose
  ID the world never gave, a copy of a disc used since (such as a creative copy), or a disc
  whose ID another drive holds gets a new ID and is blank.

### ROM discs

A data pack adds a read-only disc as a folder `data/<namespace>/compute/discs/<name>/`:

```
data/example/compute/discs/mining/
  disc.json         {"label": "Mining Tools", "look": "minecraft:music_disc_cat"}
  files/
    quarry.py
    lib/util.py
```

`label` (1 to 32 characters) is required; `look` is optional (a music disc's ID; without
it the disc has a ROM disc look of its own). Everything under `files/` is on the disc, up
to the server's largest disc capacity. The item is `compute:rom_disc` naming the disc,
such as `/give @s compute:rom_disc[compute:rom_disc="example:mining"]`; every ROM disc is
in the creative tab. All copies share the same files, so they need no ID. A ROM disc whose
data pack isn't loaded shows that in its tooltip and can't be opened.

### The disc drive

Right-click the drive with a disc to put it in, and with an empty hand to take it out;
hoppers can put discs in and take them out too. The light on its front is off when empty,
green with a disc in it, and blinks amber while it burns one. There is no recipe yet; the
drive is in the creative tab.

Computers reach a drive as a device through a connector, as `find(Drive)` or by its name,
such as `disc_drive_0`. The files of the data or ROM disc in it are at `/discs/<drive
name>`, such as `/discs/disc_drive_0`, and `fs.listdir("/discs")` lists every disc the
computer has. A `Drive` is an inventory of one slot, so items move in and out with `move()`.

```python
from devices import find, Drive

drive = find(Drive)
drive.burn()                    # the music disc in it becomes a blank data disc
disc = drive.disc
with open(disc.path + "/notes.txt", "w") as f:
    f.write("hello")
disc.label = "Notes"
print(disc.used, "of", disc.capacity, "bytes")
drive.eject()                   # drops the disc out of the drive's front
```

| `Drive` | Is |
|---|---|
| `drive.item` | the `Item` in it, or `None` |
| `drive.disc` | a `Disc` when it holds a data or ROM disc, else `None` |
| `drive.burn()` | turns the music disc in it into a blank data disc, and returns when it is done, after `disc.burn_time` (5 seconds, see [Server settings](#server-settings)). It raises `DeviceError` if the drive is empty, holds no music disc or is already burning, and if the disc is taken out before it is done |
| `drive.eject()` | drops the item out of the drive's front, as a dropper would. It does nothing when the drive is empty |

| `Disc` | Is |
|---|---|
| `disc.id` | the disc's ID, or `None` for a ROM disc |
| `disc.label` | its label, or `None`. *Assign* a str of at most 32 characters, or `None`, to change it. A ROM disc's can't be changed (`PermissionError`) |
| `disc.capacity`, `disc.used`, `disc.free` | bytes, as the computer sees them now. A ROM disc is as full as what it holds |
| `disc.read_only` | `True` for a ROM disc, and for a data disc holding more than its capacity |
| `disc.path` | where its files are, such as `"/discs/disc_drive_0"` |

A `Disc` stands for the disc that was in the drive when `drive.disc` was read. Taking a disc
out unmounts it at once. Each file call is whole, so nothing is left half-written, and the
next call on its path raises `OSError: the disc was removed` until a disc is in that drive
again. Setting the label of a disc no longer in the drive raises `DeviceError`. The events
`disc_inserted` and `disc_removed` come when an item goes in or comes out, a music disc
too. A burn that finishes sends neither.

### The Handheld Programmer

- **The disc slot:** Shift+right-click opens the Programmer's one slot, for a data or ROM
  disc, or a [Link Card](#link-cards). What is in it is the Programmer's storage; the
  Programmer's screen lights up while it holds something.
- **Opening the editor:** right-click. Without a disc, it says so in the action bar
  instead. The editor reopens the tabs that were open last time on that disc.
- **Saving:** files are saved on the server, with the world, as soon as you save; a save
  that fails says why in the status bar. Files open in the editor up to 64 KiB; larger ones
  show greyed in the tree with their size. ROM discs open read-only.
- **The editor** fills the window: a file tree with the disc's usage, tabs, line numbers,
  highlighting, errors underlined as you type (point at one to read it), completion with
  documentation, matching brackets, indent guides, a scrollbar that marks errors, and a
  status bar. Right-click the tree to create, rename or delete files and folders. Click
  the theme's name in the status bar to switch between Deepslate, Midnight and Ember.
  Closing with unsaved changes asks whether to save them.

| Keys | Do |
|---|---|
| Ctrl+S | save |
| Ctrl+Z, Ctrl+Y (or Ctrl+Shift+Z) | undo, redo |
| Ctrl+F, Ctrl+H | find, find and replace (Enter: next or replace; Shift+Enter: previous; Ctrl+Enter: replace all) |
| Ctrl+Space | completion (it also opens while typing a name); Enter or Tab takes it |
| Tab, Shift+Tab | indent, unindent |
| Ctrl+/ | comment or uncomment lines |
| Ctrl+A, Ctrl+C, Ctrl+X, Ctrl+V | select all, copy, cut, paste |
| Ctrl+= , Ctrl+- | larger, smaller |
| Esc | close the popup or find bar, then the editor |

Enter keeps the line's indent, and adds a level after a line ending in `:`. The theme,
size and open tabs are kept in `config/compute-client.json`.

Highlighting, errors and completion come from the real ComputePy compiler, run by the game
as a separate program. If it stops, the editor keeps working without them, says so in the
status bar, and they come back when the game has started it again.

### Link Cards

A Link Card links a Handheld Programmer to a computer: with the card in the Programmer's
slot, the editor opens the files on that computer's hard drive and can run and stop its
programs.

- **Linking:** a computer accepts links only after `link on` is run at it. Then
  Shift+right-clicking it with a card links the card, and the card's ender pearl glows.
  The card's tooltip shows its ID and the computer it is linked to, such as `Card #7` and
  `Linked to Computer 12 "Base"`. Linking a card that is linked elsewhere moves it. An
  anvil can rename a card, but nothing uses the name: cards go by their ID.
- **The computer's files:** the editor opens and saves them at any distance, in any
  dimension, even while the computer's chunk is unloaded or the computer is an item in
  someone's inventory. Saves go straight to the computer's hard drive. A computer with no
  drive has nothing to open, and if the computer gets a different drive the editor must
  be opened again. The tree also shows the computer's read-only `rom` folder, so the
  built-in programs can be read.
- **Run and Stop** are in the editor's title bar. Run saves the open file, then runs it on
  the computer as if its name had been typed at the terminal. A computer that is off is
  turned on first. While a program runs, Run is refused until Stop is pressed. Stop ends
  the program at once, and the program can't catch it. The terminal comes back with the
  line `Stopped from a Handheld Programmer.` Both need the player within 128 blocks of the
  computer, in the same dimension, and the computer placed and loaded. Otherwise they are
  greyed, and pointing at them says why. The status bar shows what the computer is doing.
- **The output panel** opens at the bottom of the editor when Run is pressed. It shows the
  computer's screen as it is, view only. Drag its top edge to resize it, and close it with the
  × on its right.
- **Links belong to the computer's ID.** Breaking and carrying the computer keeps them, and
  placing it anywhere makes Run and Stop work again. A copy of a card that another copy has
  been used since becomes a new, unlinked card. A computer that gets a new ID (a creative
  copy) has none of the old ID's links.

At the computer's terminal, the program `link` shows and changes its links:

| Command | Does |
|---|---|
| `link` | says whether linking is on, and how many cards are linked |
| `link on`, `link off` | turns accepting new links on or off. Cards already linked keep working |
| `link list` | the ID of each linked card, one per line |
| `link remove <id>` | unlinks a card. Its Programmer's saves, Run and Stop then fail, and its editor turns read-only |

### Server settings

The server's settings are in `config/compute-server.toml`, written with the defaults the
first time the server starts. Changes apply after `/reload`; a bad value is reported in the
log and the default used instead. Sizes are in bytes.

| Setting | Default | Is |
|---|---|---|
| `disc.base_capacity` | `32768` | the capacity of a new data disc |
| `disc.capacity_per_redstone` | `32768` | what each redstone dust adds (`0` turns upgrading off) |
| `disc.max_capacity` | `2097152` | the most a disc can hold |
| `disc.burn_time` | `5.0` | seconds a drive takes to burn a disc (at most 600) |
| `drive.max_capacity` | `33554432` | the most a hard drive can hold |
| `computer.device_limit` | `64` | the most devices a computer may use (1 to 4096) |
| `computer.batch_limit` | `256` | the most calls one `batch()` may hold (1 to 4096) |
| `monitor.pixels_per_block` | `64` | pixels along each side of a monitor block (16 to 128). A change gives every wall a new size in pixels, so their pictures clear and their computers get `monitor_resized` |
| `monitor.max_width`, `monitor.max_height` | `10`, `6` | the largest monitor wall, in blocks (1 to 64, and at most 1024 pixels). Walls already built keep their shape until a monitor joins or leaves them |
| `monitor.view_distance` | `64` | how far away, in blocks, players see monitors' pictures (8 to 256) |

### Admin commands

Operators (permission level 2, as for `/tp`) have `/compute`. Each command takes a
computer's ID, or with none the computer you are looking at. A computer's ID shows in
`/compute list`.

| Command | Does |
|---|---|
| `/compute list [page]` | the running computers, 20 to a page: ID, label, what it runs, memory against its limit, and where it is |
| `/compute inspect [id]` | one computer in full: what it runs and for how long, where it is, its memory now and at most, its CPU over the last minute as a share of one core, its screen, its drive, its devices and who views its screen |
| `/compute shutdown [id]` | turns the computer off, as its power button does |
| `/compute kill [id]` | stops only its program, as a Handheld Programmer's Stop does, and the terminal starts again |
| `/compute ls [id] [path]` | the files on its hard drive, folders first, with sizes |

Click an ID to inspect that computer, or a position to teleport onto it. `shutdown` and
`kill` are reported to other operators and the server log, as vanilla admin commands are.
