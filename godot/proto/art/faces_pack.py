"""The gallery of heads that proto::gallery (sim-host) makes portraits of: python3 -I faces_pack.py DIR OUT.png

Eight heads to a row, 96 by 96 each: red, green, blue the light on it about a middle gray, and in alpha what
it is of: 255 skin, 204 hair, 153 what is worn, 102 the eyes, 51 nothing.
"""
import sys
import numpy as np
from PIL import Image

DIR, OUT = sys.argv[1:]
N, ROW, HOW_MANY = 96, 8, 48
all_ = np.zeros((HOW_MANY // ROW * N, ROW * N, 4), np.uint8)
for k in range(HOW_MANY):
    light = np.asarray(Image.open(f"{DIR}/face_{k:02d}.light.png").convert("RGBA"), np.float32) / 255
    parts = np.asarray(Image.open(f"{DIR}/face_{k:02d}.parts.png").convert("RGBA"), np.float32) / 255
    r, g, b, a = np.moveaxis(parts, 2, 0)
    eye = np.minimum(np.minimum(r, g), b) > .5
    of = np.where(a < .4, 51, np.where(eye, 102, np.where((r >= g) & (r >= b), 255, np.where(g >= b, 204, 153))))
    c = light[..., :3].copy()
    for part in (255, 204, 153): # (gray in the middle: whose color it will have is said later)
        m = of == part
        if m.any():
            mid = np.median(c[m], 0)
            c[m] *= mid.mean() / np.maximum(mid, .02)
            c[m] *= .46 / max(np.percentile(c[m].mean(1), 62), .02)
    big = np.asarray(Image.fromarray((np.clip(c, 0, 1) * 255).astype(np.uint8)).resize((N, N), Image.BOX))
    near = np.asarray(Image.fromarray(of.astype(np.uint8)).resize((N, N), Image.NEAREST))
    y, x = k // ROW * N, k % ROW * N
    all_[y:y + N, x:x + N, :3], all_[y:y + N, x:x + N, 3] = big, near
Image.fromarray(all_).save(OUT, optimize=True)
