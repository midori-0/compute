package io.github.midori0.compute.device;

import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.mojang.serialization.JsonOps;
import io.github.midori0.compute.bridge.Messages;
import io.github.midori0.compute.bridge.Values;
import net.minecraft.core.Holder;
import net.minecraft.core.component.DataComponents;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.Items;
import net.minecraft.world.item.alchemy.Potion;
import net.minecraft.world.item.alchemy.PotionBrewing;
import net.minecraft.world.item.alchemy.PotionContents;
import net.minecraft.world.item.crafting.AbstractCookingRecipe;
import net.minecraft.world.item.crafting.BlastingRecipe;
import net.minecraft.world.item.crafting.CampfireCookingRecipe;
import net.minecraft.world.item.crafting.CraftingRecipe;
import net.minecraft.world.item.crafting.Ingredient;
import net.minecraft.world.item.crafting.Recipe;
import net.minecraft.world.item.crafting.RecipeHolder;
import net.minecraft.world.item.crafting.RecipeManager;
import net.minecraft.world.item.crafting.RecipeSerializer;
import net.minecraft.world.item.crafting.ShapedRecipe;
import net.minecraft.world.item.crafting.SmeltingRecipe;
import net.minecraft.world.item.crafting.SmithingTransformRecipe;
import net.minecraft.world.item.crafting.SmokingRecipe;
import net.minecraft.world.item.crafting.StonecutterRecipe;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.HashMap;
import java.util.HashSet;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;

/**
 * The {@code recipes} module: what makes an item, and what an item makes,
 * across crafting, cooking, stonecutting, smithing and brewing, from the server's recipes.
 * Special recipes that work out their result from what is put in (map cloning, armour
 * trims, fireworks) aren't listed. Server thread.
 *
 * <p>A recipe is sent as {@code [id, kind, result, count, ingredients, shape, cook_time,
 * experience, base]}: {@code ingredients} lists each ingredient's choices of item IDs (None
 * for an empty cell of a shaped recipe), {@code shape} is {@code [width, height]} for shaped
 * crafting, and brewing recipes give potion IDs as {@code base} and {@code result} (or item
 * IDs when only the bottle changes).
 */
public final class Recipes {
    /** Maximum encoded size for one recipe query reply, safely inside the bridge limit. */
    static final int MAX_REPLY_BYTES = Messages.MAX_BATCH_REPLY;

    private record Index(RecipeManager manager, Map<String, List<Object>> byResult,
                         Map<String, List<Object>> byIngredient) {
    }

    private static volatile Index cache;

    private Recipes() {
    }

    /** Clears the cached recipe index (on {@code /reload} or server shutdown). */
    public static void invalidate() {
        cache = null;
    }

    /** The recipes whose result is item (or potion) {@code id}. */
    public static List<Object> making(ServerLevel level, String id) throws DeviceException {
        return checked(id, index(level).byResult().getOrDefault(id, List.of()));
    }

    /** The recipes that take item {@code id} as an ingredient, or brew potion {@code id} further. */
    public static List<Object> using(ServerLevel level, String id) throws DeviceException {
        return checked(id, index(level).byIngredient().getOrDefault(id, List.of()));
    }

    private static List<Object> checked(String id, List<Object> recipes) throws DeviceException {
        if (!recipes.isEmpty() && Values.encodedSize(recipes) > MAX_REPLY_BYTES) {
            throw DeviceException.device("too many recipes for '" + id + "' to send in one reply");
        }
        return recipes;
    }

    private static Index index(ServerLevel level) {
        RecipeManager manager = level.getRecipeManager();
        Index existing = cache;
        if (existing != null && existing.manager() == manager) return existing;
        Index built = buildIndex(level, manager);
        cache = built;
        return built;
    }

    private static Index buildIndex(ServerLevel level, RecipeManager manager) {
        Map<String, List<Object>> byResult = new HashMap<>();
        Map<String, List<Object>> byIngredient = new HashMap<>();
        Set<String> seenIngredients = new HashSet<>();
        for (List<Object> r : all(level)) {
            List<Object> immutable = Collections.unmodifiableList(r);
            if (immutable.get(2) instanceof String resultId) {
                byResult.computeIfAbsent(resultId, k -> new ArrayList<>()).add(immutable);
            }
            seenIngredients.clear();
            if (immutable.get(8) instanceof String baseId) seenIngredients.add(baseId);
            if (immutable.get(4) instanceof List<?> ingredients) {
                for (Object choices : ingredients) {
                    if (choices instanceof List<?> list) {
                        for (Object choice : list) {
                            if (choice instanceof String itemId) seenIngredients.add(itemId);
                        }
                    }
                }
            }
            for (String usedId : seenIngredients) {
                byIngredient.computeIfAbsent(usedId, k -> new ArrayList<>()).add(immutable);
            }
        }
        return new Index(manager, freeze(byResult), freeze(byIngredient));
    }

    private static Map<String, List<Object>> freeze(Map<String, List<Object>> map) {
        Map<String, List<Object>> out = new HashMap<>(map.size() * 2);
        map.forEach((k, v) -> out.put(k, Collections.unmodifiableList(v)));
        return Collections.unmodifiableMap(out);
    }

