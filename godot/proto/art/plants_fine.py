"""Trees and undergrowth refined for the close-range experiment (docs/phase-3f-close-look.md): plants_fine.png, four
across and eight down. The first five rows hold what plants.png holds in the same places. A tree here grows: a stem,
boughs out of it, twigs out of those, and leaves at their ends, so each has a shape of its own with sky between
its boughs, and no black line goes round it. Run `python3 godot/proto/art/plants_fine.py`."""
import os
import numpy as np
from PIL import Image
import plants as P
from plants import N, BARK, STRAW, PINK

OLIVE = np.array([(30, 38, 26), (46, 57, 33), (66, 78, 41), (90, 101, 51), (117, 124, 64), (143, 145, 82)]) / 255
DEEP = np.array([(24, 34, 27), (36, 50, 34), (52, 68, 42), (72, 88, 51), (95, 108, 62), (120, 130, 78)]) / 255
LIGHT = np.array([(40, 48, 28), (60, 72, 36), (86, 98, 48), (114, 124, 62), (142, 148, 80), (168, 170, 102)]) / 255
ROSE = PINK * (.86, .90, .86) + .02
CEDAR = np.array([(24, 34, 26), (35, 49, 35), (48, 66, 42), (66, 84, 50), (88, 104, 62), (112, 124, 80)]) / 255
GREY = np.array([(52, 46, 42), (80, 72, 64), (108, 98, 86), (136, 126, 112)]) / 255


class Pic(P.Pic):
    def leaf(self, x, y, z, r, pal, lum, rng):
        """A few leaves together: an uneven patch, not a ball."""
        R = int(r + 1.5)
        a = rng.uniform(0, 3.14)
        c, s, f = np.cos(a), np.sin(a), rng.uniform(.62, 1.0)
        for py in range(int(y) - R, int(y) + R + 1):
            for px in range(int(x) - R, int(x) + R + 1):
                if not (0 <= px < N and 0 <= py < N) or z <= self.z[py, px]:
                    continue
                dx, dy = (px - x) / r, (py - y) / r
                u, v = dx * c + dy * s, (dy * c - dx * s) / f
                d = u * u + v * v
                if d > 1 - .55 * rng.random():
                    continue
                v = lum - .10 * dx - .13 * dy + rng.normal() * .045
                self.z[py, px] = z
                self.c[py, px] = pal[int(np.clip(v * len(pal), 0, len(pal) - 1))]
                self.a[py, px] = 1

    def done(self):
        solid = self.a > 0
        # what is lowest and away from the light is a little deeper
        for dy, dx, much in ((-1, 0, .82), (0, -1, .88)):
            edge = solid & ~np.roll(np.roll(solid, dy, 0), dx, 1)
            self.c[edge] *= much
        return np.dstack([self.c, self.a])


def tree(seed, high=100, spread=46, stem=.30, thick=5.0, boughs=6, up=.9, pal=OLIVE, bark=BARK, leaf=(3.2, 5.2), full=1.0, lean=0.0, stems=1,
         flat=.62):
    """high: px. spread: half its width. stem: how much of it is bare. up: how steeply the boughs rise."""
    rng = np.random.default_rng(seed)
    p = Pic()
    ends = []

    def bough(q, a, l, r, deep, z):
        steps = 4
        for k in range(steps):
            a += rng.normal() * .16 + (-np.pi / 2 - a) * .06
            n = (q[0] + np.cos(a) * l / steps, q[1] + np.sin(a) * l / steps * .92)
            p.limb(q, n, r * (1 - k * .12), r * (1 - (k + 1) * .12), -30 + z * .1, rng, bark)
            q = n
            if deep and k >= 1:
                for s in (-1, 1):
                    if rng.random() < .72:
                        bough(q, a + s * rng.uniform(.45, .95), l * rng.uniform(.42, .62), r * .5, deep - 1, z + rng.uniform(-5, 5))
        ends.append((q[0], q[1], z, l))

    for m in range(stems):
        a0 = -np.pi / 2 + lean + (m - (stems - 1) / 2) * .42 + rng.normal() * .05
        q, l = (64 + (m - (stems - 1) / 2) * 3, 126), high * stem
        for k in range(4):
            a0 += rng.normal() * .05
            n = (q[0] + np.cos(a0) * l / 4, q[1] + np.sin(a0) * l / 4)
            p.limb(q, n, thick * (1.30 if k == 0 else 1.06 - .07 * k) / stems ** .5, thick * (1 - .07 * k) / stems ** .5, -20, rng, bark)
            q = n
        for k in range(boughs):
            t = (k + .5) / boughs * 2 - 1 + rng.normal() * .10
            reach = np.hypot(spread * t, high * (1 - stem) * up * (1 - .5 * t * t)) * rng.uniform(.62, .80)
            bough(q, -np.pi / 2 + np.arctan2(spread * t, high * (1 - stem) * up * (1 - .45 * t * t)), reach, thick * .5 / stems ** .5, 2, rng.uniform(-12, 12))
    top, low = min(e[1] for e in ends), max(e[1] for e in ends)
    crown = (64 + sum(e[0] - 64 for e in ends) / len(ends), (top + low) / 2)
    for x, y, z, l in ends:
        # every end carries a spray of leaves, lit by where in the crown it hangs
        size = rng.uniform(6.5, 10.5) * (spread / 46) ** .5
        n = int(15 * full * (size / 8) ** 2)
        tone = rng.normal() * .035
        for _ in range(n):
            a, d = rng.uniform(0, 6.28), rng.random() ** .5
            u, v = np.cos(a) * d * size, np.sin(a) * d * size * flat
            X, Y = x + u, y + v
            light = .40 - .20 * (Y - crown[1]) / max(8, (low - top) / 2) - .10 * (X - crown[0]) / spread - .13 * v / size + tone
            p.leaf(X, Y, z - v * .7 + rng.random() * 4, rng.uniform(*leaf), pal, light, rng)
    got = p.done()
    if got[:, (0, -1), 3].any() or got[0, :, 3].any():
        # (it has grown out of its frame: a narrower one)
        return tree(seed, high * .98, spread * .93, stem, thick, boughs, up, pal, bark, leaf, full, lean * .8, stems, flat)
    return got


