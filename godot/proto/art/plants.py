"""Trees and undergrowth of the 3F prototype: plants.png, four across and five down, each 128 px square, standing
on the bottom edge. Crowns are heaps of leaf clumps, lit from the upper left.
Run `python3 godot/proto/art/plants.py`."""
import os
import numpy as np
from PIL import Image

HERE = os.path.dirname(os.path.abspath(__file__))
N = 128
GREEN = np.array([(24, 34, 26), (40, 54, 32), (62, 78, 38), (90, 104, 46), (124, 134, 60), (160, 164, 84)]) / 255
PINE = np.array([(20, 32, 30), (30, 48, 40), (44, 66, 48), (62, 86, 56), (86, 108, 68), (112, 130, 84)]) / 255
BARK = np.array([(40, 30, 26), (66, 50, 40), (94, 74, 58), (122, 98, 78)]) / 255
PINK = np.array([(58, 34, 56), (96, 56, 84), (140, 84, 120), (178, 116, 152), (208, 152, 180), (230, 188, 204)]) / 255
STRAW = np.array([(70, 58, 36), (104, 88, 52), (138, 118, 70), (170, 148, 90), (196, 176, 114), (214, 198, 140)]) / 255


class Pic:
    def __init__(self):
        self.c = np.zeros((N, N, 3))
        self.a = np.zeros((N, N))
        self.z = np.full((N, N), -1e9)

    def clump(self, x, y, z, r, pal, lum, rng):
        """A round of leaves: ragged, lighter up and to the left."""
        R = int(r + 2)
        for py in range(int(y) - R, int(y) + R + 1):
            for px in range(int(x) - R, int(x) + R + 1):
                if not (0 <= px < N and 0 <= py < N):
                    continue
                dx, dy = (px - x) / r, (py - y) / r
                d = dx * dx + dy * dy
                if d > 1 - .5 * rng.random():
                    continue
                h = z + r * (1 - d) ** .5
                if h <= self.z[py, px]:
                    continue
                n = (-dx * .55 - dy * .75 + (max(0, 1 - d)) ** .5 * .45)
                v = lum + .30 * n + rng.normal() * .055
                self.z[py, px] = h
                self.c[py, px] = pal[int(np.clip(v * len(pal), 0, len(pal) - 1))]
                self.a[py, px] = 1

    def limb(self, p, q, r0, r1, z, rng, pal=BARK):
        n = int(max(abs(q[0] - p[0]), abs(q[1] - p[1])) * 1.5) + 2
        for t in np.linspace(0, 1, n):
            x, y, r = p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t, r0 + (r1 - r0) * t
            for px in range(int(x - r), int(x + r) + 1):
                py = int(y)
                if 0 <= px < N and 0 <= py < N and z > self.z[py, px]:
                    v = .62 - .5 * (px - x) / max(r, .6) * .8 + rng.normal() * .12
                    self.c[py, px] = pal[int(np.clip(v * len(pal), 0, len(pal) - 1))]
                    self.a[py, px] = 1
                    self.z[py, px] = z

    def done(self):
        solid = self.a > 0
        ring = np.zeros_like(solid)
        for dy, dx in ((1, 0), (-1, 0), (0, 1), (0, -1)):
            ring |= np.roll(np.roll(solid, dy, 0), dx, 1) & ~solid
        self.c[ring] = (.075, .085, .08)
        self.a[ring] = 1
        return np.dstack([self.c, self.a])


