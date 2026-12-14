import keys
import math
import screen
import time
from events import poll

W, H = screen.width, screen.height
CX, CY = W / 2, H / 2
S = H / 72
FRAME = 1 / 20
TAU = math.tau
sin, cos = math.sin, math.cos

seed = (time.time_ns() & 0xFFFFFFFF) or 1


def rand():
    global seed
    x = seed
    x ^= (x << 13) & 0xFFFFFFFF
    x ^= x >> 17
    x ^= (x << 5) & 0xFFFFFFFF
    seed = x
    return x / 4294967296


def clamp(v):
    return 0 if v < 0 else 255 if v > 255 else int(v)


def rgb(r, g, b):
    return (clamp(r) << 16) | (clamp(g) << 8) | clamp(b)


def hsv(h, s, v):
    h = (h % 1.0) * 6
    i = int(h)
    f = h - i
    p, q, t = v * (1 - s), v * (1 - f * s), v * (1 - (1 - f) * s)
    r, g, b = [(v, t, p), (q, v, p), (p, v, t), (p, q, v), (t, p, v), (v, p, q)][i % 6]
    return rgb(r * 255, g * 255, b * 255)


def px(n):
    return max(1, int(n * S))


class Quit(Exception):
    pass


def end_frame(started):
    e = poll()
    while e is not None:
        if e.name == "key" and e.key == keys.Q:
            raise Quit()
        e = poll()
    time.sleep(max(0.0, FRAME - (time.monotonic() - started)))


def play(scene, seconds):
    start = time.monotonic()
    while True:
        now = time.monotonic()
        t = now - start
        if t >= seconds:
            return
        fade = max(0.0, min(1.0, t / 0.7, (seconds - t) / 0.7))
        scene.draw(t, fade, seconds)
        end_frame(now)


def glitch(frames):
    for _ in range(frames):
        now = time.monotonic()
        screen.clear(0)
        for _ in range(8 + int(rand() * 10)):
            y = int(rand() * H)
            x = int(rand() * W * 0.5) - W // 4
            screen.rect(x, y, int(W * (0.3 + rand() * 0.9)), px(1 + rand() * 3), hsv(rand(), 0.6, 0.3 + rand() * 0.7))
        end_frame(now)


class Awakening:
    def draw(self, t, fade, length):
        screen.clear(0)
        if t < 2.2:
            if int(t * 3) % 2 == 0:
                screen.rect(int(CX) - px(1), int(CY) - px(2), px(2), px(4), rgb(210, 210, 210))
            return
        k = t - 2.2
        for ring in range(4):
            r = k * 26 * S - ring * 9 * S
            if r <= 0:
                continue
            bright = max(0.0, 1 - r / (W * 0.7)) * fade
            colour = hsv(0.55 + ring * 0.06 + k * 0.05, 0.6, bright)
            for i in range(48):
                a = i / 48 * TAU + ring * 0.3 + k * 0.4
                screen.rect(int(CX + cos(a) * r), int(CY + sin(a) * r * 0.9), px(1), px(1), colour)
        pulse = (1 + sin(k * 6)) / 2
        size = px(2 + pulse * 2)
        screen.rect(int(CX - size / 2), int(CY - size / 2), size, size, hsv(0.55, 0.3, fade))


class Warp:
    def __init__(self):
        self.stars = [self.star(0.2 + rand() * 3) for _ in range(140)]

    def star(self, z):
        a = rand() * TAU
        d = 0.05 + rand()
        return [cos(a) * d, sin(a) * d, z]

    def draw(self, t, fade, length):
        if length - t < 0.45:
            k = (length - t) / 0.45
            screen.clear(rgb(255 * (1 - k), 255 * (1 - k), 255 * (1 - k)))
            return
        screen.clear(0)
        speed = 0.02 + t * t * 0.012
        f = W * 0.35
        dot = px(1)
        for i in range(len(self.stars)):
            s = self.stars[i]
            z0 = s[2]
            s[2] -= speed
            if s[2] <= 0.05:
                self.stars[i] = self.star(3.0)
                continue
            x0, y0 = CX + s[0] / z0 * f, CY + s[1] / z0 * f
            x1, y1 = CX + s[0] / s[2] * f, CY + s[1] / s[2] * f
            bright = min(1.0, (3.2 - s[2]) / 3) * fade
            colour = hsv(0.6 - bright * 0.08, 0.35 * (1 - bright), bright)
            steps = min(4, 1 + int(math.hypot(x1 - x0, y1 - y0) / dot))
            for j in range(steps):
                m = j / steps
                screen.rect(int(x0 + (x1 - x0) * m), int(y0 + (y1 - y0) * m), dot, dot, colour)


