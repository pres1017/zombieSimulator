"""The same people and undead, refined for the close-range experiment (docs/phase-3f-close-look.md): shoulders and
a waist instead of one round body, thinner limbs and necks, smaller heads and hands, weight on one leg, no black
line about them, cloth that is not quite even. Same poses, same places in the sheet, so either sheet serves.
Run `python3 godot/proto/art/figures_fine.py [body pose step side ...]` (with names: only a trial picture)."""
import os
import sys
from multiprocessing import Pool
import numpy as np
from PIL import Image
import figures as F
from figures import ARMED, SKIN, HAIR, TOP, BOTTOM, DARK, W, H, PX, PITCH, LAID, DEAD, BODIES, POSES, rot

# How each stands when at rest: hips to a side, a shoulder lower, one knee loose, the head a little turned
# (the number of the leg that bears, how far the hip goes over it, how far the shoulders lean back against that)
REST = {"stand": (1, .035, -.05), "arms": (0, .03, -.04), "hips": (1, .045, -.06), "look": (0, .03, -.03), "work": (1, .02, -.03),
        "slack": (0, .06, .10), "aside": (1, .07, .12), "sag": (0, .06, -.12), "gape": (1, .05, .10)}


def caps(body, pose, k):
    s = {"man": 1.0, "woman": .94, "child": .66}[body]
    bulk = {"man": 1.0, "woman": .86, "child": .84}[body]
    old = F.skeleton(body, pose, k)
    trunk, pelvis, neck, head, cap = old[:5]
    long_hair = body == "woman"
    limbs = old[6:] if long_hair else old[5:]
    arms, legs, held = limbs[:6], limbs[6:12], limbs[12:]
    # the frame of the trunk
    hip, chest = np.array(trunk[0]), np.array(trunk[1])
    up = chest - hip
    up /= np.linalg.norm(up) + 1e-9
    a0, a1 = np.array(arms[0][0]), np.array(arms[3][0])
    side = a1 - a0
    side /= np.linalg.norm(side) + 1e-9
    fwd = np.cross(side, up)
    if pose in REST:
        bears, over, back = REST[pose]
        to = side * (over * s * (1 if bears else -1))
        way = -1 if bears else 1
        drop = lambda p: -abs(back) * s * .5 * max(0, way * float((p - chest) @ side) / (.2 * s)) * up
        shift = lambda q: [(np.array(a) + to * f, np.array(b) + to * g, *r) for (a, b, *r), (f, g) in q]
        trunk, pelvis = shift([(trunk, (1, .35)), (pelvis, (1, 1))])
        neck, head, cap = shift([(neck, (.35, .2)), (head, (.2, .2)), (cap, (.2, .2))])
        if long_hair:
            old[5] = shift([(old[5], (.2, .2))])[0]
        arms = shift([(c, (.35, .35)) for c in arms])
        arms = [(a + drop(a), b + drop(a), *r) for a, b, *r in arms]
        # the leg that bears is straight, the other loose, its knee before it
        new = []
        for n in (0, 1):
            t, c, f = legs[3 * n:3 * n + 3]
            sgn = 1 if n else -1
            loose = n != bears
            out = side * sgn * (.05 if loose else -.012) * s + fwd * (.05 if loose else 0) * s
            knee = np.array(t[1]) + to * .6 + (fwd * .055 + side * sgn * .02) * s * loose
            new += [(np.array(t[0]) + to, knee, *t[2:]), (knee, np.array(c[1]) + out, *c[2:]),
                    (np.array(f[0]) + out, np.array(f[1]) + out + side * sgn * .03 * s, *f[2:])]
        legs = new
        hip, chest = np.array(trunk[0]), np.array(trunk[1])
    if pose in DEAD and pose not in LAID:                # a shoulder has come down, the head goes with it
        low = side * -.02 * s - up * .055 * s
        arms = [(np.array(a) + low, np.array(b) + low * 1.3, *r) for a, b, *r in arms[:3]] + list(arms[3:])
        tip = side * -.045 * s - up * .02 * s + fwd * .03 * s
        neck = (neck[0], np.array(neck[1]) + tip, *neck[2:])
        head, cap = [(np.array(c[0]) + tip, np.array(c[1]) + tip, *c[2:]) for c in (head, cap)]
        if long_hair:
            old[5] = (np.array(old[5][0]) + tip, np.array(old[5][1]) + tip * 1.6, *old[5][2:])
    out = []
    wide = {"man": .108, "woman": .088, "child": .095}[body] * s
    hips = {"man": .068, "woman": .085, "child": .070}[body] * s
    deep = {"man": .098, "woman": .088, "child": .092}[body] * s
    # chest, waist and hips, each as wide as it is
    w0, w1 = .06 * s, .40 * s
    out.append((chest - side * wide - up * .055 * s, chest + side * wide - up * .055 * s, deep, deep, TOP, .9))
    for g in (-1, 1):
        out.append((hip + up * .06 * s + side * g * hips * .75, chest + side * g * wide * .72 - up * .05 * s, deep * .94, deep * .98, TOP, .9))
    # (what is worn above hangs over what is worn below)
    out.append((hip - up * .035 * s - side * hips, hip - up * .035 * s + side * hips, deep * 1.02, deep * 1.02, TOP, .7))
    p = hip - up * .10 * s
    out.append((p - side * hips, p + side * hips, deep * .97, deep * .97, BOTTOM, .3))
    # from the neck to the shoulders it slopes
    n0 = chest + up * .080 * s
    for a in (arms[0][0], arms[3][0]):
        out.append((n0, np.array(a) - up * .030 * s, .046 * s, .050 * s, TOP, .8))
    n1 = np.array(neck[1])
    out.append((chest + up * .06 * s, n1, .046 * s, .042 * s, SKIN, .8))
    r = head[2] * (.84 if body != "child" else .90)
    face = np.array(head[0])
    crown = face - np.array(neck[0])
    crown /= np.linalg.norm(crown) + 1e-9
    n = len(out)
    out.append((face - crown * .045 * s, face + crown * .022 * s, r * .80, r * .97, SKIN, .7))
    q = np.array(cap[0])
    out.append((q + (face - q) * .1, np.array(cap[1]) - crown * .02 * s, r * .98, r * .99, HAIR, .3))
    if long_hair:
        out.append((np.array(old[5][0]) + (face - np.array(old[5][0])) * .15, old[5][1], r * .80, r * .42, HAIR, .3))
    for m in (0, 3):
        u, f, h = arms[m:m + 3]
        out.append((np.array(u[0]) - up * .028 * s, u[1], .056 * s * bulk + .004, .041 * s, TOP, .5))
        mid = np.array(f[0]) + (np.array(f[1]) - np.array(f[0])) * .5
        out.append((f[0], mid, .040 * s, .035 * s, f[4], 1.))
        out.append((mid, f[1], .035 * s, .027 * s, f[4], 1.))
        out.append((h[0], np.array(h[0]) + (np.array(h[1]) - np.array(h[0])) * 1.5, .031 * s, .024 * s, SKIN, 1.))
    for m in (0, 3):
        t, c, f = legs[m:m + 3]
        out.append((t[0], t[1], .076 * s * bulk + .004, .054 * s * bulk + .003, BOTTOM, .5))
        out.append((c[0], c[1], .054 * s * bulk + .003, .043 * s, BOTTOM, .6))
        out.append((f[0], f[1], .042 * s, .036 * s, DARK, .2))
    return out + [(a, b, r0 * .9, r1 * .9, *r) for a, b, r0, r1, *r in held], n