def oak(seed, wide=54, tall=40, base=70, trunk=5.0, pal=GREEN, dense=1.0, r=(5, 9)):
    rng = np.random.default_rng(seed)
    p = Pic()
    cx = 64
    top = base - tall * .2
    p.limb((cx, 126), (cx + rng.normal() * 2, base), trunk * 1.25, trunk * .8, 0, rng)
    for k in range(5):
        a = -np.pi * (k + .6) / 5.2
        p.limb((cx, base + 8), (cx + np.cos(a) * wide * .7, base + np.sin(a) * tall * .8), trunk * .55, 1.2, 1, rng)
    lobes = [(cx + rng.uniform(-.62, .62) * wide, base - rng.uniform(.0, .95) * tall, rng.uniform(.34, .5) * wide) for _ in range(9)]
    lobes += [(cx, base - tall * .55, wide * .55), (cx - wide * .5, base - tall * .25, wide * .4), (cx + wide * .5, base - tall * .3, wide * .4)]
    for lx, ly, lr in lobes:
        for _ in range(int(34 * dense * (lr / 20) ** 2)):
            a, d = rng.uniform(0, 6.28), rng.random() ** .5
            x, y = lx + np.cos(a) * d * lr, ly + np.sin(a) * d * lr * .72
            up = (base + 8 - y) / (tall * 1.5)
            left = (cx - x) / wide
            lum = .22 + .36 * up + .11 * left + .12 * (1 - d) - .10 * (np.sin(a) * d)
            p.clump(x, y, 20 * (1 - d) + 8 * rng.random() - abs(x - cx) * .1, rng.uniform(*r), pal, lum, rng)
    return p.done()


def cedar(seed, tall=96, wide=22):
    rng = np.random.default_rng(seed)
    p = Pic()
    p.limb((64, 126), (64, 126 - tall * .3), 3, 2, 0, rng)
    for k in range(230):
        t = rng.random() ** .8
        y = 118 - t * tall
        half = wide * (1 - t) ** .75 + 2
        d = rng.uniform(-1, 1)
        p.clump(64 + d * half, y + abs(d) * 5, 10 * (1 - abs(d)) + rng.random() * 5, rng.uniform(3, 5.5), PINE, .26 + .24 * t - .20 * d + .06 * (1 - abs(d)), rng)
    return p.done()


def bush(seed, w=30, h=20, pal=GREEN, spots=None):
    rng = np.random.default_rng(seed)
    p = Pic()
    for _ in range(60):
        a, d = rng.uniform(0, np.pi), rng.random() ** .5
        x, y = 64 + np.cos(a) * d * w, 120 - np.sin(a) * d * h
        p.clump(x, y, 10 * (1 - d) + rng.random() * 5, rng.uniform(3.5, 6), pal, .24 + .34 * (120 - y) / h - .10 * np.cos(a) * d, rng)
    if spots:
        for _ in range(38):
            x, y = int(rng.uniform(64 - w, 64 + w)), int(rng.uniform(118 - h, 120))
            if p.a[y, x]:
                p.c[y, x] = np.array(spots) / 255
                p.c[y - 1, x] = np.clip(np.array(spots) / 255 * 1.25, 0, 1)
    return p.done()


def bare(seed):
    rng = np.random.default_rng(seed)
    p = Pic()

    def grow(x, y, a, l, r):
        q = (x + np.cos(a) * l, y + np.sin(a) * l)
        p.limb((x, y), q, r, r * .7, 0, rng)
        if r > .5 and l > 5:
            for s in (-1, 1):
                grow(q[0], q[1], a + s * rng.uniform(.25, .65), l * rng.uniform(.62, .84), r * .66)
    grow(64, 126, -np.pi / 2, 34, 5)
    return p.done()


def tuft(seed, pal, w=16, h=22, n=44, flower=None):
    rng = np.random.default_rng(seed)
    p = Pic()
    for _ in range(n):
        x = 64 + rng.uniform(-w, w)
        lean, l = rng.normal() * .35, rng.uniform(.5, 1) * h
        for t in np.linspace(0, 1, int(l * 1.4)):
            px, py = int(x + lean * t * t * l), int(125 - t * l)
            if 0 <= px < N:
                p.c[py, px] = pal[int(np.clip((.25 + .6 * t + rng.normal() * .08) * len(pal), 0, len(pal) - 1))]
                p.a[py, px] = 1
        if flower and rng.random() < .5:
            for dy in range(5):
                p.c[py + dy, max(0, px - (dy % 2)):px + 1] = np.array(flower) / 255 * (1.15 - .1 * dy)
                p.a[py + dy, max(0, px - (dy % 2)):px + 1] = 1
    return p.done() if w > 20 else np.dstack([p.c, p.a])


