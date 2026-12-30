"""The surfaces and openings of Phase 5 (docs/phase-5a.md): the same layers in the same order as surfaces.py
makes them, 128 px instead of 64, and as an old place has them: mended, stained, rusted, faded.
Run `python3 godot/proto/art/surfaces_era.py`; the pictures are kept in the repository.

surfaces_era.png, openings_era.png, glass_era.png: columns of 128 px squares (4 m of a surface, a bay of 3 m).
"""
import os
import numpy as np
from PIL import Image, ImageDraw, ImageFont, ImageFilter

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "..")
N = 128
Y, X = np.mgrid[0:N, 0:N]


def rnd(seed):
    return np.random.default_rng(seed)


def soft(seed, base):
    """Seamless noise, -1 to 1, `base` waves to the side."""
    r = rnd(seed).random((base, base)) * 2 - 1
    y, x = Y * base / N, X * base / N
    i, j = y.astype(int), x.astype(int)
    f, g = y - i, x - j
    f, g = f * f * (3 - 2 * f), g * g * (3 - 2 * g)
    a = lambda p, q: r[p % base, q % base]
    return (a(i, j) * (1 - f) + a(i + 1, j) * f) * (1 - g) + (a(i, j + 1) * (1 - f) + a(i + 1, j + 1) * f) * g


def fbm(seed, base=4, n=5, fall=.55):
    v, k, s = 0, 1.0, 0
    for o in range(n):
        if base * 2 ** o > N:
            break
        v = v + soft(seed * 31 + o, base * 2 ** o) * k
        s += k
        k *= fall
    return v / s


def grit(seed, amp):
    return (rnd(seed).random((N, N)) - .5) * amp


def step(v, a, b):
    t = np.clip((v - a) / (b - a), 0, 1)
    return t * t * (3 - 2 * t)


def mix(a, b, t):
    if np.ndim(t) == 2 and (np.ndim(a) == 3 or np.ndim(b) in (1, 3)):
        t = t[..., None]
    return a * (1 - t) + b * t


def rgb(v, tint=(1, 1, 1)):
    return np.stack([v * t for t in tint], -1)


def crack(v, seed, n, long, how=.5):
    r = rnd(seed)
    for _ in range(n):
        x, y, a = r.random() * N, r.random() * N, r.random() * 6.28
        for k in range(long):
            a += r.normal() * .42
            x, y = x + np.cos(a), y + np.sin(a)
            v[int(y) % N, int(x) % N] *= how
            if r.random() < .3:
                v[int(y + 1) % N, int(x) % N] *= (1 + how) / 2
    return v