    private static List<List<Object>> all(ServerLevel level) {
        List<List<Object>> out = new ArrayList<>();
        var registries = level.registryAccess();
        for (RecipeHolder<?> holder : level.getRecipeManager().getRecipes()) {
            Recipe<?> recipe = holder.value();
            if (recipe.isSpecial()) continue;
            String kind = kind(recipe);
            if (kind == null) continue;
            ItemStack result = recipe.getResultItem(registries);
            if (result.isEmpty()) continue;
            List<Object> ingredients = new ArrayList<>();
            Object shape = null;
            if (recipe instanceof SmithingTransformRecipe smithing) {
                ingredients.addAll(smithingIngredients(smithing));
            } else {
                for (Ingredient i : recipe.getIngredients()) ingredients.add(i.isEmpty() ? null : choices(i));
                if (recipe instanceof ShapedRecipe shaped) shape = List.of((long) shaped.getWidth(), (long) shaped.getHeight());
            }
            Object cookTime = null;
            Object experience = null;
            if (recipe instanceof AbstractCookingRecipe cooking) {
                cookTime = cooking.getCookingTime() / 20.0;
                experience = (double) cooking.getExperience();
            }
            out.add(Arrays.asList(holder.id().toString(), kind, id(result.getItem()), (long) result.getCount(),
                ingredients, shape, cookTime, experience, null));
        }
        out.addAll(brewing(level.potionBrewing()));
        return out;
    }

    private static String kind(Recipe<?> recipe) {
        return switch (recipe) {
            case CraftingRecipe r -> "crafting";
            case SmeltingRecipe r -> "smelting";
            case BlastingRecipe r -> "blasting";
            case SmokingRecipe r -> "smoking";
            case CampfireCookingRecipe r -> "campfire";
            case StonecutterRecipe r -> "stonecutting";
            case SmithingTransformRecipe r -> "smithing";
            default -> null;
        };
    }

    /** The item IDs that can fill an ingredient, in order, without repeats. */
    private static List<Object> choices(Ingredient ingredient) {
        Set<Object> ids = new LinkedHashSet<>();
        for (ItemStack stack : ingredient.getItems()) ids.add(id(stack.getItem()));
        return new ArrayList<>(ids);
    }

    /**
     * A smithing recipe's template, base and addition. They are only reachable through the
     * recipe's saved form outside its own package.
     */
    @SuppressWarnings("unchecked")
    private static List<Object> smithingIngredients(SmithingTransformRecipe recipe) {
        RecipeSerializer<SmithingTransformRecipe> serializer = (RecipeSerializer<SmithingTransformRecipe>) recipe.getSerializer();
        JsonElement json = serializer.codec().codec().encodeStart(JsonOps.INSTANCE, recipe).result().orElse(null);
        List<Object> out = new ArrayList<>();
        if (!(json instanceof JsonObject object)) return out;
        for (String key : List.of("template", "base", "addition")) {
            JsonElement part = object.get(key);
            Ingredient ingredient = part == null ? null : Ingredient.CODEC.parse(JsonOps.INSTANCE, part).result().orElse(null);
            out.add(ingredient == null || ingredient.isEmpty() ? null : choices(ingredient));
        }
        return out;
    }

    /**
     * The brewing stand's recipes, found by trying every ingredient on every potion, as the
     * stand itself decides what it can brew: potion changes ({@code base} and result are
     * potion IDs) and bottle changes (item IDs).
     */
    private static List<List<Object>> brewing(PotionBrewing brewing) {
        List<Item> ingredients = new ArrayList<>();
        for (Item item : BuiltInRegistries.ITEM) {
            if (brewing.isIngredient(new ItemStack(item))) ingredients.add(item);
        }
        List<List<Object>> out = new ArrayList<>();
        Set<String> seen = new LinkedHashSet<>();
        for (Holder<Potion> potion : BuiltInRegistries.POTION.holders().map(h -> (Holder<Potion>) h).toList()) {
            for (Item bottle : List.of(Items.POTION, Items.SPLASH_POTION, Items.LINGERING_POTION)) {
                ItemStack base = PotionContents.createItemStack(bottle, potion);
                for (Item ingredient : ingredients) {
                    ItemStack with = new ItemStack(ingredient);
                    if (!brewing.hasMix(base, with)) continue;
                    ItemStack made = brewing.mix(with, base);
                    Holder<Potion> into = made.getOrDefault(DataComponents.POTION_CONTENTS,
                        PotionContents.EMPTY).potion().orElse(null);
                    String from;
                    String to;
                    if (made.getItem() != bottle) {
                        from = id(bottle);
                        to = id(made.getItem());
                    } else {
                        if (into == null || into.equals(potion)) continue;
                        from = potionId(potion);
                        to = potionId(into);
                    }
                    String key = from + " " + id(ingredient) + " " + to;
                    if (!seen.add(key)) continue;
                    out.add(Arrays.asList("brewing:" + key.replace(' ', '/'), "brewing", to, 1L,
                        List.of(List.of(id(ingredient))), null, null, null, from));
                }
            }
        }
        return out;
    }

    private static String potionId(Holder<Potion> potion) {
        return potion.unwrapKey().map(k -> k.location().toString()).orElse("");
    }

    private static String id(Item item) {
        return BuiltInRegistries.ITEM.getKey(item).toString();
    }
}