def rank(seed, n=230, w=50, h=62, seeds=0.0, stalks=0):
    """Grass nobody has mown for weeks: tall, uneven, thin at its edges, some of it gone to seed."""
    rng = np.random.default_rng(seed)
    p = Pic()
    blades = [(rng.normal() * .42, rng.random()) for _ in range(n)]
    for u, back in sorted(blades, key=lambda b: -b[1]):
        x, foot = 64 + np.clip(u, -1, 1) * w, 126 - back * 9
        l = h * rng.uniform(.45, 1) * (1 - .55 * min(abs(u), 1))
        bend = rng.normal() * .30 + u * .25
        dry = rng.random() < .30
        pal = GREEN[1:] * (.92, .98, .9) if not dry else STRAW * (.80, .84, .72)
        for t in np.linspace(0, 1, int(l * 1.5) + 2):
            px, py = int(x + bend * t * t * l), int(foot - t * l * (1 - .18 * abs(bend) * t))
            if not (0 <= px < N and 0 <= py < N):
                continue
            c = pal[int(np.clip((.20 + .50 * t - .14 * back + rng.normal() * .05) * len(pal), 0, len(pal) - 1))]
            for q in (px, px + 1) if t < .45 else (px,):
                if q < N:
                    p.c[py, q], p.a[py, q] = c, 1
        if rng.random() < seeds:
            for k in range(7):
                q = min(N - 1, px + (k % 2))
                p.c[max(0, py - 3 + k), q], p.a[max(0, py - 3 + k), q] = STRAW[3 + k % 2], 1
    for _ in range(stalks):
        # tall weeds among it, with leaves on both sides
        x, l, bend = 64 + rng.uniform(-w, w) * .7, h * rng.uniform(1.0, 1.35), rng.normal() * .12
        for t in np.linspace(0, 1, int(l * 1.4)):
            px, py = int(x + bend * t * t * l), int(124 - t * l)
            p.c[py, px], p.a[py, px] = GREEN[2], 1
            if t > .2 and int(t * l) % 5 == 0:
                s, r = (1 if int(t * l) % 10 else -1), int(9 * (1.2 - t))
                for k in range(1, r + 1):
                    for d in (0, 1):
                        if 0 <= px + s * k < N:
                            p.c[py - k // 2 + d, px + s * k], p.a[py - k // 2 + d, px + s * k] = GREEN[3 - d], 1
    return np.dstack([p.c, p.a])


def cactus(seed):
    rng = np.random.default_rng(seed)
    p = Pic()
    for x, y, r in ((64, 114, 9), (54, 102, 8), (73, 101, 8), (62, 92, 8), (48, 91, 6), (80, 89, 6), (68, 82, 6)):
        p.clump(x, y, 130 - y, r, np.array([(30, 48, 38), (52, 78, 54), (78, 106, 68), (108, 134, 84)]) / 255, .45, rng)
    return p.done()


if __name__ == "__main__":
    alive = [oak(1, 54, 52, 92, 5.5), oak(2, 47, 58, 88, 5), oak(3, 58, 46, 96, 7), oak(4, 34, 52, 88, 3.6, r=(4, 7)),
             cedar(5), cedar(6, 78, 26), oak(7, 34, 44, 90, 2.4, PINK, r=(4, 6)), bare(8),
             bush(9), bush(10, 24, 26), bush(11, 28, 18, spots=(206, 96, 110)), bush(12, 38, 14),
             tuft(13, STRAW), tuft(14, GREEN[1:], 20, 16, 60), tuft(15, GREEN[1:], 18, 18, 50, (84, 92, 190)), cactus(16),
             rank(17), rank(18, seeds=.35), rank(19, 170, stalks=5), rank(20, 200, 56, 40, .1)]
    rows = [np.concatenate(alive[k:k + 4], 1) for k in range(0, len(alive), 4)]
    pic = np.concatenate(rows, 0)
    # color under the clear parts, so that a smaller copy does not go dark at the edges
    Image.fromarray((np.clip(pic, 0, 1) * 255).astype(np.uint8), "RGBA").save(os.path.join(HERE, "..", "plants.png"))