class Form:
    def __init__(self):
        self.points = []
        n = 220
        for i in range(n):
            u = i / n * TAU
            r = 0.55 + 0.25 * cos(3 * u)
            self.points.append((r * cos(2 * u), r * sin(2 * u), 0.3 * sin(3 * u), i / n))

    def draw(self, t, fade, length):
        screen.clear(0)
        ca, sa = cos(t * 0.7), sin(t * 0.7)
        cb, sb = cos(t * 0.45), sin(t * 0.45)
        scale = min(W, H) * 0.75 * (0.9 + 0.1 * sin(t * 0.8))
        drawn = []
        for x, y, z, h in self.points:
            y, z = y * ca - z * sa, y * sa + z * ca
            x, z = x * cb + z * sb, z * cb - x * sb
            near = 1 / (2.2 - z)
            drawn.append((z, CX + x * scale * near, CY + y * scale * near, h))
        drawn.sort()
        for z, x, y, h in drawn:
            depth = (z + 0.8) / 1.6
            size = px(1 + depth * 1.6)
            screen.rect(int(x - size / 2), int(y - size / 2), size, size, hsv(h + t * 0.05, 0.75, (0.2 + 0.8 * depth) * fade))


class Tunnel:
    def __init__(self):
        self.cell = max(2, W // 64)
        self.cols = (W + self.cell - 1) // self.cell
        self.rows = (H + self.cell - 1) // self.cell
        self.depth = []
        self.turn = []
        self.light = []
        for row in range(self.rows):
            for col in range(self.cols):
                dx = (col + 0.5) * self.cell - CX
                dy = (row + 0.5) * self.cell - CY
                d = math.hypot(dx, dy) + 0.5
                self.depth.append(int(24 * H / d))
                self.turn.append(int(math.atan2(dy, dx) / TAU * 64) & 63)
                self.light.append(min(1.0, d / (H * 0.55)))
        self.strips = []
        for level in range(8):
            row = []
            for i in range(64):
                a = i / 64 * TAU
                k = level / 7
                colour = (40 + 40 * sin(a), 90 + 80 * sin(a + 1.4), 160 + 90 * sin(a + 2.8))
                row.append((clamp(colour[0] * k), clamp(colour[1] * k), clamp(colour[2] * k)) * self.cell)
            self.strips.append(row)

    def draw(self, t, fade, length):
        u0 = int(t * 48)
        v0 = int(t * 10)
        cell, cols = self.cell, self.cols
        depth, turn, light, strips = self.depth, self.turn, self.light, self.strips
        i = 0
        for row in range(self.rows):
            values = []
            for col in range(cols):
                u = depth[i] + u0
                v = turn[i] + v0
                level = int(light[i] * fade * (7 if ((u >> 3) ^ (v >> 3)) & 1 else 4))
                values.extend(strips[level][(u + v * 2) & 63])
                i += 1
            top = row * cell
            rows = min(cell, H - top)
            if rows > 0:
                screen.blit(0, top, W, rows, bytes(values[:W * 3]) * rows)


class Sigil:
    def __init__(self):
        r = min(W, H) * 0.36
        corners = [(CX + cos(a) * r, CY - sin(a) * r) for a in
                   (math.pi / 2, math.pi / 6, -math.pi / 6, -math.pi / 2, 7 * math.pi / 6, 5 * math.pi / 6)]
        centre = (CX, CY)
        edges = [(corners[i], corners[(i + 1) % 6]) for i in range(6)]
        edges += [(centre, corners[1]), (centre, corners[3]), (centre, corners[5])]
        n = 216
        per = n // len(edges)
        self.targets = []
        for a, b in edges:
            for j in range(per):
                m = j / per
                self.targets.append((a[0] + (b[0] - a[0]) * m, a[1] + (b[1] - a[1]) * m))
        self.p = []
        for _ in self.targets:
            a = rand() * TAU
            d = (0.2 + rand() * 0.8) * max(W, H) * 0.6
            self.p.append([CX + cos(a) * d, CY + sin(a) * d, 0.0, 0.0])

    def draw(self, t, fade, length):
        screen.clear(0)
        dot = px(1)
        burst = t > length - 1.6
        for i in range(len(self.p)):
            p = self.p[i]
            tx, ty = self.targets[i]
            dx, dy = p[0] - CX, p[1] - CY
            if burst:
                d = math.hypot(dx, dy) + 0.01
                p[2] += dx / d * 0.6 * S
                p[3] += dy / d * 0.6 * S
            elif t < 3:
                p[2] += -dy * 0.004 - dx * 0.002
                p[3] += dx * 0.004 - dy * 0.002
            else:
                pull = min(1.0, (t - 3) / 2) * 0.08
                p[2] += (tx - p[0]) * pull
                p[3] += (ty - p[1]) * pull
            p[2] *= 0.86
            p[3] *= 0.86
            p[0] += p[2]
            p[1] += p[3]
            glow = 0.55 + 0.45 * sin(t * 4 - i * 0.12)
            screen.rect(int(p[0]), int(p[1]), dot, dot, hsv(0.52 + 0.08 * sin(i * 0.05 + t), 0.5, glow * fade))


class Return:
    def draw(self, t, fade, length):
        screen.clear(0)
        if int(t * 3) % 2 == 0:
            screen.rect(px(3), H - px(7), px(2), px(4), rgb(210, 210, 210))


def main():
    while True:
        play(Awakening(), 7)
        glitch(4)
        play(Warp(), 6.5)
        play(Form(), 10)
        glitch(3)
        play(Tunnel(), 9)
        glitch(3)
        play(Sigil(), 10)
        play(Return(), 3)


try:
    main()
except (Quit, KeyboardInterrupt):
    pass
finally:
    screen.clear()
