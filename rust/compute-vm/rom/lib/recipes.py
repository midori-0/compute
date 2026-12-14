# Recipes: what makes an item, and what an item makes, from the world's own recipes.
#
#     import recipes
#     for r in recipes.making("minecraft:torch"):
#         print(r.kind, r.count, r.ingredients)
#
# Crafting, smelting, blasting, smoking, campfire cooking, stonecutting, smithing and
# brewing are all here. Recipes that work out their result from what is put in, such as
# cloning a map or trimming armour, aren't listed.
import devices


class Recipe:
    """A recipe. kind is "crafting", "smelting", "blasting", "smoking", "campfire",
    "stonecutting", "smithing" or "brewing". It makes count of result, from ingredients,
    each a list of the item IDs that can fill it. Shaped crafting has a shape of (width,
    height), with its ingredients in row order and None for an empty cell. Cooking has a
    cook_time in seconds and the experience it gives. Brewing turns base, a potion ID such
    as "minecraft:awkward", into result, which is an item ID instead when the bottle
    changes."""

    def __init__(self, raw):
        self.id = raw[0]
        self.kind = raw[1]
        self.result = raw[2]
        self.count = raw[3]
        self.ingredients = raw[4]
        self.shape = None if raw[5] is None else (raw[5][0], raw[5][1])
        self.cook_time = raw[6]
        self.experience = raw[7]
        self.base = raw[8]

    def __repr__(self):
        return "Recipe(" + repr(self.id) + ")"


def _call(method, item, timeout):
    if not isinstance(item, str):
        raise TypeError("recipes are looked up by item ID, such as \"minecraft:torch\"")
    return devices._computer_call(method, [item], timeout, convert=lambda raws: [Recipe(raw) for raw in raws])


def making(item, timeout=None):
    """The recipes whose result is item, an item ID (or a potion ID, for brewing)."""
    return _call("computer.recipes_making", item, timeout)


def using(item, timeout=None):
    """The recipes that take item, an item ID, as an ingredient, and those that brew a
    potion ID further."""
    return _call("computer.recipes_using", item, timeout)
