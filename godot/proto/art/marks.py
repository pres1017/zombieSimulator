"""What lies on the ground after something happened: marks.png, a column of 64 px squares.
Blood and dirt are gray, and take their color from what they are (fresh, dry, of the undead);
glass, paper and groceries have their own. Run `python3 godot/proto/art/marks.py`."""
import os
import numpy as np
from PIL import Image

HERE = os.path.dirname(os.path.abspath(__file__))
N = 64
Y, X = np.mgrid[0:N, 0:N] + .5
out = []


def lumps(seed, base=8):
    """Smooth noise, -1 to 1."""
    r = np.random.default_rng(seed).random((base + 1, base + 1))
    y, x = Y * base / N, X * base / N
    i, j = y.astype(int), x.astype(int)
    f, g = y - i, x - j
    f, g = f * f * (3 - 2 * f), g * g * (3 - 2 * g)
    return ((r[i, j] * (1 - f) + r[i + 1, j] * f) * (1 - g) + (r[i, j + 1] * (1 - f) + r[i + 1, j + 1] * f) * g) * 2 - 1


def new():
    return np.zeros((N, N, 4))


def gray(a, where, v, alpha=1.0):
    v, alpha = np.broadcast_to(v, (N, N)), np.broadcast_to(alpha, (N, N))
    a[where, :3] = v[where, None]
    a[where, 3] = np.maximum(a[where, 3], alpha[where])


def drop(a, x, y, r, v=.8, alpha=.95):
    gray(a, np.hypot(X - x, Y - y) < r, v, alpha)


def box(a, x, y, w, h, c, turn=0.0):
    """A small flat thing, lit at its upper edge, dark under the lower."""
    s, k = np.sin(turn), np.cos(turn)
    u, v = (X - x) * k + (Y - y) * s, (Y - y) * k - (X - x) * s
    under = (np.abs(u - .4) < w / 2 + .5) & (np.abs(v - .8) < h / 2 + .5)
    a[under & (a[..., 3] == 0)] = (.10, .09, .10, .6)
    on = (np.abs(u) < w / 2) & (np.abs(v) < h / 2)
    c = np.array(c) / 255
    a[on, :3] = np.clip(c * np.where(v < -h / 2 + 1.2, 1.15, .94)[..., None], 0, 1)[on]
    a[on, 3] = 1


def pool(seed, r, ragged=5.0):
    a = new()
    rng = np.random.default_rng(seed)
    d = np.hypot((X - 32) * rng.uniform(.85, 1.1), (Y - 32) * rng.uniform(.95, 1.25)) + lumps(seed) * ragged + lumps(seed + 50, 16) * 1.6
    gray(a, d < r, np.where(d < r - 3, .66 + .10 * lumps(seed + 9, 6), .92), np.where(d < r - 1.5, .96, .80))
    # (light lies on it)
    gray(a, (d < r - 5) & (lumps(seed + 3, 10) > .52), 1.35)
    for _ in range(9):
        t = rng.uniform(0, 6.28)
        l = r + rng.uniform(1, 9)
        drop(a, 32 + np.cos(t) * l, 32 + np.sin(t) * l * .9, rng.uniform(.7, 1.9))
    return a


# 0-2 pools
out += [pool(1, 20), pool(2, 15, 6), pool(3, 23, 7)]


def spatter(seed, n, fan):
    a = new()
    rng = np.random.default_rng(seed)
    t0 = 0.0
    for _ in range(n):
        t = t0 + rng.normal() * fan
        l = 3 + 26 * rng.random() ** .8
        x, y = 32 + np.cos(t) * l - 10 * (fan < 1), 32 + np.sin(t) * l
        r = max(.6, rng.uniform(.6, 3.2) * (1.25 - l / 34))
        # (what flew far is long and thin)
        u, v = (X - x) * np.cos(t) + (Y - y) * np.sin(t), (Y - y) * np.cos(t) - (X - x) * np.sin(t)
        gray(a, (u / (1 + l / 14)) ** 2 + v ** 2 < r * r, .82, .95)
    return a


# 3 thrown to one side, 4 and 5 all round
out += [spatter(4, 46, .42), spatter(5, 38, 3.0), spatter(6, 24, 3.0)]
# 6 drops that lead away
a = new()
rng = np.random.default_rng(7)
for k in range(17):
    drop(a, 3 + k * 3.6 + rng.normal(), 32 + 5 * np.sin(k * .5) + rng.normal() * 2.4, rng.uniform(.7, 2.0) * (1.25 - k / 26), .8)
out.append(a)
# 7 dragged: streaks from one end to the other
a = new()
w = 9 + 2.4 * lumps(8, 5)
mid = 32 + 4 * np.sin(X / 13)
fade = np.clip(1.15 - X / 64, 0, 1)
hair = np.random.default_rng(9).random(N)[np.clip((Y - mid + 32).astype(int), 0, N - 1)]
on = (np.abs(Y - mid) < w * (1 - X / 190)) & (hair < .30 + .75 * fade) & (np.random.default_rng(10).random((N, N)) < .55 + fade) & (X > 2)
gray(a, on, .74 + .2 * hair, .45 + .5 * fade)
out.append(a)
# 8 bare and bloody feet
a = new()
rng = np.random.default_rng(11)
for k in range(7):
    x, y = 5 + k * 9, 32 + (6 if k % 2 else -6) + rng.normal()
    gray(a, ((X - x) / 3.2) ** 2 + ((Y - y) / 1.5) ** 2 < 1, .8, .9 - k * .09)
    drop(a, x + 3.8, y, 1.3, .8, .9 - k * .09)
