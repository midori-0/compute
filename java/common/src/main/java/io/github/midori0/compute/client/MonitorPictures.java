package io.github.midori0.compute.client;

import com.mojang.blaze3d.pipeline.TextureTarget;
import com.mojang.blaze3d.systems.RenderSystem;
import com.mojang.blaze3d.vertex.VertexSorting;
import io.github.midori0.compute.Compute;
import io.github.midori0.compute.config.MonitorSettings;
import io.github.midori0.compute.monitor.MonitorBlockEntity;
import io.github.midori0.compute.network.MonitorUpdatePayload;
import io.github.midori0.compute.network.MonitorViewPayload;
import net.minecraft.client.Camera;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.GuiGraphics;
import net.minecraft.client.multiplayer.ClientLevel;
import net.minecraft.client.renderer.texture.AbstractTexture;
import net.minecraft.core.Direction;
import net.minecraft.network.protocol.common.ServerboundCustomPayloadPacket;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.server.packs.resources.ResourceManager;
import net.minecraft.world.phys.AABB;
import net.minecraft.world.phys.Vec3;
import org.joml.Matrix4f;
import org.joml.Matrix4fStack;

import java.util.ArrayList;
import java.util.Comparator;
import java.util.HashMap;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;

/**
 * The monitor walls' pictures on this player's game, by wall ID, and which walls
 * the player has in view, which the server is told so it sends their pictures.
 *
 * <p>A picture is drawn as a computer's screen is (see {@link ScreenView}), into a
 * framebuffer of its own, at the start of a frame after it changed. The wall's renderer
 * then draws that framebuffer onto the wall as one quad, so text is clipped to the screen.
 *
 * <p>A wall counts as in view while it is near enough, faces the camera and lies within
 * the field of view, and for a second after, so walls at the edge of the view don't flicker
 * on and off. A picture not seen for {@link #FORGET_TICKS} is let go. Render thread only.
 */
public final class MonitorPictures {
    /** How long a wall stays reported after it leaves the view. */
    private static final int GRACE_TICKS = 20;
    private static final int REPORT_TICKS = 5;
    private static final int FORGET_TICKS = 200;
    /** The largest side of a picture's framebuffer: it is drawn at a whole multiple of the picture's size, up to this. */
    private static final int MAX_TARGET = 2048;
    private static final int MAX_SCALE = 4;
    /** Maximum monitor framebuffers kept allocated on the client at once. */
    private static final int MAX_PICTURES = MonitorViewPayload.MAX_WALLS;
    /** Maximum monitor framebuffers redrawn in a single render frame. */
    private static final int MAX_REDRAWS_PER_FRAME = 8;
    /** How far outside the field of view a wall may lie and still count, in degrees. */
    private static final double VIEW_MARGIN = 10;

    /** One wall's picture. */
    public static final class Picture {
        final int wall;
        final ScreenState state = new ScreenState(1, 1);
        final ScreenView view;
        final ResourceLocation textureId;
        TextureTarget target;
        int drawn = -1;
        long lastInView;

        Picture(int wall) {
            this.wall = wall;
            this.view = new ScreenView(state, "monitor-" + wall);
            this.textureId = ResourceLocation.fromNamespaceAndPath(Compute.MOD_ID, "monitor/" + wall);
        }

        /** The framebuffer's texture, for a render type; null until the picture is first drawn. */
        public ResourceLocation texture() {
            return target == null ? null : textureId;
        }

        void release() {
            Minecraft.getInstance().getTextureManager().release(textureId);
            view.release();
            if (target != null) target.destroyBuffers();
            target = null;
        }
    }

    /** A framebuffer's colour buffer, as a texture render types can name. The framebuffer owns it. */
    private static final class TargetTexture extends AbstractTexture {
        private final Picture picture;

        TargetTexture(Picture picture) {
            this.picture = picture;
        }

        @Override
        public int getId() {
            return picture.target.getColorTextureId();
        }

        @Override
        public void releaseId() {
        }

        @Override
        public void load(ResourceManager manager) {
        }
    }

