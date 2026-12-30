"""The metal and glass that the controls of Phase 5 are made of: python3 panels_era.py (writes ../ui/*.png).

Each is a small picture whose corners stay and whose sides are stretched (Look.plate).
"""
import os
import numpy as np
from PIL import Image

OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "ui")
R = np.random.default_rng(1998)
METAL = np.array([112, 112, 104.])
NIGHT = np.array([9, 15, 20.])
GREEN = np.array([17, 38, 27.])
GLOW = np.array([158, 214, 92.])


def field(n, base, much=5, rows=True):
    a = np.repeat(np.repeat(base[None, None], n, 0), n, 1) + R.normal(0, much, (n, n, 1)) * .6
    if rows: # (the lines of a tube)
        a[::2] *= .93
    return a


def rim(a, w, metal=METAL, rivets=True, cut=3):
    """A frame of worn metal `w` wide around the picture, its corners cut off."""
    n = len(a)
    y, x = np.mgrid[:n, :n]
    d = np.minimum(np.minimum(x, y), np.minimum(n - 1 - x, n - 1 - y))
    c = np.minimum(x, n - 1 - x) + np.minimum(y, n - 1 - y)
    d = np.minimum(d, c - cut)
    out = np.dstack([a, np.full((n, n), 255.)])
    out[d < 0] = 0
    for k in range(w):
        # dark at the outer edge, bright where light falls on it, dark again within
        s = {0: .16, w - 1: .22}.get(k, 1.0 - .30 * (k - 1))
        on = d == k
        up = (y <= x) & (y <= n - 1 - x) | (x < y) & (x <= n - 1 - y)
        tone = metal * s * np.where(up, 1.12, .74)[..., None]
        worn = R.random((n, n))
        tone = tone * np.where(worn < .22, .72, np.where(worn > .93, 1.25, 1))[..., None]
        tone = np.where((worn > .55)[..., None] & (worn < .62)[..., None] & (0 < k < w - 1), np.array([98, 66, 42.]) * s, tone)
        out[on, :3] = tone[on]
    if rivets and w > 3:
        for i in (w // 2 + 2, n - w // 2 - 3):
            for j in (w // 2 + 2, n - w // 2 - 3):
                out[i - 1:i + 2, j - 1:j + 2, :3] = metal * .42
                out[i - 1, j - 1, :3] = metal * 1.35
                out[i, j, :3] = metal * .9
    return out


def save(name, a):
    Image.fromarray(np.clip(a, 0, 255).astype(np.uint8)).save(os.path.join(OUT, name + ".png"), optimize=True)


def key(lit=0.0, dull=False):
    n = 32
    a = field(n, GREEN * (.72 if dull else 1) + GLOW * .13 * lit, 4)
    y = np.linspace(1.16, .82, n)[:, None, None]
    out = rim(a * y, 4, METAL * (.6 if dull else .85), rivets=False, cut=3)
    if lit:
        yy, xx = np.mgrid[:n, :n]
        d = np.minimum(np.minimum(xx, yy), np.minimum(n - 1 - xx, n - 1 - yy))
        d = np.minimum(d, np.minimum(xx, n - 1 - xx) + np.minimum(yy, n - 1 - yy) - 3)
        for k, s in ((2, .75), (3, 1.0), (4, .75), (5, .42), (6, .24), (7, .13)):
            on = d == k
            out[on, :3] = out[on, :3] * (1 - s * lit) + GLOW * s * lit * (1.0 if k != 3 else 1.12)
    return out


os.makedirs(OUT, exist_ok=True)
save("frame", rim(field(48, NIGHT * .55 + GREEN * .45, 4), 5, cut=4))
save("page", field(32, NIGHT * .8, 3))
save("bar", rim(field(48, GREEN * .85, 4), 5, cut=2))
save("section", rim(field(32, NIGHT, 3), 3, METAL * .8, rivets=False, cut=3))
save("band", field(16, GREEN * 1.15, 4))
save("key", key())
save("key_down", key(.55))
save("key_lit", key(1.0))
save("key_off", key(dull=True))
photo = rim(np.zeros((40, 40, 3)), 5, cut=2, rivets=False)
photo[5:-5, 5:-5] = 0
save("photo", photo)