RUST = np.array([.62, .36, .20])
SOOT = np.array([.34, .32, .30])
old = np.asarray(Image.open(os.path.join(OUT, "surfaces.png")).convert("RGB")).astype(float) / 255
old = [old[k * 64:(k + 1) * 64] for k in range(len(old) // 64)]
S = {}


def tiles(h, w, shift, seed, amp):
    """Courses h px high of pieces w px wide: their tone, how far from the edge (px), which."""
    row = Y // h
    bx = (X + row * shift) % N
    which = (bx // w) * 53 + row * 131
    tone = rnd(seed).random(1 << 15)[which] * 2 - 1
    e = np.minimum(np.minimum(Y % h, h - 1 - Y % h), np.minimum(bx % w, w - 1 - bx % w))
    return tone * amp, e, which


# 0 clapboard: boards 11 cm.. of 8 px here, peeled in places down to gray wood
v = .90 + fbm(1, 4) * .10 + grit(2, .05)
b = Y % 8
v = v - (b == 7) * .34 - (b == 6) * .10 + (b == 0) * .06
v[(X == (Y // 8 * 47) % N)] *= .78
peel = step(fbm(3, 8, 4) + .35 * soft(4, 4), .30, .44)
wood = rgb(.58 + grit(5, .10) + np.kron(rnd(6).random((N, 16)), np.ones((1, 8))) * .10, (1, .93, .84)) * np.where(b == 7, .6, 1)[..., None]
c = mix(rgb(v), wood, peel * .85)
S[0] = c * (1 - .13 * step(fbm(7, 4), .1, .6))[..., None]
# 1 brick: courses of 8 px (25 cm drawn as 2 real ones), mortar washed out, some bricks burnt dark, lime
tone, e, which = tiles(8, 16, 8, 11, .20)
v = .74 + tone + fbm(12, 8, 4) * .16 + grit(13, .10)
v = np.where(rnd(14).random(1 << 15)[which] < .08, v * .62, v)
v = v - (Y % 8 == 6) * .10
c = rgb(v, (1, .97, .94))
c = np.where((e == 0)[..., None] & ((Y % 8 == 7) | ((X + Y // 8 * 8) % 16 == 15))[..., None], rgb(.50 + grit(15, .10) + soft(16, 8) * .08, (1, .98, .95)), c)
lime = step(fbm(17, 3, 5), .22, .60)
c = mix(c, np.array([.80, .77, .73]), lime * .25)
S[1] = c * (1 - .30 * step(fbm(18, 4, 5), .05, .6))[..., None]
# 2 stucco, patched and cracked
v = .86 + fbm(21, 4) * .13 + grit(22, .07)
v = crack(v, 23, 4, 60, .62)
S[2] = rgb(v) * (1 - .20 * step(fbm(24, 3), .1, .5))[..., None]
# 3 corrugated metal, rust from its seams
v = .80 + .15 * np.sin(X * np.pi / 4) + fbm(31, 4) * .07 + grit(32, .03)
v = v - (Y % 64 == 63) * .3 + (Y % 64 == 0) * .08
rust = step(fbm(33, 6, 5) + .35 * step((Y % 64) / 64, .55, 1), .28, .62)
S[3] = mix(rgb(v), RUST * (.75 + .3 * (v - .6))[..., None], rust * .85)
# 4 limestone blocks
tone, e, which = tiles(16, 32, 16, 41, .09)
v = .82 + tone + fbm(42, 8) * .13 + grit(43, .08)
v = np.where(e == 0, .52, np.where((e == 1) & (Y % 16 < 3), v * 1.07, v))
S[4] = rgb(v) * (1 - .22 * step(fbm(44, 4), .1, .55))[..., None]
# 5 upright boards, weathered: grain, knots, nails
k = X // 8
v = .72 + rnd(51).random(16)[k] * .20 + np.kron(rnd(52).random((8, N)), np.ones((16, 1))) * .16 + fbm(53, 4) * .10 + grit(54, .06)
v = np.where(X % 8 == 7, .30, v)
v[(Y % 64 == 5) & (X % 8 == 3)] = .35
S[5] = rgb(v, (1, .97, .92))
# 6 shingles, curled, some gone
tone, e, which = tiles(8, 11, 5, 61, .15)
v = .70 + tone + fbm(62, 4) * .12 + grit(63, .14)
v = np.where(Y % 8 == 7, v * .55, np.where(Y % 8 == 0, v * 1.10, v))
v = np.where(((X + Y // 8 * 5) % N) % 11 == 10, v * .74, v)
v = np.where(rnd(64).random(1 << 15)[which] < .035, v * .52, v)
S[6] = rgb(v) * (1 - .22 * step(fbm(65, 3), .1, .6))[..., None]
# 7 standing seams, rusted
v = .82 + fbm(71, 4) * .10 + grit(72, .03)
v = np.where(X % 16 == 15, .48, np.where(X % 16 == 0, 1.0, v))
S[7] = mix(rgb(v), RUST * .9, step(fbm(73, 4, 6), .22, .60) * .7)
# 8 tar and gravel: ponds that dried, patches, seams
v = .72 + fbm(81, 3) * .16 + grit(82, .17)
v = np.where(X % 64 < 2, v * .8, v)
ring = np.abs(fbm(83, 3, 4) - .15)
v = v * (1 - .28 * (1 - step(ring, .0, .05)))
S[8] = rgb(v, (1, .985, .96))
# 9 grass, 10 dry pasture: tufts that have a light and a dark side
for n, seed, dry in ((9, 91, .35), (10, 101, .8)):
    v = .66 + fbm(seed, 4) * .20 + grit(seed + 1, .16)
    r = rnd(seed + 2)
    for _ in range(900):
        x, y = r.integers(0, N, 2)
        l = r.random()
        for h in range(int(r.integers(2, 5))):
            v[(y - h) % N, (x + (h > 2)) % N] = .62 + .36 * l + .05 * h
        v[(y + 1) % N, x] *= .62
    c = rgb(v, (.98, 1, .90))
    c = mix(c, rgb(v, (1.10, .96, .70)), step(fbm(seed + 3, 5), 0, .5) * dry)
    bare = step(fbm(seed + 4, 6), .38, .58)
    S[n] = mix(c, rgb(.62 + grit(seed + 5, .2), (.95, .80, .62)), bare * .7)
# 11 asphalt: aggregate, tarred cracks, a patch, oil
v = .70 + fbm(111, 3) * .11 + grit(112, .20)
v = np.where(rnd(113).random((N, N)) > .985, 1.0, v)
v = crack(crack(v, 114, 5, 90, .52), 115, 9, 26, .70)
v[20:58, 74:112] = v[20:58, 74:112] * .82
v[20:58, 74] *= .6; v[20:58, 111] *= .6; v[20, 74:112] *= .6; v[57, 74:112] *= .6
v = v * (1 - .32 * step(fbm(116, 5, 3), .40, .68))
S[11] = rgb(v, (1, .99, .97))
# 12 sidewalk: slabs of 2 m, their corners broken, gum, moss in the joints
tone = np.kron(rnd(121).random((2, 2)), np.ones((64, 64))) * .12
v = .80 + tone + fbm(122, 4) * .13 + grit(123, .11)
e = np.minimum(np.minimum(X % 64, 63 - X % 64), np.minimum(Y % 64, 63 - Y % 64))
v = crack(v, 124, 3, 50, .6)
r = rnd(125)
for _ in range(26):
    x, y = r.integers(0, N - 2, 2)
    v[y:y + 2, x:x + 2] *= .72
c = rgb(v)
joint = e < 1 + (fbm(126, 16, 2) > .35)
c[joint] = np.array([.38, .39, .31])
S[12] = c * (1 - .24 * step(fbm(127, 3), .1, .6))[..., None]
# 13 dirt and gravel
v = .74 + fbm(131, 4) * .16 + grit(132, .24)
r = rnd(133)
for _ in range(260):
    x, y = r.integers(0, N - 1, 2)
    v[y, x:x + 2] = .92 + .08 * r.random()
    v[(y + 1) % N, x:x + 2] *= .6
S[13] = rgb(v, (1, .96, .90))
# 16 floorboards, worn in the middle
tone = rnd(161).random(1 << 14)[(Y // 8) * 37 + ((X + (Y // 8) * 39) % N) // 43]
v = .72 + tone * .22 + np.kron(rnd(162).random((N, 8)), np.ones((1, 16))) * .12 + grit(163, .05) + fbm(164, 3) * .08
v = np.where(Y % 8 == 7, .38, v)
v = np.where(((X + (Y // 8) * 39) % N) % 43 == 0, .42, v)
S[16] = rgb(v, (1, .97, .93))
# 17 kitchen checks, 18 tiles, 20 vinyl: grout and scuffs
for n, seed, p, hi, lo in ((17, 171, 16, .92, .60), (18, 181, 8, .90, .90), (20, 201, 32, .90, .84)):
    v = np.where((X // p + Y // p) % 2 == 0, hi, lo) + fbm(seed, 4) * .09 + grit(seed + 1, .05)
    v = np.where((X % p == p - 1) | (Y % p == p - 1), v * .70, v)
    r = rnd(seed + 2)
    for _ in range(12):
        x, y, a = r.random() * N, r.random() * N, r.random() * 3
        for k in range(int(r.integers(6, 18))):
            v[int(y + k * np.sin(a)) % N, int(x + k * np.cos(a)) % N] *= .82
    S[n] = rgb(v, (1, .995, .96)) * (1 - .20 * step(fbm(seed + 3, 3), .1, .6))[..., None]
# 19 carpet
S[19] = rgb(.80 + grit(191, .20) + fbm(192, 4) * .10) * (1 - .22 * step(fbm(193, 4), .2, .6))[..., None]
# 21 plaster, 22 painted things
v = crack(.88 + fbm(211, 3) * .10 + grit(212, .04), 213, 2, 50, .75)
S[21] = rgb(v, (1, .99, .95)) * (1 - .15 * step(fbm(214, 4), .1, .6))[..., None]
v = .90 + fbm(221, 4) * .10 + grit(222, .07)
chip = step(fbm(223, 10, 3), .40, .52)
S[22] = mix(rgb(v), RUST * .8, chip * .55)

done = []
for k, o in enumerate(old):
    if k not in S:
        big = np.kron(o, np.ones((2, 2, 1)))
        S[k] = big * (1 + fbm(300 + k, 8, 4) * .14 + grit(330 + k, .10))[..., None]
    done.append(np.clip(S[k], 0, 1))
Image.fromarray((np.concatenate(done) * 255 + .5).astype(np.uint8)).save(os.path.join(OUT, "surfaces_era.png"))

# --- openings: twice as fine, then weathered, and some drawn anew ------------------------------------------
o = np.asarray(Image.open(os.path.join(OUT, "openings.png")).convert("RGBA")).astype(float)
g = np.asarray(Image.open(os.path.join(OUT, "glass.png")).convert("L")).astype(float)
O = [np.kron(o[k * 64:(k + 1) * 64], np.ones((2, 2, 1))) for k in range(len(o) // 64)]
G = [np.kron(g[k * 64:(k + 1) * 64], np.ones((2, 2))) for k in range(len(g) // 64)]
PANE = np.array([58, 74, 84.])


def box(k, x0, y0, x1, y1, c, glass=False):
    O[k][y0:y1, x0:x1, :3] = c
    O[k][y0:y1, x0:x1, 3] = 255
    G[k][y0:y1, x0:x1] = 255 if glass else 0


def pane(k, x0, y0, x1, y1, seed):
    box(k, x0, y0, x1, y1, PANE, True)
    w = (fbm(seed, 4)[y0:y1, x0:x1] * .25 + 1) * (1.12 - .35 * (np.arange(y1 - y0) / max(1, y1 - y0)))[:, None]
    d = ((X + Y + seed * 13)[y0:y1, x0:x1] % 57) < 9
    O[k][y0:y1, x0:x1, :3] = PANE * (w * np.where(d, 1.22, 1))[..., None]
    O[k][y0:y0 + 2, x0:x1, :3] *= .55
    O[k][y0:y1, x0:x0 + 1, :3] *= .6


def frame(k, x0, y0, x1, y1, c, t=3):
    c = np.array(c, float)
    box(k, x0, y0, x1, y0 + t, c * 1.05); box(k, x0, y1 - t, x1, y1, c * .74)
    box(k, x0, y0, x0 + t, y1, c); box(k, x1 - t, y0, x1, y1, c * .68)


WHITE = (196, 190, 174)
IRON = (74, 74, 72)


def sash(k, x0, y0, x1, y1, c=WHITE, bars=True, seed=0, sill=True):
    pane(k, x0, y0, x1, y1, seed + k)
    frame(k, x0 - 4, y0 - 4, x1 + 4, y1 + 4, c, 4)
    if bars:
        m, n = (x0 + x1) // 2, (y0 + y1) // 2
        box(k, x0, n - 1, x1, n + 2, np.array(c) * .9); box(k, x0, n + 2, x1, n + 3, np.array(c) * .4)
        box(k, m - 1, y0, m + 1, y1, np.array(c) * .86)
    if sill:
        box(k, x0 - 7, y1 + 4, x1 + 7, y1 + 8, np.array(c) * .8); box(k, x0 - 7, y1 + 8, x1 + 7, y1 + 10, (44, 40, 38))


def clear(k):
    O[k][:] = 0; G[k][:] = 0


clear(1)
sash(1, 46, 32, 82, 84)
for x0 in (22, 88):
    box(1, x0, 28, x0 + 18, 90, (46, 58, 52))
    for y in range(32, 88, 4):
        box(1, x0 + 2, y, x0 + 16, y + 1, (28, 36, 32)); box(1, x0 + 2, y + 1, x0 + 16, y + 2, (62, 76, 68))
clear(2)
sash(2, 42, 32, 86, 84)
# 3 the front door: a screen, panels, a brass knob
clear(3)
frame(3, 36, 22, 92, 128, WHITE, 6)
box(3, 42, 28, 86, 128, (84, 50, 36))
for x0, y0, x1, y1 in ((47, 78, 61, 118), (67, 78, 81, 118)):
    box(3, x0, y0, x1, y1, (64, 38, 28)); box(3, x0 + 2, y0 + 2, x1, y1, (94, 58, 42)); box(3, x0 + 3, y0 + 3, x1 - 1, y1 - 1, (80, 48, 34))
pane(3, 48, 36, 80, 70, 5); frame(3, 46, 34, 82, 72, (70, 42, 30), 2); box(3, 63, 36, 65, 70, (70, 42, 30))
box(3, 80, 86, 83, 90, (190, 160, 84))
box(3, 42, 122, 86, 128, (120, 108, 78))
# 4 the shop's window: iron frames over a low wall, bills stuck to the glass
clear(4)
pane(4, 0, 22, 128, 100, 7)
for x in (0, 62, 124):
    box(4, x, 20, x + 4, 102, IRON); box(4, x + 3, 22, x + 4, 100, (34, 34, 34))
box(4, 0, 18, 128, 23, IRON); box(4, 0, 40, 128, 42, IRON); box(4, 0, 98, 128, 103, (92, 90, 84))
box(4, 0, 103, 128, 128, (78, 62, 54))
for y in range(103, 128, 6):
    box(4, 0, y, 128, y + 1, (52, 42, 38))
    for x in range((y % 4) * 5, 128, 13):
        box(4, x, y, x + 1, min(128, y + 6), (56, 45, 40))
for x, y, w, h, c in ((12, 60, 15, 20, (206, 198, 172)), (84, 52, 13, 18, (190, 176, 148)), (100, 70, 12, 15, (204, 200, 188)), (38, 72, 10, 13, (170, 96, 80))):
    box(4, x, y, x + w, y + h, c)
    box(4, x + 2, y + 2, x + w - 2, y + 5, (90, 40, 36))
    for l in range(y + 7, y + h - 2, 2):
        box(4, x + 2, l, x + w - 2 - (l % 5), l + 1, (110, 104, 92))
# 5 its door
clear(5)
frame(5, 18, 18, 110, 128, IRON, 5)
box(5, 23, 23, 105, 33, PANE, True); pane(5, 25, 36, 62, 124, 3); pane(5, 66, 36, 103, 124, 9)
box(5, 23, 33, 105, 36, IRON); box(5, 61, 36, 67, 128, IRON); box(5, 23, 118, 105, 128, (96, 94, 88))
box(5, 26, 82, 61, 85, (168, 166, 156)); box(5, 67, 82, 102, 85, (168, 166, 156))
box(5, 34, 50, 52, 60, (206, 198, 176)); box(5, 36, 53, 50, 57, (150, 46, 40))
# 6 office, 12 ward
clear(6); sash(6, 20, 32, 108, 84, (104, 102, 96), False); box(6, 62, 32, 66, 84, (104, 102, 96)); box(6, 20, 62, 108, 64, (104, 102, 96))
clear(12); sash(12, 16, 36, 112, 88, (150, 156, 152), False)
for x in (46, 80):
    box(12, x, 36, x + 3, 88, (150, 156, 152))
clear(14); sash(14, 48, 32, 80, 54, WHITE, False)
# 16 boards across
clear(16)
r = rnd(401)
for y0, dy in ((30, 9), (52, -8), (74, 5), (92, -3)):
    tone = .75 + .35 * r.random()
    for x in range(20, 108):
        y = y0 + round(dy * (x - 20) / 88)
        c = np.array((132, 104, 72)) * tone * (.82 + .3 * r.random())
        for h in range(13):
            O[16][y + h, x] = (*(c * (.55 if h > 11 else 1.12 if h == 0 else .9 + .1 * ((x * 7 + h * 3) % 5) / 5)), 255)
    for x in (25, 28, 100, 103):
        O[16][y0 + 5, x, :3] = 30
# 17 what is left of a broken pane
clear(17)
v = fbm(402, 10, 4) + .5 * soft(403, 6)
mid = (np.abs(X - 64) < 40) & (np.abs(Y - 58) < 34)
O[17][mid & (v > -.35)] = (10, 11, 14, 255)
shard = mid & (np.abs(v + .35) < .035)
O[17][shard] = (150, 168, 172, 255)

# the signs: painted boards and lit boxes that have hung there for thirty years, four to a square
bold = os.path.join(OUT, "fonts", "BarlowCondensed-SemiBold.ttf")
TEXTS = ["PHARMACY", "GROCERY", "STORE", "GAS", "CLINIC", "HOSPITAL", "SCHOOL", "SHERIFF", "FIRE DEPT", "DINER", "MOTEL", "GUNS", "OFFICE", "DEPOT", "RADIO", "REST HOME"]
BOARD = [(196, 190, 166), (142, 44, 34), (188, 164, 112), (176, 58, 40), (198, 200, 192), (52, 74, 100), (74, 48, 38), (46, 56, 74), (140, 38, 30), (44, 78, 80), (104, 40, 58), (64, 60, 48), (88, 86, 80), (74, 62, 40), (66, 46, 82), (190, 182, 158)]
INK = [(30, 84, 58), (222, 208, 170), (96, 40, 30), (228, 218, 186), (40, 84, 110), (214, 214, 200), (210, 176, 90), (214, 186, 96), (226, 206, 160), (224, 206, 150), (226, 190, 150), (206, 186, 130), (206, 202, 186), (210, 184, 120), (214, 196, 150), (80, 62, 44)]
for n, (text, c, ink) in enumerate(zip(TEXTS, BOARD, INK)):
    big = Image.new("RGB", (512, 128), c)
    d = ImageDraw.Draw(big)
    d.rectangle((6, 6, 505, 121), outline=ink, width=5)
    left = 100 if n in (0, 4, 5) else 0
    size = 100
    while True:
        f = ImageFont.truetype(bold, size)
        w = d.textlength(text, font=f)
        if w < 470 - left:
            break
        size -= 2
    d.text((left / 2 + 256, 60), text, font=f, fill=ink, anchor="mm")
    if left:
        d.rectangle((44, 28, 68, 100), fill=ink); d.rectangle((20, 52, 92, 76), fill=ink)
    a = np.asarray(big.resize((128, 32), Image.BOX)).astype(float)
    w = fbm(410 + n, 6, 4)[:32]
    run = np.kron(rnd(430 + n).random((1, 64)), np.ones((32, 2))) * np.linspace(0, 1, 32)[:, None]
    a = a * (.90 + .16 * w - .22 * step(run, .55, .95))[..., None]
    a = mix(a, RUST * 150, step(fbm(450 + n, 9, 3)[:32], .34, .52) * .7)
    a[:, :1] *= .5; a[-1] *= .5; a[0] *= 1.15
    k, y = 18 + n // 4, (n % 4) * 32
    O[k][y:y + 32, :, :3] = a
    O[k][y:y + 32, :, 3] = 255
    G[k][y:y + 32] = 0
# 22 a cross of green tubes in its box
clear(22)
box(22, 46, 14, 82, 114, (40, 50, 46)); box(22, 14, 46, 114, 82, (40, 50, 46))
for q in (6, 11):
    box(22, 46 + q, 14 + q, 82 - q, 114 - q, (120, 240, 160), True); box(22, 14 + q, 46 + q, 114 - q, 82 - q, (120, 240, 160), True)
box(22, 57, 25, 71, 103, (70, 120, 92), True); box(22, 25, 57, 103, 71, (70, 120, 92), True)
# 23 the flag on the wall, painted long ago
clear(23)
box(23, 12, 28, 46, 100, (38, 52, 88)); box(23, 46, 28, 116, 64, (184, 178, 162)); box(23, 46, 64, 116, 100, (128, 44, 40))
ang = np.arctan2(X - 29, 64 - Y)
rad = np.hypot(X - 29, Y - 64)
q = np.abs((ang * 5 / (2 * np.pi)) % 1 - .5) * 2
O[23][(rad < 6 + 9 * q ** 1.6) & (X < 46), :3] = (196, 190, 172)
gone = step(fbm(460, 9, 4), .16, .34) + (rnd(461).random((N, N)) < .10)
O[23][gone > .5] = 0

for k in range(len(O)):
    if k in (17, 22) or 18 <= k <= 21:
        continue
    there = O[k][..., 3] > 0
    dirt = 1 + fbm(500 + k, 6, 5) * .16 + grit(530 + k, .08)
    if k not in (24, 25, 26):
        dirt = dirt - .24 * step(fbm(560 + k, 5, 4), .15, .55) * (G[k] < 128)
    O[k][..., :3] = np.where(there[..., None], O[k][..., :3] * dirt[..., None], O[k][..., :3])
pic = np.clip(np.concatenate(O), 0, 255).astype(np.uint8)
Image.fromarray(pic, "RGBA").save(os.path.join(OUT, "openings_era.png"))
Image.fromarray(np.concatenate(G).astype(np.uint8), "L").save(os.path.join(OUT, "glass_era.png"))
print(len(done), "surfaces,", len(O), "openings")