    private static final Map<Integer, Picture> pictures = new LinkedHashMap<>();
    /** When each wall was last in view, by client tick. */
    private static final Map<Integer, Long> inView = new HashMap<>();
    private static List<Integer> reported = List.of();
    private static int viewDistance = MonitorSettings.DEFAULTS.viewDistance();
    private static long ticks;
    private static ClientLevel level;

    private MonitorPictures() {
    }

    /** How far away walls show their pictures, as the server says. */
    public static int viewDistance() {
        return viewDistance;
    }

    static void setViewDistance(int blocks) {
        viewDistance = blocks;
    }

    /** A change to a wall's picture, from the server. */
    static void update(MonitorUpdatePayload p) {
        Picture picture = pictures.get(p.wall());
        if (picture == null) {
            if (pictures.size() >= MAX_PICTURES) {
                Integer victim = oldestPicture();
                if (victim == null) return;
                pictures.remove(victim).release();
            }
            picture = new Picture(p.wall());
            pictures.put(p.wall(), picture);
        }
        picture.state.apply(p.data());
        // It is sent only while in view.
        picture.lastInView = ticks;
    }

    private static Integer oldestPicture() {
        Integer oldest = null;
        long oldestTick = Long.MAX_VALUE;
        for (Map.Entry<Integer, Picture> e : pictures.entrySet()) {
            long t = e.getValue().lastInView;
            if (t < oldestTick) {
                oldestTick = t;
                oldest = e.getKey();
            }
        }
        return oldest;
    }

    /**
     * The renderer is drawing {@code be}, a wall's origin, this frame: notes whether it is in
     * view, and returns its picture, or null if there is none yet.
     */
    public static Picture rendering(MonitorBlockEntity be) {
        int wall = be.clientWall();
        if (isInView(be)) {
            inView.put(wall, ticks);
            Picture p = pictures.get(wall);
            if (p != null) p.lastInView = ticks;
        }
        return pictures.get(wall);
    }

    private static boolean isInView(MonitorBlockEntity be) {
        Camera camera = Minecraft.getInstance().gameRenderer.getMainCamera();
        Vec3 eye = camera.getPosition();
        AABB box = MonitorRenderer.box(be);
        Direction facing = be.front();
        // Only its front shows the picture.
        Vec3 face = box.getCenter().add(Vec3.atLowerCornerOf(facing.getNormal()).scale(0.5));
        if (eye.subtract(face).dot(Vec3.atLowerCornerOf(facing.getNormal())) <= 0) return false;
        if (box.distanceToSqr(eye) > (double) viewDistance * viewDistance) return false;
        if (box.inflate(1).contains(eye)) return true;
        Vec3 look = new Vec3(camera.getLookVector());
        Minecraft mc = Minecraft.getInstance();
        double aspect = (double) mc.getWindow().getWidth() / Math.max(1, mc.getWindow().getHeight());
        double halfFov = Math.toRadians(mc.options.fov().get()) / 2;
        double limit = Math.atan(Math.tan(halfFov) * Math.sqrt(1 + aspect * aspect)) + Math.toRadians(VIEW_MARGIN);
        double cos = Math.cos(Math.min(Math.PI, limit));
        for (int i = 0; i < 9; i++) {
            Vec3 corner = i == 8 ? box.getCenter() : new Vec3((i & 1) == 0 ? box.minX : box.maxX,
                (i & 2) == 0 ? box.minY : box.maxY, (i & 4) == 0 ? box.minZ : box.maxZ);
            Vec3 to = corner.subtract(eye);
            if (to.lengthSqr() < 1e-6 || to.normalize().dot(look) >= cos) return true;
        }
        return false;
    }

    /**
     * The colour of pixel {@code (x, y)} of wall {@code wall}'s picture as drawn on the wall,
     * or -1 while there is none (for the client test).
     */
    public static int shownPixel(int wall, int x, int y) {
        Picture p = pictures.get(wall);
        if (p == null || p.target == null || p.drawn != p.state.version()) return -1;
        if (x < 0 || y < 0 || x >= p.state.width() || y >= p.state.height()) return -1;
        return p.state.pixel(x, y);
    }