def cedar(seed, tall=96, wide=20, gaps=.3):
    """A Texas cedar: ragged, darker inside, its boughs in uneven tiers."""
    rng = np.random.default_rng(seed)
    p = Pic()
    p.limb((64, 126), (64 + rng.normal(), 126 - tall * .5), 2.6, 1.6, -9, rng, GREY)
    tiers = [(t, rng.uniform(.72, 1.15), rng.uniform(-.2, .2)) for t in np.linspace(.03, .97, 13)]
    for t, w, off in tiers:
        half = (wide * (1 - t) ** .8 + 1.5) * w
        for s in np.linspace(-1, 1, int(half * 1.5) + 2):
            if rng.random() < gaps * abs(s):
                continue
            x, y = 64 + (s + off * .4) * half, 118 - t * tall + abs(s) * 5 + rng.normal() * 1.4
            for _ in range(3):
                p.leaf(x + rng.normal() * 1.5, y + rng.normal() * 1.8, 10 * (1 - abs(s)) + t * 6 + rng.random() * 4, rng.uniform(2.2, 3.8), CEDAR,
                       .27 + .20 * t - .17 * s + rng.normal() * .04, rng)
    return p.done()


def bare(seed):
    rng = np.random.default_rng(seed)
    p = Pic()

    def grow(x, y, a, l, r):
        q = (x + np.cos(a) * l, y + np.sin(a) * l)
        p.limb((x, y), q, r, r * .7, 0, rng, GREY * .9)
        if r > .45 and l > 5:
            for s in (-1, 1):
                grow(q[0], q[1], a + s * rng.uniform(.18, .75), l * rng.uniform(.52, .86), r * rng.uniform(.55, .75))
    grow(64, 126, -np.pi / 2 + .05, 32, 4.4)
    return p.done()


def bush(seed, w=30, h=20, pal=OLIVE, spots=None, many=130, square=False):
    rng = np.random.default_rng(seed)
    p = Pic()
    heads = [(rng.uniform(-.7, .7) * w, rng.uniform(.25, .8) * h) for _ in range(5)]
    for _ in range(many):
        if square:
            x, y = 64 + rng.uniform(-w, w), 123 - rng.uniform(0, h) - 1.5 * np.sin(rng.uniform(0, 6))
        else:
            cx, cy = heads[rng.integers(5)]
            a, d = rng.uniform(0, 6.28), rng.random() ** .5
            x, y = 64 + cx + np.cos(a) * d * w * .42, min(123, 123 - cy - np.sin(a) * d * h * .42)
        p.leaf(x, y, (y - 100) * .5 + rng.random() * 9, rng.uniform(2.2, 4.4), pal, .22 + .32 * (123 - y) / h - .10 * (x - 64) / w + rng.normal() * .05, rng)
    if spots:
        for _ in range(34):
            x, y = int(rng.uniform(64 - w, 64 + w)), int(rng.uniform(121 - h, 121))
            if p.a[y, x]:
                p.c[y, x] = np.array(spots) / 255 * rng.uniform(.8, 1.05)
    return p.done()


