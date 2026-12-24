"""Surfaces and openings for the 3F prototype: surfaces.png (what things are made of) and
openings.png (windows, doors, signs). Run `python3 godot/proto/art/surfaces.py`; the pictures are
kept in the repository, so nobody needs to.

surfaces.png  a column of 64 px squares, each 4 m wide and seamless. Nearly gray: the color of a
              house or a road is the vertex's, so one brick makes red, tan and brown buildings.
openings.png  a column of 64 px squares, each one bay of a wall (3 m). Alpha 0 is wall.
glass.png     where openings.png is glass (it can glow at night).
"""
import os
import numpy as np
from PIL import Image

HERE = os.path.dirname(os.path.abspath(__file__))
N = 64
rng = np.random.default_rng(3)


def grain(k, amp, seed):
    """Seamless noise in squares of k px."""
    r = np.random.default_rng(seed).random((N // k, N // k))
    return np.kron(r, np.ones((k, k))) * amp - amp / 2


def soft(seed, amp, base=8):
    r = np.random.default_rng(seed).random((base, base))
    y, x = np.mgrid[0:N, 0:N] * base / N
    i, j = y.astype(int), x.astype(int)
    f, g = y - i, x - j
    f, g = f * f * (3 - 2 * f), g * g * (3 - 2 * g)
    a = lambda p, q: r[p % base, q % base]
    v = (a(i, j) * (1 - f) + a(i + 1, j) * f) * (1 - g) + (a(i, j + 1) * (1 - f) + a(i + 1, j + 1) * f) * g
    return v * amp - amp / 2


Y, X = np.mgrid[0:N, 0:N]
layers = []


def add(v, tint=(1, 1, 1)):
    v = np.clip(v, 0, 1)
    layers.append(np.stack([v * t for t in tint], -1))


# 0 clapboard siding: boards of 4 px, a shadow under each
v = 0.93 + grain(1, .05, 1) + soft(2, .08)
v = v - (Y % 4 == 3) * .26 + (Y % 4 == 0) * .05
v[(X == (Y // 4 * 23) % N)] -= .10
add(v)
# 1 brick: courses of 4 px, bricks of 8
row = Y // 4
bx = (X + (row % 2) * 4) % N
idb = (bx // 8) * 31 + row * 17
tone = np.random.default_rng(5).random(4096)[idb]
v = .78 + tone * .24 - .12 + grain(1, .07, 6) + soft(7, .10)
mortar = (Y % 4 == 3) | (bx % 8 == 7)
v = np.where(mortar, .62 + grain(1, .05, 8), v)
add(v, (1, .98, .96))
# 2 stucco
add(.9 + grain(1, .06, 9) + soft(10, .12) + soft(11, .06, 16))
# 3 corrugated metal, with a little rust
v = .86 + .10 * np.sin(X * np.pi / 2) + grain(1, .03, 12) + soft(13, .10)
v -= (Y % 32 == 31) * .15
add(v)
# 4 limestone blocks, 8 by 16
row = Y // 8
bx = (X + (row % 2) * 8) % N
tone = np.random.default_rng(15).random(4096)[(bx // 16) * 13 + row * 7]
v = .86 + tone * .16 - .08 + grain(1, .06, 16) + soft(17, .08)
v = np.where((Y % 8 == 7) | (bx % 16 == 15), .66, v)
add(v)
# 5 upright boards
tone = np.random.default_rng(18).random(16)[X // 4]
add(np.where(X % 4 == 3, .55, .82 + tone * .18 - .09 + grain(1, .08, 19) + soft(20, .10)))
# 6 shingles: rows of 4 px, tabs of 4 to 8
row = Y // 4
bx = (X + (row * 5) % 8) % N
tone = np.random.default_rng(21).random(4096)[(bx // 5) * 19 + row * 29]
v = .80 + tone * .26 - .13 + grain(1, .06, 22) + soft(23, .10)
v = np.where(Y % 4 == 3, v - .22, v)
v = np.where((bx % 5 == 4) & (Y % 4 != 0), v - .10, v)
add(v)
# 7 standing-seam metal roof
v = .88 + grain(1, .03, 24) + soft(25, .10)
add(np.where(X % 8 == 7, .62, np.where(X % 8 == 0, 1.0, v)))
# 8 flat roof: tar and gravel, seams, stains
v = .78 + grain(1, .10, 26) + soft(27, .16)
v = np.where((X % 32 == 0), v - .09, v)
add(v)
# 9 grass: tufts, light from above
v = .74 + soft(30, .16) + soft(31, .10, 16) + grain(1, .12, 32)
r = np.random.default_rng(33)
for _ in range(210):
    x, y = r.integers(0, N, 2)
    v[y, x] = .98
    v[(y + 1) % N, x] += .06
    v[(y + 2) % N, x] = .52
add(v, (1, 1, .95))
# 10 dry pasture
v = .80 + soft(34, .18) + soft(35, .10, 16) + grain(1, .10, 36)
r = np.random.default_rng(37)
for _ in range(150):
    x, y = r.integers(0, N, 2)
    v[y, x] = 1.0
    v[(y + 1) % N, x] = .60
add(v, (1, .98, .90))
# 11 asphalt: grit, patches, cracks
v = .80 + grain(1, .12, 38) + soft(39, .12) + soft(40, .05, 16)
r = np.random.default_rng(41)
for _ in range(3):
    x, y = r.integers(0, N, 2).astype(float)
    a = r.random() * 6.28
    for _ in range(26):
        a += r.normal() * .5
        x += np.cos(a)
        y += np.sin(a)
        v[int(y) % N, int(x) % N] = .56
add(v)
# 12 sidewalk: slabs of 1.5 m (24 px would not close, so 32: 2 m)
v = .90 + grain(1, .06, 42) + soft(43, .08) + np.kron(np.random.default_rng(44).random((2, 2)), np.ones((32, 32))) * .06
add(np.where((X % 32 == 31) | (Y % 32 == 31), .66, v))
# 13 bare dirt and gravel
v = .82 + grain(1, .14, 45) + grain(2, .08, 46) + soft(47, .12)
add(v, (1, .97, .92))
# 14 a crop in rows (8 px)
v = np.where(X % 8 < 4, .92, .62) + grain(1, .16, 48) + soft(49, .08)
add(v, (.97, 1, .9))
# 15 plowed earth
v = np.where(X % 6 % 4 < 2, .90, .74) + grain(1, .08, 50) + soft(51, .08)
add(np.where(X >= 60, .8, v), (1, .96, .92))
# 16 floorboards: 5 px wide would not close, so 4
tone = np.random.default_rng(52).random(4096)[(Y // 4) * 37 + ((X + (Y // 4) * 19) % N) // 22]
v = .82 + tone * .20 - .10 + grain(1, .05, 53)
v = np.where(Y % 4 == 3, v - .20, v)
v = np.where(((X + (Y // 4) * 19) % N) % 22 == 0, v - .18, v)
add(v)
# 17 checked kitchen floor, 8 px
v = np.where((X // 8 + Y // 8) % 2 == 0, .98, .72) + grain(1, .05, 54)
add(np.where((X % 8 == 7) | (Y % 8 == 7), v - .06, v))
# 18 small bathroom tiles
v = .95 + grain(4, .06, 55)
add(np.where((X % 4 == 3) | (Y % 4 == 3), .74, v))
# 19 carpet
add(.86 + grain(1, .12, 56) + soft(57, .05))
# 20 hospital and school vinyl, 16 px
v = .94 + np.kron(np.random.default_rng(58).random((4, 4)), np.ones((16, 16))) * .06 + grain(1, .03, 59)
add(np.where((X % 16 == 15) | (Y % 16 == 15), v - .10, v))
# 21 painted plaster (walls indoors)
add(.95 + grain(1, .025, 60) + soft(61, .04))
# 22 plain, for painted things
add(.96 + grain(1, .05, 62))
# 23 charred wood
v = .55 + grain(1, .35, 63) + soft(64, .5)
add(np.where(X % 8 == 7, .25, v))
# 24 leaf litter under woods
v = .62 + grain(1, .22, 65) + soft(66, .30) + grain(2, .12, 67)
add(v, (1, .98, .88))
# 25 water
v = .84 + soft(68, .16) + soft(69, .10, 16)
r = np.random.default_rng(70)
for _ in range(26):
    x, y = r.integers(0, N, 2)
    for k in range(r.integers(3, 8)):
        v[y, (x + k) % N] = 1.0
add(v)
# 26 cloth (awnings are striped by the vertex), 27 books and goods on a shelf
add(.92 + grain(1, .06, 71) + soft(72, .06))
sh = np.full((N, N, 3), .20)
r = np.random.default_rng(73)
for y0 in range(0, N, 16):
    x = 0
    while x < N:
        w = int(r.integers(2, 7))
        h = int(r.integers(7, 13))
        c = np.array([[.72, .30, .24], [.86, .78, .58], [.30, .44, .58], [.38, .52, .36], [.88, .86, .80], [.76, .55, .22], [.52, .30, .42]][r.integers(0, 7)])
        sh[y0 + 14 - h:y0 + 14, x:min(N, x + w)] = c
        sh[y0 + 14 - h, x:min(N, x + w)] *= 1.2
        sh[y0 + 14 - h:y0 + 14, min(N - 1, x + w - 1)] *= .7
        x += w + int(r.random() < .25)
    sh[y0 + 14:y0 + 16] = .48
    sh[y0 + 15] = .28
layers.append(np.clip(sh, 0, 1))

out = np.concatenate(layers, 0)
Image.fromarray((out * 255 + .5).astype(np.uint8)).save(os.path.join(HERE, "..", "surfaces.png"))

# --- openings ---------------------------------------------------------------------------------
opens = []


def new():
    a = np.zeros((N, N, 4), np.uint8)
    opens.append(a)
    return a


def box(a, x0, y0, x1, y1, c, alpha=255):
    a[y0:y1, x0:x1, :3] = c
    a[y0:y1, x0:x1, 3] = alpha


GLASS = (92, 118, 138)
TRIM = (236, 230, 214)


def glass(a, x0, y0, x1, y1, seed=0):
    box(a, x0, y0, x1, y1, GLASS, 128)
    for y in range(y0, y1):          # the sky in it, falling away to one side
        for x in range(x0, x1):
            k = (x - x0) + (y - y0)
            m = 1.28 if (k + seed) % 23 < 5 else 1.0 - .28 * (y - y0) / max(1, y1 - y0)
            a[y, x, :3] = np.clip(np.array(GLASS) * m, 0, 255)
    a[y0, x0:x1, :3] = (np.array(GLASS) * .55).astype(int)


def sash(a, x0, y0, x1, y1, trim=TRIM, cross=True, sill=True):
    box(a, x0 - 2, y0 - 2, x1 + 2, y1 + 2, trim)
    a[y0 - 2:y1 + 2, x1 + 1, :3] = (np.array(trim) * .72).astype(int)
    glass(a, x0, y0, x1, y1)
    if cross:
        box(a, x0, (y0 + y1) // 2, x1, (y0 + y1) // 2 + 1, trim)
        box(a, (x0 + x1) // 2, y0, (x0 + x1) // 2 + 1, y1, trim)
    if sill:
        box(a, x0 - 3, y1 + 2, x1 + 3, y1 + 4, (np.array(trim) * .82).astype(int))
        box(a, x0 - 3, y1 + 4, x1 + 3, y1 + 5, (70, 62, 58))


def panel(a, x0, y0, x1, y1, c):
    c = np.array(c)
    box(a, x0, y0, x1, y1, c)
    a[y0, x0:x1, :3] = (c * .7).astype(int)
    a[y0:y1, x0, :3] = (c * .7).astype(int)
    a[y1 - 1, x0:x1, :3] = np.clip(c * 1.2, 0, 255).astype(int)


# 0 nothing
new()
# 1 sash window with shutters
a = new()
sash(a, 23, 17, 41, 42)
for x0 in (12, 43):
    box(a, x0, 15, x0 + 9, 45, (58, 78, 70))
    for y in range(17, 44, 3):
        a[y, x0 + 1:x0 + 8, :3] = (40, 56, 50)
# 2 sash window, plain
a = new()
sash(a, 21, 17, 43, 42)
# 3 front door with a light over it
a = new()
box(a, 19, 12, 45, 64, TRIM)
box(a, 22, 19, 42, 63, (104, 62, 42))
panel(a, 25, 40, 31, 58, (92, 54, 36))
panel(a, 33, 40, 39, 58, (92, 54, 36))
glass(a, 25, 23, 39, 36)
box(a, 39, 38, 41, 40, (214, 180, 90))
glass(a, 22, 14, 42, 17)
# 4 shop window, goods behind it
a = new()
box(a, 0, 12, 64, 56, (62, 60, 58))
glass(a, 2, 14, 31, 50)
glass(a, 33, 14, 62, 50, 9)
r = np.random.default_rng(80)
for x0, x1 in ((3, 30), (34, 61)):
    x = x0
    while x < x1 - 3:
        w, h = int(r.integers(2, 6)), int(r.integers(4, 13))
        c = [(150, 84, 66), (176, 150, 104), (84, 108, 126), (96, 120, 88), (190, 182, 160)][r.integers(0, 5)]
        a[50 - h:50, x:min(x + w, x1), :3] = c
        x += w + int(r.integers(1, 3))
box(a, 0, 50, 64, 64, (96, 84, 76))
box(a, 0, 50, 64, 51, (134, 120, 106))
# 5 shop door
a = new()
box(a, 10, 10, 54, 64, (62, 60, 58))
glass(a, 13, 13, 31, 60)
glass(a, 33, 13, 51, 60, 7)
box(a, 28, 36, 30, 44, (196, 190, 176))
box(a, 34, 36, 36, 44, (196, 190, 176))
# 6 office window
a = new()
sash(a, 10, 16, 54, 42, (120, 116, 110), cross=False)
box(a, 31, 16, 33, 42, (120, 116, 110))
# 7 a band of classroom windows
a = new()
box(a, 2, 13, 62, 45, (206, 198, 178))
for x0 in (4, 24, 44):
    glass(a, x0, 15, x0 + 17, 43, x0)
    box(a, x0, 27, x0 + 17, 28, (206, 198, 178))
box(a, 0, 45, 64, 47, (150, 142, 128))
# 8 garage door
a = new()
box(a, 3, 14, 61, 64, TRIM)
for k, y in enumerate(range(17, 64, 12)):
    for x in range(6, 58, 13):
        panel(a, x, y, x + 12, min(64, y + 11), (214, 208, 194))
        if k == 0:
            glass(a, x + 2, y + 2, x + 10, y + 8)
# 9 roll-up steel door
a = new()
box(a, 4, 8, 60, 64, (84, 82, 80))
for y in range(11, 64):
    a[y, 7:57, :3] = (150, 148, 142) if y % 4 else (106, 104, 100)
# 10 tall church window
a = new()
for y in range(8, 54):
    half = 9 if y >= 17 else int((81 - (17 - y) ** 2) ** .5) if (17 - y) <= 9 else 0
    if half:
        box(a, 32 - half - 2, y, 32 + half + 2, y + 1, (222, 214, 196))
        c = [(120, 70, 84), (84, 104, 136), (150, 128, 74)][(y // 6) % 3]
        box(a, 32 - half, y, 32 + half, y + 1, c, 128)
box(a, 31, 10, 33, 54, (90, 84, 78))
# 11 apparatus bay
a = new()
box(a, 1, 4, 63, 64, (224, 216, 198))
for y in range(8, 64):
    a[y, 4:60, :3] = (150, 44, 38) if y % 9 else (108, 30, 26)
for x in range(8, 56, 12):
    glass(a, x, 18, x + 9, 25, x)
# 12 hospital window
a = new()
sash(a, 8, 18, 56, 44, (198, 204, 202), cross=False)
box(a, 24, 18, 25, 44, (198, 204, 202))
box(a, 40, 18, 41, 44, (198, 204, 202))
# 13 emergency entrance
a = new()
box(a, 2, 8, 62, 64, (198, 204, 202))
glass(a, 5, 20, 31, 62)
glass(a, 33, 20, 59, 62, 5)
box(a, 2, 8, 62, 17, (168, 40, 36))
# 14 small high window (bathrooms, sheds)
a = new()
sash(a, 24, 16, 40, 27, cross=False)
# 15 plain plank door
a = new()
box(a, 20, 16, 44, 64, (92, 74, 56))
for x in range(23, 44, 5):
    a[17:64, x, :3] = (64, 50, 38)
box(a, 39, 40, 41, 43, (170, 160, 140))
# 16 boards nailed across (over a window)
a = new()
r = np.random.default_rng(81)
for y0, dy in ((16, 5), (27, -4), (37, 3)):
    for x in range(12, 52):
        y = y0 + round(dy * (x - 12) / 40)
        c = np.array((158, 122, 82)) * (.86 + .22 * r.random())
        a[y:y + 7, x] = (*c.astype(int), 255)
        a[y + 6, x, :3] = (84, 62, 42)
        a[y, x, :3] = (190, 152, 104)
    a[y0 + 3, 14, :3] = a[y0 + dy + 3, 49, :3] = (50, 44, 40)
# 17 a broken pane: black, with teeth (over glass)
a = new()
r = np.random.default_rng(82)
top = 18 + r.integers(0, 7, 64)
bot = 41 - r.integers(0, 9, 64)
for x in range(6, 58):
    t, b = top[x // 3], bot[x // 2]
    box(a, x, t, x + 1, b, (16, 15, 18))


FONT = {
    "A": "0E11111F111111", "B": "1E11111E11111E", "C": "0E11101010110E", "D": "1E11111111111E", "E": "1F10101E10101F",
    "F": "1F10101E101010", "G": "0E11101711110F", "H": "1111111F111111", "I": "0E04040404040E", "K": "11121418141211",
    "L": "1010101010101F", "M": "111B1515111111", "N": "11191513111111", "O": "0E11111111110E", "P": "1E11111E101010",
    "R": "1E11111E141211", "S": "0F10100E01011E", "T": "1F040404040404", "U": "1111111111110E", "V": "11111111110A04",
    "X": "11110A040A1111", "Y": "11110A04040404", "J": "0702020202120C", "W": "11111115151B11", " ": "00000000000000",
}


def write(a, text, x0, y0, c, step=6):
    for ch in text:
        rows = bytes.fromhex(FONT[ch])
        for y, bits in enumerate(rows):
            for x in range(5):
                if bits >> (4 - x) & 1:
                    a[y0 + y, x0 + x, :3] = c
        x0 += step


# 18.. signs, four to a square (each 64 by 16)
SIGNS = [("PHARMACY", (240, 236, 220), (34, 92, 70)), ("GROCERY", (244, 232, 200), (140, 48, 38)),
         ("STORE", (60, 48, 40), (222, 204, 160)), ("GAS", (244, 240, 230), (170, 44, 38)),
         ("CLINIC", (30, 74, 96), (228, 232, 228)), ("HOSPITAL", (244, 244, 240), (34, 74, 110)),
         ("SCHOOL", (236, 214, 150), (70, 52, 44)), ("SHERIFF", (232, 214, 150), (40, 52, 74)),
         ("FIRE DEPT", (244, 232, 210), (140, 34, 30)), ("DINER", (250, 226, 160), (44, 84, 88)),
         ("MOTEL", (250, 214, 160), (110, 48, 60)), ("GUNS", (236, 224, 196), (60, 58, 50)),
         ("OFFICE", (228, 224, 212), (72, 70, 68)), ("DEPOT", (240, 226, 190), (84, 66, 44)),
         ("RADIO", (240, 230, 220), (74, 48, 84)), ("REST HOME", (70, 58, 50), (220, 212, 194))]
for k, (text, ink, back) in enumerate(SIGNS):
    if k % 4 == 0:
        a = new()
    y = k % 4 * 16
    box(a, 0, y, 64, y + 16, back)
    box(a, 0, y, 64, y + 1, tuple(int(c * .6) for c in back))
    box(a, 0, y + 15, 64, y + 16, tuple(int(c * .6) for c in back))
    write(a, text, max(2, (64 - len(text) * 6) // 2 + 1) if len(text) < 10 else 2, y + 4, ink)
# 22 the green cross
a = new()
box(a, 22, 6, 42, 58, (70, 200, 120), 128)
box(a, 6, 22, 58, 42, (70, 200, 120), 128)
box(a, 26, 10, 38, 54, (150, 250, 180), 128)
box(a, 10, 26, 54, 38, (150, 250, 180), 128)
# 23 a lone star, painted on a side wall long ago
a = new()
r = np.random.default_rng(84)
box(a, 6, 14, 24, 50, (52, 70, 108))
box(a, 24, 14, 58, 32, (214, 206, 190))
box(a, 24, 32, 58, 50, (150, 58, 48))
cy, cx = np.mgrid[0:N, 0:N]
ang = np.arctan2(cx - 15, 32 - cy)
rad = np.hypot(cx - 15, cy - 32)
star = rad < 3.0 + 4.0 * np.abs(((ang * 5 / (2 * np.pi)) % 1) - .5) * 2
star = rad < 7.5 * np.where(True, 1, 0) * (0.38 + .62 * np.abs(((ang * 5 / (2 * np.pi)) % 1) - .5) * 2)
a[star, :3] = (222, 216, 200)
a[(r.random((N, N)) < .22)] = 0

# 24 pickets, 1.5 m of them; 25 chain link on posts; 26 two rails and a post
a = new()
box(a, 0, 16, 64, 21, (226, 222, 210))
box(a, 0, 42, 64, 47, (226, 222, 210))
for x in range(2, 64, 11):
    box(a, x, 4, x + 6, 64, (244, 240, 230))
    box(a, x + 2, 1, x + 4, 4, (244, 240, 230))
    box(a, x + 5, 4, x + 6, 64, (188, 184, 172))
a = new()
for y in range(4, 64):
    for x in range(N):
        if (x + y) % 8 == 0 or (x - y) % 8 == 0:
            a[y, x] = (196, 200, 198, 255)
box(a, 0, 2, 64, 5, (214, 216, 212))
box(a, 0, 2, 4, 64, (206, 208, 204))
a = new()
box(a, 0, 12, 64, 19, (220, 214, 204))
box(a, 0, 36, 64, 43, (220, 214, 204))
box(a, 0, 4, 9, 64, (236, 230, 220))
a[19, :, 3] = a[43, :, 3] = 255
a[19, :, :3] = a[43, :, :3] = (120, 112, 104)

pic = np.concatenate(opens, 0)
Image.fromarray((pic[..., 3] == 128).astype(np.uint8) * 255, "L").save(os.path.join(HERE, "..", "glass.png"))
pic[..., 3] = np.where(pic[..., 3] > 0, 255, 0)
Image.fromarray(pic, "RGBA").save(os.path.join(HERE, "..", "openings.png"))
print(len(layers), "surfaces,", len(opens), "openings")
