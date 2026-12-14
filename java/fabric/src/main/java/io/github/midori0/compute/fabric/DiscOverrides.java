package io.github.midori0.compute.fabric;

import io.github.midori0.compute.client.DiscModels;
import net.minecraft.client.multiplayer.ClientLevel;
import net.minecraft.client.renderer.block.model.ItemOverrides;
import net.minecraft.client.resources.model.BakedModel;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.item.ItemStack;

/**
 * Lets {@link DiscModels} choose a disc's model per stack. Vanilla's constructor is private; this mod's access widener opens it.
 */
final class DiscOverrides extends ItemOverrides {
    private final DiscModels.Resolver resolver;

    DiscOverrides(DiscModels.Resolver resolver) {
        this.resolver = resolver;
    }

    @Override
    public BakedModel resolve(BakedModel model, ItemStack stack, ClientLevel level, LivingEntity entity, int seed) {
        return resolver.resolve(model, stack, level, entity, seed);
    }
}