def rows(seed, kind):
    """A bed of a kitchen garden, seen along it."""
    rng = np.random.default_rng(seed)
    p = Pic()
    for k in range(9):
        x = 64 + (k - 4) * 11.5 + rng.normal() * 1.2
        if rng.random() < .10:
            continue
        if kind == "greens":
            for _ in range(8):
                p.leaf(x + rng.normal() * 3, 121 - rng.random() * 8, rng.random() * 9, rng.uniform(2.2, 3.6), LIGHT, .42 + rng.normal() * .10, rng)
        elif kind == "stakes":
            p.limb((x, 125), (x + rng.normal(), 92), .8, .8, 0, rng, GREY)
            for _ in range(16):
                y = 122 - rng.random() * 27
                p.leaf(x + rng.normal() * 2.6, y, rng.random() * 9, rng.uniform(1.8, 3.2), DEEP, .36 + .012 * (122 - y) + rng.normal() * .08, rng)
            for _ in range(4):
                a, b = int(x + rng.normal() * 3), int(118 - rng.random() * 18)
                p.c[b:b + 2, a:a + 2], p.a[b:b + 2, a:a + 2] = (.68, .22, .16), 1
        else:
            l = rng.uniform(40, 56)
            p.limb((x, 125), (x + rng.normal() * 2, 125 - l), 1.0, .8, 0, rng, LIGHT[1:5])
            for t in np.linspace(.15, .95, 7):
                s, r = rng.choice((-1, 1)), rng.uniform(7, 12)
                for q in range(int(r)):
                    a, b = int(x + s * q), int(125 - l * t - q * .8 + q * q * .11)
                    if 0 <= a < N:
                        p.c[b:b + 2, a], p.a[b:b + 2, a] = LIGHT[3 - (q > r * .6)], 1
    return p.done()


def main():
    alive = [
        # two live oaks, a pecan, a young elm
        tree(1, 92, 43, .20, 6.4, 7, .62, DEEP, full=1.15), tree(2, 104, 37, .26, 5.4, 6, .86, OLIVE), tree(3, 88, 44, .22, 7.0, 7, .60, OLIVE, full=1.1),
        tree(4, 84, 26, .30, 3.2, 5, .95, LIGHT, leaf=(2.6, 4.2)),
        cedar(5), cedar(6, 80, 25, .4), tree(7, 78, 27, .26, 2.4, 5, .9, ROSE, GREY, (2.4, 3.8), .85, stems=3), bare(8),
        bush(9), bush(10, 24, 26, DEEP), bush(11, 28, 18, DEEP, (190, 98, 108)), bush(12, 38, 14, LIGHT),
        P.tuft(13, STRAW * .94), np.dstack([(q := P.tuft(14, OLIVE[1:], 19, 16, 60))[..., :3], q[..., 3]]), P.tuft(15, OLIVE[1:], 18, 18, 50, (92, 98, 176)),
        P.cactus(16),
        P.rank(17), P.rank(18, seeds=.35), P.rank(19, 170, stalks=5), P.rank(20, 200, 56, 40, .1),
        # more trees: a tall pecan, a leaning mesquite, a post oak with gaps, a round elm
        tree(21, 112, 35, .34, 5.0, 6, .95, OLIVE, GREY, (2.8, 4.6), .85), tree(22, 70, 36, .22, 3.4, 5, .60, LIGHT, BARK, (2.2, 3.4), .55, .14, 2, .5),
        tree(23, 98, 37, .24, 5.6, 5, .8, DEEP, GREY, (3.0, 4.6), .62, -.08), tree(24, 90, 36, .27, 4.4, 7, .84, LIGHT, BARK, (3, 5), 1.1),
        # a clipped hedge, a rose, and beds of a kitchen garden
        bush(25, 52, 26, DEEP, many=420, square=True), bush(26, 18, 26, OLIVE, (196, 84, 84), 90), rows(27, "greens"), rows(28, "stakes"),
        rows(29, "corn"), bush(30, 46, 30, OLIVE, many=230), tree(31, 60, 20, .24, 2.0, 4, .9, LIGHT, GREY, (2.2, 3.6), .8), bush(32, 16, 12, LIGHT, (206, 180, 90), 60)]
    for n, a in enumerate(alive):
        assert n < 24 and n > 14 or not a[:, (0, -1), 3].any(), f"cut off: {n}"
    pic = np.concatenate([np.concatenate(alive[k:k + 4], 1) for k in range(0, 32, 4)], 0)
    # color under the clear parts: of the nearest leaf
    c, a = pic[..., :3].copy(), pic[..., 3] > 0
    for _ in range(6):
        for dy, dx in ((1, 0), (-1, 0), (0, 1), (0, -1)):
            m = ~a & np.roll(np.roll(a, dy, 0), dx, 1)
            c[m] = np.roll(np.roll(c, dy, 0), dx, 1)[m]
            a |= m
    pic[..., :3] = c
    Image.fromarray((np.clip(pic, 0, 1) * 255).astype(np.uint8), "RGBA").save(os.path.join(P.HERE, "..", "plants_fine.png"))


if __name__ == "__main__":
    main()
