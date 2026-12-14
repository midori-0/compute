package io.github.midori0.compute.client;

import io.github.midori0.compute.Compute;
import io.github.midori0.compute.ComputeContent;
import io.github.midori0.compute.disc.RomDiscInfo;
import io.github.midori0.compute.disc.RomDiscItem;
import net.minecraft.client.Minecraft;
import net.minecraft.client.multiplayer.ClientLevel;
import net.minecraft.client.renderer.block.model.BakedQuad;
import net.minecraft.client.renderer.block.model.ItemOverrides;
import net.minecraft.client.renderer.block.model.ItemTransforms;
import net.minecraft.client.renderer.texture.TextureAtlasSprite;
import net.minecraft.client.resources.model.BakedModel;
import net.minecraft.client.resources.model.ModelResourceLocation;
import net.minecraft.core.Direction;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.util.RandomSource;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.level.block.state.BlockState;

import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import java.util.function.Function;

/**
 * Data and ROM discs keep the look of the music disc they came from, which can
 * be any item tagged as a music disc, modded ones included. So their item models are
 * wrapped: for a disc with a look, the music disc's own model is drawn, with the disc
 * model's sticker layer on top. Each loader calls {@link #wrap} on these two item models
 * after they are baked.
 *
 * <p>The choice happens in an {@link ItemOverrides}, whose constructor vanilla keeps
 * private. Each loader can reach it (NeoForge makes it protected; Fabric widens it), so
 * each makes the subclass that calls {@link Resolver}.
 */
public final class DiscModels {
    private static final List<ResourceLocation> WRAPPED = List.of(
        ResourceLocation.fromNamespaceAndPath(Compute.MOD_ID, "data_disc"),
        ResourceLocation.fromNamespaceAndPath(Compute.MOD_ID, "rom_disc"));
    /** The item models put the sticker in their second layer, which bakes with tint index 1. */
    private static final int STICKER_LAYER = 1;

    private DiscModels() {
    }

    /** Whether the model baked for {@code id} is one to wrap. */
    public static boolean wraps(ModelResourceLocation id) {
        return id != null && "inventory".equals(id.variant()) && WRAPPED.contains(id.id());
    }

    /** Chooses the model to draw for a stack, as {@link ItemOverrides#resolve} does. */
    @FunctionalInterface
    public interface Resolver {
        BakedModel resolve(BakedModel model, ItemStack stack, ClientLevel level, LivingEntity entity, int seed);
    }

    /**
     * Wraps a baked disc model.
     *
     * @param overrides makes an {@link ItemOverrides} whose {@code resolve} calls the given resolver
     */
    public static BakedModel wrap(BakedModel base, Function<Resolver, ItemOverrides> overrides) {
        return new Wrapped(base, overrides);
    }

    /** The music disc a disc stack looks like, or null to use its own texture. */
    private static ResourceLocation look(ItemStack stack) {
        if (stack.is(ComputeContent.DATA_DISC.get())) return stack.get(ComputeContent.BURNED_FROM.get());
        RomDiscInfo info = RomDiscItem.info(stack);
        return info == null ? null : info.look().orElse(null);
    }

    /** Delegates to the baked disc model, except that it resolves to the music disc's look. */
    private static class Delegate implements BakedModel {
        final BakedModel base;

        Delegate(BakedModel base) {
            this.base = base;
        }

        @Override
        public List<BakedQuad> getQuads(BlockState state, Direction side, RandomSource random) {
            return base.getQuads(state, side, random);
        }

        @Override
        public boolean useAmbientOcclusion() {
            return base.useAmbientOcclusion();
        }

        @Override
        public boolean isGui3d() {
            return base.isGui3d();
        }

        @Override
        public boolean usesBlockLight() {
            return base.usesBlockLight();
        }

        @Override
        public boolean isCustomRenderer() {
            return false;
        }

        @Override
        public TextureAtlasSprite getParticleIcon() {
            return base.getParticleIcon();
        }

        @Override
        @SuppressWarnings("deprecation")
        public ItemTransforms getTransforms() {
            return base.getTransforms();
        }

        @Override
        public ItemOverrides getOverrides() {
            return ItemOverrides.EMPTY;
        }
    }

    private static final class Wrapped extends Delegate {
        /** Composite models by the music disc model they draw; rebuilt with the models. */
        private final Map<BakedModel, BakedModel> composites = new ConcurrentHashMap<>();
        private final ItemOverrides overrides;

        Wrapped(BakedModel base, Function<Resolver, ItemOverrides> overrides) {
            super(base);
            this.overrides = overrides.apply(this::resolve);
        }

        private BakedModel resolve(BakedModel model, ItemStack stack, ClientLevel level, LivingEntity entity, int seed) {
            ResourceLocation look = look(stack);
            if (look == null || !BuiltInRegistries.ITEM.containsKey(look)) return base;
            ItemStack source = new ItemStack(BuiltInRegistries.ITEM.get(look));
            // A disc can't look like another disc of ours, which would resolve back here.
            if (source.is(ComputeContent.DATA_DISC.get()) || source.is(ComputeContent.ROM_DISC.get())) return base;
            BakedModel sourceModel = Minecraft.getInstance().getItemRenderer().getModel(source, level, entity, seed);
            return composites.computeIfAbsent(sourceModel, m -> new Composite(m, base));
        }

        @Override
        public ItemOverrides getOverrides() {
            return overrides;
        }
    }

    /** The music disc's quads, then the sticker's. */
    private static final class Composite extends Delegate {
        private final BakedModel source;

        Composite(BakedModel source, BakedModel discModel) {
            super(discModel);
            this.source = source;
        }

        @Override
        public List<BakedQuad> getQuads(BlockState state, Direction side, RandomSource random) {
            List<BakedQuad> quads = new ArrayList<>(source.getQuads(state, side, random));
            for (BakedQuad quad : base.getQuads(state, side, random)) {
                if (quad.getTintIndex() == STICKER_LAYER) quads.add(quad);
            }
            return quads;
        }

        @Override
        public TextureAtlasSprite getParticleIcon() {
            return source.getParticleIcon();
        }
    }
}
