"""The gallery of heads that proto::gallery (sim-host) makes portraits of: python3 -I faces_pack.py LIVING UNDEAD HOWLS BRUTES OUT.png

Eight heads to a row, 96 by 96 each: red, green, blue the light on it about a middle gray, and in alpha what
it is of: 255 skin, 204 hair, 153 what is worn, 128 teeth, 102 the eyes, 77 the tongue, 230 raw flesh, 51
nothing. The 48 of the living, then the same as undead, then with their mouths wide open, then 16 brutes. In the first four pixels of an undead one, where
both eyes, the mouth and the chin are (red from the left, green from the top).
"""
import json
import os
import sys
import numpy as np
from PIL import Image, ImageFilter

*DIRS, OUT = sys.argv[1:]
N, ROW = 96, 8
ALL = [(d, n) for d in DIRS for n in range(16 if d.rstrip("/").endswith("brutes") else 48)]
HOW_MANY = len(ALL)
all_ = np.zeros((HOW_MANY // ROW * N, ROW * N, 4), np.uint8)
for k in range(HOW_MANY):
    DIR, n = ALL[k]
    light = np.asarray(Image.open(f"{DIR}/face_{n:02d}.light.png").convert("RGBA"), np.float32) / 255
    parts = np.asarray(Image.open(f"{DIR}/face_{n:02d}.parts.png").convert("RGBA"), np.float32) / 255
    r, g, b, a = np.moveaxis(parts, 2, 0)
    raw = (g > .5) & (b > .5) & (r < .5)
    eye = np.minimum(np.minimum(r, g), b) > .5
    of = np.where(a < .4, 51, np.where(eye, 102, np.where(raw, 230, np.where((r > .5) & (g > .5), 128, np.where((r > .5) & (b > .5), 77, np.where((r >= g) & (r >= b), 255, np.where(g >= b, 204, 153)))))))
    c = light[..., :3].copy()
    if DIR.rstrip("/").endswith("brutes"): # (what is skin and what is flesh is said by its part alone)
        c = np.repeat(c.mean(2, keepdims=True), 3, 2)
    if k >= 48: # (the dark edge that the lids of the living have would look like a pupil)
        wide = np.asarray(Image.fromarray(((of == 102) * 255).astype(np.uint8)).filter(ImageFilter.MaxFilter(7))) > 0
        of = np.where(wide & (of == 255) & (light[..., :3].mean(2) < .30), 102, of)
    for part in (255, 230, 204, 153): # (gray in the middle: whose color it will have is said later)
        m = of == part
        if m.any():
            mid = np.median(c[m], 0)
            c[m] *= mid.mean() / np.maximum(mid, .02)
            c[m] *= .46 / max(np.percentile(c[m].mean(1), 62), .02)
    if k >= 48: # (hair that has not been washed does not shine)
        m = of == 204
        c[m] = np.where(c[m] > .5, .5 + .22 * (1 - np.exp((.5 - c[m]) / .22)), c[m])
    big = np.asarray(Image.fromarray((np.clip(c, 0, 1) * 255).astype(np.uint8)).resize((N, N), Image.BOX))
    near = np.asarray(Image.fromarray(of.astype(np.uint8)).resize((N, N), Image.NEAREST))
    big, near = big.copy(), near.copy()
    spots = f"{DIR}/face_{n:02d}.spots.json"
    if os.path.exists(spots):
        for i, (u, v) in enumerate(json.load(open(spots))):
            big[0, i], near[0, i] = (int(np.clip(u, 0, 1) * 255), int(np.clip(v, 0, 1) * 255), 0), 51
    y, x = k // ROW * N, k % ROW * N
    all_[y:y + N, x:x + N, :3], all_[y:y + N, x:x + N, 3] = big, near
Image.fromarray(all_).save(OUT, optimize=True)
