package io.github.midori0.compute.client;

import com.mojang.blaze3d.vertex.PoseStack;
import com.mojang.blaze3d.vertex.VertexConsumer;
import io.github.midori0.compute.monitor.MonitorBlock;
import io.github.midori0.compute.monitor.MonitorBlockEntity;
import net.minecraft.client.renderer.LightTexture;
import net.minecraft.client.renderer.MultiBufferSource;
import net.minecraft.client.renderer.RenderType;
import net.minecraft.client.renderer.blockentity.BlockEntityRenderer;
import net.minecraft.client.renderer.blockentity.BlockEntityRendererProvider;
import net.minecraft.core.BlockPos;
import net.minecraft.core.FrontAndTop;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.world.phys.AABB;
import net.minecraft.world.phys.Vec3;
import org.joml.Matrix4f;

/**
 * Draws a monitor wall's picture over its screen, from the wall's top left block (its
 * origin): one quad inside the bezel, a little in front of the blocks, at full brightness,
 * as a display glows. Without a picture, or beyond the view distance, the blocks' own
 * screen shows, dark.
 *
 * <p>NeoForge culls block entities by a box its renderers give, so on NeoForge a subclass
 * gives the wall's ({@link #box}).
 */
public class MonitorRenderer implements BlockEntityRenderer<MonitorBlockEntity> {
    /** How far in front of the blocks the picture is, in blocks: enough not to flicker with them at a distance. */
    private static final double LIFT = 0.004;

    public MonitorRenderer(BlockEntityRendererProvider.Context context) {
    }

    @Override
    public void render(MonitorBlockEntity be, float partialTick, PoseStack pose, MultiBufferSource buffers, int light,
                       int overlay) {
        if (!be.isOrigin() || be.clientWall() == 0) return;
        MonitorPictures.Picture picture = MonitorPictures.rendering(be);
        ResourceLocation texture = picture == null ? null : picture.texture();
        if (texture == null) return;
        FrontAndTop o = be.orientation();
        Vec3 n = Vec3.atLowerCornerOf(o.front().getNormal());
        Vec3 r = Vec3.atLowerCornerOf(MonitorBlock.right(o).getNormal());
        Vec3 up = Vec3.atLowerCornerOf(o.top().getNormal());
        double b = MonitorBlock.BEZEL;
        // The origin block's top left corner on its front, as a player looking at the picture sees it.
        Vec3 corner = new Vec3(0.5, 0.5, 0.5).add(n.scale(0.5 + LIFT)).subtract(r.scale(0.5)).add(up.scale(0.5));
        Vec3 tl = corner.add(r.scale(b)).subtract(up.scale(b));
        Vec3 across = r.scale(be.width() - 2 * b);
        Vec3 down = up.scale(-(be.height() - 2 * b));
        Vec3 tr = tl.add(across), bl = tl.add(down), br = tr.add(down);
        Matrix4f m = pose.last().pose();
        VertexConsumer v = buffers.getBuffer(RenderType.text(texture));
        // Counter-clockwise as seen from the front. The framebuffer's rows run bottom up.
        vertex(v, m, tl, 0, 1);
        vertex(v, m, bl, 0, 0);
        vertex(v, m, br, 1, 0);
        vertex(v, m, tr, 1, 1);
    }

    private static void vertex(VertexConsumer v, Matrix4f m, Vec3 p, float u, float t) {
        v.addVertex(m, (float) p.x, (float) p.y, (float) p.z).setColor(255, 255, 255, 255).setUv(u, t)
            .setLight(LightTexture.FULL_BRIGHT);
    }

    /** The space {@code be}'s wall fills, from its origin. */
    public static AABB box(MonitorBlockEntity be) {
        BlockPos far = MonitorBlock.offset(be.getBlockPos(), be.orientation(), be.width() - 1, be.height() - 1);
        return new AABB(be.getBlockPos()).minmax(new AABB(far));
    }

    /** Every wall is drawn from its origin, which may be out of view while the rest is in it. */
    @Override
    public boolean shouldRenderOffScreen(MonitorBlockEntity be) {
        return true;
    }

    @Override
    public int getViewDistance() {
        return MonitorPictures.viewDistance();
    }

    @Override
    public boolean shouldRender(MonitorBlockEntity be, Vec3 camera) {
        double d = MonitorPictures.viewDistance();
        return box(be).distanceToSqr(camera) <= d * d;
    }
}