def draw(job):
    body, pose, k, d = job
    body_, face = caps(body, pose, k)
    ang = -d * np.pi / 4
    w = np.array([0, np.cos(PITCH), -np.sin(PITCH)])
    v = np.array([0, np.sin(PITCH), np.cos(PITCH)])
    feet = 14 if pose not in LAID else 24
    yy, xx = np.mgrid[0:H, 0:W]
    ox, oy = (xx - W / 2 + .5) / PX, (H - feet - yy - .5) / PX
    o = ox[..., None] * np.array([1., 0, 0]) + oy[..., None] * w + 3 * v
    small = 1.
    steps = range(6 if (pose, 2) in POSES else 2 if (pose, 1) in POSES else 1)
    every = [c for n in steps for c in caps(body, pose, n)[0][:-1 if pose in ARMED else None]]
    if pose in LAID:
        far = max(np.hypot(p[0], p[2]) + q for a, b, r0, r1, *_ in every for p, q in ((a, r0), (b, r1)))
        small = min(.86, (W / 2 - 1) / PX / far)
    else:
        ends = [(p, q) for a, b, r0, r1, *_ in every for p, q in ((a, r0), (b, r1))]
        most = (W / 2 - 1.5) / PX
        by = min(0, most - max(p[2] + q for p, q in ends)) + max(0, max(q - p[2] for p, q in ends) - most)
        by = min(by, min((H - feet - 2) / PX - p[1] * w[1] + p[2] * w[2] - q for p, q in ends) / -w[2])
        if pose == "fall":                               # (the legs go out before them)
            by = min(by, min((feet - 1.5) / PX + p[1] * w[1] + p[2] * w[2] - q for p, q in ends) / -w[2])
        body_ = [(a + np.array([0, 0, by]), b + np.array([0, 0, by]), *rest) for a, b, *rest in body_]
    best = np.full((H, W), 1e9)
    part = np.full((H, W), -1)
    blood = np.zeros((H, W))
    nrm = np.zeros((H, W, 3))
    along = np.zeros((H, W))
    for a, b, r0, r1, pt, bl in body_:
        a, b, r0, r1 = rot(a * small, ang, "y"), rot(b * small, ang, "y"), r0 * small, r1 * small
        t = np.full((H, W), 1.2)
        for _ in range(24):
            p = o - v * t[..., None]
            ab = b - a
            h = np.clip(((p - a) @ ab) / max(1e-9, ab @ ab), 0, 1)
            q = p - a - h[..., None] * ab
            dist = np.linalg.norm(q, axis=-1) - (r0 + (r1 - r0) * h)
            t = t + np.clip(dist, -.05, 1)
        hit = (np.abs(dist) < .008) & (t < best)
        best, part, blood, along = (np.where(hit, x, y) for x, y in ((t, best), (pt, part), (bl, blood), (h, along)))
        nrm = np.where(hit[..., None], q / (np.linalg.norm(q, axis=-1, keepdims=True) + 1e-9), nrm)
    if pose in ARMED:
        part[[0, -1]] = part[:, [0, -1]] = -1
    solid = part >= 0
    assert not (solid[0].any() or solid[-1].any() or solid[:, 0].any() or solid[:, -1].any()), f"cut off: {job}"
    light = np.array([-.50, .80, .33])
    light /= np.linalg.norm(light)
    lum = .47 + .50 * np.clip(nrm @ light, -.4, 1)
    for dy, dx in ((1, 0), (0, 1), (0, -1)):
        near = np.roll(np.roll(best, dy, 0), dx, 1)
        lum = np.where(solid & (best - near > .05) & (near < 1e8), lum * .72, lum)
    # cloth hangs in folds, and is not of one tone
    folds = np.random.default_rng(BODIES.index(body) * 3 + 2).random((13, 9))
    fold = folds[(yy // 2) % 13, ((xx + yy // 3) // 3) % 9]
    cloth = (part == TOP) | (part == BOTTOM)
    lum = np.where(cloth, lum * (.90 + .17 * fold), lum)
    lum = np.where(part == HAIR, lum * (.86 + .24 * folds[(yy + xx) % 13, xx % 9]), lum)
    # what is lower gets less of the sky
    lum = np.where(solid & (part != SKIN), lum * np.clip(.90 + .10 * (H - feet - yy) / 24, .84, 1), lum)
    knit = np.array([[0, .5], [.75, .25]])[yy % 2, xx % 2] - .375
    lum = np.round(lum * 9 + knit * .7) / 9
    seedp = np.random.default_rng(BODIES.index(body) + 5).random((8, 6))
    spots = seedp[(yy // 5) % 8, (xx // 4) % 6]
    bl = np.where(solid, np.clip((spots * blood - .28) * 2.6, 0, 1), 0)
    if pose in DEAD:
        tears = np.random.default_rng(BODIES.index(body) + 11).random((9, 7))
        rent = tears[(yy // 3) % 9, (xx // 3) % 7]
        part = np.where((part == TOP) & (rent > .88), SKIN, part)
        part = np.where((part == BOTTOM) & (rent > .94), SKIN, part)
        lum = np.where((part == SKIN) & (rent > .88), lum * .82, lum)
        lum = np.where(((part == TOP) | (part == BOTTOM)) & (rent < .30), lum * .76, lum)
    dark = (part == DARK).astype(float)
    # the edge away from the light is a deeper tone of what is there itself: nothing goes round it
    for dy, dx, much in ((-1, 0, .80), (0, -1, .86)):
        out_ = ~np.roll(np.roll(solid, dy, 0), dx, 1)
        lum = np.where(solid & out_, lum * much, lum)
    if pose not in LAID and d in (0, 1, 7):
        # no eyes, two shadows under the brow
        c = rot(np.array(body_[face][0]), ang, "y")
        for sx in (-1, 1):
            e = rot(np.array(body_[face][1]) + np.array([sx * .040, -.012, .09]), ang, "y")
            if (e - c) @ v > .02:
                px, py = int(round(e[0] * PX + W / 2 - .5)), int(round(H - feet - .5 - (e @ w) * PX))
                if part[py, px] == SKIN:
                    lum[py, px] *= .50 if pose in DEAD else .62
    shade = np.zeros((H, W, 4))
    shade[..., 0] = np.where(solid, np.clip(lum, 0, 1), .30)
    shade[..., 1] = bl
    shade[..., 2] = dark * .82
    shade[..., 3] = solid
    parts = np.zeros((H, W, 4))
    dark = part == DARK
    for ch, pt in enumerate((SKIN, HAIR, TOP)):
        parts[..., ch] = (part == pt) & ~dark
    parts[..., 3] = 1 - ((part == BOTTOM) & ~dark)
    # (the colors go on a little outside, for smaller copies)
    for _ in range(2):
        empty = ~(parts[..., :3].any(-1) | (parts[..., 3] < 1) | dark)
        for dy, dx in ((1, 0), (-1, 0), (0, 1), (0, -1)):
            m = empty & np.roll(np.roll(~empty, dy, 0), dx, 1)
            parts[m] = np.roll(np.roll(parts, dy, 0), dx, 1)[m]
            shade[m, 0] = np.roll(np.roll(shade[..., 0], dy, 0), dx, 1)[m]
    return shade, parts


def trial(names):
    """A few of them in plain colors, the old sheet's above the new one's."""
    cols = np.array([(.86, .66, .5), (.3, .2, .15), (.42, .48, .42), (.27, .31, .40)])
    rows = []
    for fn in (F.draw, draw):
        row = []
        for n in names:
            b, p, k, d = n.split(".")
            s, q = fn((b, p, int(k), int(d)))
            c = q[..., :1] * cols[0] + q[..., 1:2] * cols[1] + q[..., 2:3] * cols[2] + (1 - q[..., 3:]) * cols[3]
            c = c * s[..., :1] * 1.3 * (1 - s[..., 2:3]) + s[..., 2:3] * .08
            row.append(np.where(s[..., 3:] > .5, c, (.38, .40, .24)))
        rows.append(np.concatenate(row, 1))
    Image.fromarray((np.clip(np.concatenate(rows), 0, 1) * 255).astype(np.uint8)).resize((W * len(names) * 5, H * 10), 0).save("/tmp/fine.png")


if __name__ == "__main__":
    if len(sys.argv) > 1:
        trial(sys.argv[1:])
        sys.exit()
    jobs = [(b, p, k, d) for b in BODIES for p, k in POSES for d in range(8)]
    with Pool() as pool:
        got = pool.map(draw, jobs, chunksize=8)
    rows = -(-len(BODIES) * len(POSES) // 4)
    for which, name in ((0, "shade"), (1, "parts")):
        sheet = np.zeros((rows * H, 32 * W, 4))
        if which:
            sheet[..., 3] = 1
        for n, g in enumerate(got):
            f, d = n // 8, n % 8
            y, x = f // 4 * H, (f % 4 * 8 + d) * W
            sheet[y:y + H, x:x + W] = g[which]
        path = os.path.join(F.HERE, "..", f"figures_{name}_fine.png")
        Image.fromarray((sheet * 255 + .5).astype(np.uint8), "RGBA").save(path)