out.append(a)
# 9 broken glass
a = new()
rng = np.random.default_rng(12)
for _ in range(120):
    x, y = 32 + rng.normal() * 13, 32 + rng.normal() * 9
    if 2 < x < 61 and 2 < y < 61:
        c = rng.choice([(170, 196, 204), (206, 224, 228), (112, 140, 150), (238, 246, 246)])
        for k in range(rng.integers(1, 4)):
            a[int(y) + (k % 2), int(x) + k // 2] = (*(np.array(c) / 255), 1)
out.append(a)
# 10 spent cases
a = new()
rng = np.random.default_rng(13)
for _ in range(26):
    x, y = (np.clip(32 + rng.normal(size=2) * 11, 2, 60)).astype(int)
    a[y, x] = (.94, .76, .34, 1)
    dy, dx = ((0, 1), (1, 0), (1, 1))[rng.integers(3)]
    a[y + dy, x + dx] = (.66, .46, .18, 1)
out.append(a)
# 11 paper, 12 what falls out of a shopping bag
a = new()
rng = np.random.default_rng(14)
for _ in range(11):
    x, y = np.clip(32 + rng.normal(size=2) * 14, 6, 57)
    box(a, x, y, rng.uniform(4, 7), rng.uniform(3, 5), rng.choice([(222, 218, 204), (200, 198, 188), (214, 196, 160), (186, 200, 206)]), rng.uniform(0, 3))
out.append(a)
a = new()
rng = np.random.default_rng(15)
box(a, 26, 30, 17, 12, (182, 142, 92), .3)
box(a, 33, 31, 4, 11, (138, 102, 64), .3)
for _ in range(7):
    x, y = 42 + rng.normal() * 7, 34 + rng.normal() * 8
    drop(a, x + .6, y + .8, 2.2, .1, .6)
    a[np.hypot(X - x, Y - y) < 2.1] = (.90, .52, .16, 1)
    a[np.hypot(X - x + .7, Y - y + .7) < .9] = (.98, .72, .34, 1)
for c in ((176, 60, 50), (70, 110, 76), (208, 198, 160), (74, 98, 140)):
    box(a, 38 + rng.normal() * 9, 40 + rng.normal() * 9, 5, 3.4, c, rng.uniform(0, 3))
out.append(a)
# 13 tires that skidded
a = new()
r = np.random.default_rng(16).random((N, N))
for y0 in (20, 43):
    d = np.abs(Y - y0 - 5 * np.sin(X / 22) ** 2)
    gray(a, (d < 3) & (r < .9 - d * .12), .5, np.clip(X / 26, 0, 1) * .75)
out.append(a)
# 14 trodden and torn ground
a = new()
v = lumps(17, 6) + .7 * lumps(18, 14)
edge = np.clip(1.25 - np.maximum(np.abs(X - 32), np.abs(Y - 32)) / 27, 0, 1)
gray(a, v + edge * 1.5 > .75, .78 + .16 * lumps(19, 20), np.clip(edge * 1.2, 0, .85))
r = np.random.default_rng(20)
for _ in range(34):
    x, y, t = *r.uniform(7, 57, 2), r.uniform(0, 3.1)
    u, w = (X - x) * np.cos(t) + (Y - y) * np.sin(t), (Y - y) * np.cos(t) - (X - x) * np.sin(t)
    gray(a, (u / 2.6) ** 2 + (w / 1.2) ** 2 < 1, .5, .8)
out.append(a)
# 15 ash and what the fire threw
a = new()
v = np.hypot(X - 32, Y - 32) + 9 * lumps(21, 7) + 3 * lumps(22, 18)
gray(a, v < 28, np.where(lumps(23, 20) > .55, 1.7, .6 + .2 * lumps(24, 16)), np.clip((30 - v) / 12, 0, .92))
out.append(a)
# 16 a washed-out stain: what stays of blood
a = new()
v = np.hypot(X - 32, (Y - 32) * 1.15) + 6 * lumps(25, 8)
gray(a, (v < 22) & (np.random.default_rng(26).random((N, N)) < .85), .8 + .2 * lumps(27, 14), np.where((v > 17), .75, .45))
out.append(a)
# 17 leaves and dead grass, blown together
a = new()
rng = np.random.default_rng(28)
for _ in range(150):
    x, y = np.clip(32 + rng.normal(size=2) * (15, 11), 1, 61).astype(int)
    c = np.array(rng.choice([(146, 104, 54), (170, 132, 70), (112, 84, 50), (126, 118, 62), (92, 72, 48)])) / 255
    a[y, x] = a[y, x + 1] = (*c, 1)
    if rng.random() < .4:
        a[y + 1, x] = (*(c * .8), 1)
out.append(a)
Image.fromarray((np.clip(np.concatenate(out, 0), 0, 1) * 255).astype(np.uint8), "RGBA").save(os.path.join(HERE, "..", "marks.png"))
print(len(out), "marks")
