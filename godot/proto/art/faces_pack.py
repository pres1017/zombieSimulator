"""The gallery of heads that proto::gallery (sim-host) makes portraits of: python3 -I faces_pack.py LIVING UNDEAD HOWLS OUT.png

Eight heads to a row, 96 by 96 each: red, green, blue the light on it about a middle gray, and in alpha what
it is of: 255 skin, 204 hair, 153 what is worn, 128 teeth, 102 the eyes, 77 the tongue, 51 nothing. The 48 of the
living, then the same as undead, then with their mouths wide open. In the first four pixels of an undead one, where
both eyes, the mouth and the chin are (red from the left, green from the top).
"""
import json
import os
import sys
import numpy as np
from PIL import Image, ImageFilter

*DIRS, OUT = sys.argv[1:]
N, ROW, HOW_MANY = 96, 8, 48 * len(DIRS)
all_ = np.zeros((HOW_MANY // ROW * N, ROW * N, 4), np.uint8)
for k in range(HOW_MANY):
    DIR, n = DIRS[k // 48], k % 48
    light = np.asarray(Image.open(f"{DIR}/face_{n:02d}.light.png").convert("RGBA"), np.float32) / 255
    parts = np.asarray(Image.open(f"{DIR}/face_{n:02d}.parts.png").convert("RGBA"), np.float32) / 255
    r, g, b, a = np.moveaxis(parts, 2, 0)
    eye = np.minimum(np.minimum(r, g), b) > .5
    of = np.where(a < .4, 51, np.where(eye, 102, np.where((r > .5) & (g > .5), 128, np.where((r > .5) & (b > .5), 77, np.where((r >= g) & (r >= b), 255, np.where(g >= b, 204, 153))))))
    c = light[..., :3].copy()
    if k >= 48: # (the dark edge that the lids of the living have would look like a pupil)
        wide = np.asarray(Image.fromarray(((of == 102) * 255).astype(np.uint8)).filter(ImageFilter.MaxFilter(7))) > 0
        of = np.where(wide & (of == 255) & (light[..., :3].mean(2) < .30), 102, of)
    for part in (255, 204, 153): # (gray in the middle: whose color it will have is said later)
        m = of == part
        if m.any():
            mid = np.median(c[m], 0)
            c[m] *= mid.mean() / np.maximum(mid, .02)
            c[m] *= .46 / max(np.percentile(c[m].mean(1), 62), .02)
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