    /** Draws the pictures that changed since they were last drawn: the start of a frame. */
    public static void prepare() {
        Minecraft mc = Minecraft.getInstance();
        if (mc.level == null || pictures.isEmpty()) return;
        List<Picture> drawnThisFrame = null;
        int redrawn = 0;
        for (Picture p : pictures.values()) {
            if (p.state.version() == 0 || p.drawn == p.state.version()) continue;
            draw(mc, p);
            if (drawnThisFrame == null) drawnThisFrame = new ArrayList<>(MAX_REDRAWS_PER_FRAME);
            drawnThisFrame.add(p);
            if (++redrawn >= MAX_REDRAWS_PER_FRAME) break;
        }
        if (drawnThisFrame != null) {
            for (Picture p : drawnThisFrame) {
                pictures.remove(p.wall);
                pictures.put(p.wall, p);
            }
        }
    }

    private static void draw(Minecraft mc, Picture p) {
        int scale = Math.max(1, Math.min(MAX_SCALE, MAX_TARGET / Math.max(p.state.width(), p.state.height())));
        int w = p.state.width() * scale, h = p.state.height() * scale;
        if (p.target == null || p.target.width != w || p.target.height != h) {
            if (p.target != null) p.target.destroyBuffers();
            boolean first = p.target == null;
            p.target = new TextureTarget(w, h, true, Minecraft.ON_OSX);
            if (first) mc.getTextureManager().register(p.textureId, new TargetTexture(p));
        }
        p.target.setClearColor(0, 0, 0, 1);
        p.target.clear(Minecraft.ON_OSX);
        p.target.bindWrite(true);
        RenderSystem.backupProjectionMatrix();
        RenderSystem.setProjectionMatrix(new Matrix4f().setOrtho(0, w, h, 0, 1000, 21000), VertexSorting.ORTHOGRAPHIC_Z);
        Matrix4fStack modelView = RenderSystem.getModelViewStack();
        modelView.pushMatrix();
        modelView.translation(0, 0, -11000);
        RenderSystem.applyModelViewMatrix();
        GuiGraphics g = new GuiGraphics(mc, mc.renderBuffers().bufferSource());
        p.view.draw(g, mc.font, 0, 0, scale, h);
        g.flush();
        modelView.popMatrix();
        RenderSystem.applyModelViewMatrix();
        RenderSystem.restoreProjectionMatrix();
        mc.getMainRenderTarget().bindWrite(true);
        p.drawn = p.state.version();
    }

    /** Tells the server which walls are in view when that changes, and lets go of old pictures. Every client tick. */
    public static void tick() {
        Minecraft mc = Minecraft.getInstance();
        if (mc.level != level) {
            // Another world, or none: no picture or wall from before applies.
            clear();
            level = mc.level;
        }
        ticks++;
        if (level == null || mc.getConnection() == null || ticks % REPORT_TICKS != 0) return;
        inView.values().removeIf(t -> ticks - t > GRACE_TICKS);
        List<Integer> now = new ArrayList<>(inView.keySet());
        now.sort(Comparator.naturalOrder());
        if (now.size() > MonitorViewPayload.MAX_WALLS) now = now.subList(0, MonitorViewPayload.MAX_WALLS);
        if (!now.equals(reported)) {
            reported = List.copyOf(now);
            mc.getConnection().send(new ServerboundCustomPayloadPacket(new MonitorViewPayload(reported)));
        }
        Set<Integer> old = new HashSet<>();
        pictures.forEach((wall, p) -> {
            if (ticks - p.lastInView > FORGET_TICKS && !inView.containsKey(wall)) old.add(wall);
        });
        for (int wall : old) pictures.remove(wall).release();
    }

    private static void clear() {
        for (Picture p : pictures.values()) p.release();
        pictures.clear();
        inView.clear();
        reported = List.of();
    }
}
