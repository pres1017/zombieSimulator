"""The people of Phase 5, last step: every figure in every pose of figures.py, as one matrix a bone, and all the
small pictures in one. Run by people.sh:   python3 -I people_pack.py DIR [--look]

Writes DIR/people.json (read by tools/people.gd, which makes Godot's own files of it) and ../people.png.
"""
import json
import os
import sys
import numpy as np
from PIL import Image

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import figures as F  # noqa: E402
from people import BONES  # noqa: E402

DIR = sys.argv[1]
NAMES = ["man_a", "man_b", "man_c", "woman_a", "woman_b", "woman_c", "boy", "girl"]
KIND = [0, 0, 0, 1, 1, 1, 2, 2]
SIDE = 256
SKIN, HAIR, TOP, BOTTOM, FIXED = range(5)
B = {n: k for k, n in enumerate(BONES)}
ITEMS = 3  # a long gun, a handgun, something to swing: bones of their own, nowhere unless the pose holds them
ALL = len(BONES) + ITEMS
HOLDS = dict(rifle=0, fend=0, low=0, load=0, pistol=1, lowp=1, guard=2, swing=2)
unit = lambda v: v / max(np.linalg.norm(v), 1e-9)


def arc(a, b):
    """The shortest turn from one direction to another."""
    a, b = unit(a), unit(b)
    v, c = np.cross(a, b), a @ b
    if c < -.9999:
        side = unit(np.cross(a, [1, 0, 0]) if abs(a[0]) < .9 else np.cross(a, [0, 1, 0]))
        return 2 * np.outer(side, side) - np.eye(3)
    k = np.array([[0, -v[2], v[1]], [v[2], 0, -v[0]], [-v[1], v[0], 0]])
    return np.eye(3) + k + k @ k / (1 + c)


def frame(up, ahead):
    up = unit(up)
    x = unit(np.cross(up, ahead))
    return np.stack([x, up, np.cross(x, up)], 1)


def bones(j, kind, pose, k):
    """R and t for each bone: a vertex v of the figure at rest comes to R v + t."""
    name = F.BODIES[kind]
    caps = [(np.array([-a[0], *a[1:]]), np.array([-b[0], *b[1:]]), *r) for a, b, *r in F.skeleton(name, pose, k)]
    laid = pose in F.LAID
    n = 6 if name == "woman" else 5
    hip, chest = caps[0][0], caps[0][1]
    spine = unit(chest - hip)
    ahead = dict(lie=[0, 1, 0], back=[0, 1, 0], curl=[1, 0, 0], writhe=[0, 1, 0], limp=[0, 1, 0], supine=[0, 1, 0], corpse=[0, -1, 0], crawl=[0, -1, 0]).get(pose, [0, 0, 1])
    T = frame(spine, np.array(ahead, float))
    P = T if laid else frame(unit(spine + np.array([0, 1., 0]) * (0 if pose in ("sit", "crouch", "cower", "feed", "buckle", "sprawl") else 1)), np.array([0, 0, 1.]))
    H = arc(T[:, 1], unit(caps[2][1] - caps[2][0])) @ T
    R, at = {}, {}
    rest = lambda a, b: j[b] - j[a]
    hipat = (caps[n + 6][0] + caps[n + 9][0]) / 2 * 1.0
    long = (np.linalg.norm(rest("lthigh", "lknee")) + np.linalg.norm(rest("lknee", "lankle"))) / (.86 * {"man": 1, "woman": .94, "child": .66}[name])
    hipat = hipat * np.array([1, long, 1])
    R["pelvis"], at["pelvis"] = P, (j["hip"], hipat)
    waist = hipat + P @ rest("hip", "waist")
    R["torso"], at["torso"] = T, (j["waist"], waist)
    R["head"], at["head"] = H, (j["neck"], waist + T @ rest("waist", "neck"))
    # theirs on the left is whichever of the two is on that side of the chest
    a0, a1 = caps[n][0], caps[n + 3][0]
    swap = (a0 - a1) @ T[:, 0] < 0
    for s, q in (("l", 1 if swap else 0), ("r", 0 if swap else 1)):
        up, fore = caps[n + 3 * q], caps[n + 3 * q + 1]
        sh = waist + T @ rest("waist", s + "arm")
        A = arc(T @ rest(s + "arm", s + "elbow"), up[1] - up[0]) @ T
        el = sh + A @ rest(s + "arm", s + "elbow")
        E = arc(A @ rest(s + "elbow", s + "wrist"), fore[1] - fore[0]) @ A
        wr = el + E @ rest(s + "elbow", s + "wrist")
        R[s + "arm"], at[s + "arm"] = A, (j[s + "arm"], sh)
        R[s + "fore"], at[s + "fore"] = E, (j[s + "elbow"], el)
        R[s + "hand"], at[s + "hand"] = arc(E @ rest(s + "wrist", s + "palm"), fore[1] - fore[0]) @ E, (j[s + "wrist"], wr)
        th, sh_, ft = caps[n + 6 + 3 * q:n + 9 + 3 * q]
        hp = hipat + P @ rest("hip", s + "thigh")
        U = arc(P @ rest(s + "thigh", s + "knee"), th[1] - th[0]) @ P
        kn = hp + U @ rest(s + "thigh", s + "knee")
        S = arc(U @ rest(s + "knee", s + "ankle"), sh_[1] - sh_[0]) @ U
        an = kn + S @ rest(s + "knee", s + "ankle")
        R[s + "thigh"], at[s + "thigh"] = U, (j[s + "thigh"], hp)
        R[s + "shin"], at[s + "shin"] = S, (j[s + "knee"], kn)
        flat = unit(rest(s + "ankle", s + "toe") * [1, 0, 1])
        R[s + "foot"], at[s + "foot"] = arc(S @ flat, ft[1] - ft[0]) @ S, (j[s + "ankle"], an)
    out = np.zeros((ALL, 3, 4))
    for b, r in R.items():
        a, p = at[b]
        out[B[b]] = np.column_stack([r, p - r @ a])
    if pose in HOLDS:
        i = HOLDS[pose]
        gun = caps[n + 12]
        d = unit(gun[1] - gun[0])
        q = (0 if not swap else 1), (1 if not swap else 0)
        hand = lambda s: out[B[s + "hand"]] @ np.append(j[s + "palm"], 1)
        rh, lh = caps[n + 3 * q[1] + 1][1], caps[n + 3 * q[0] + 1][1]
        both = pose in ("pistol", "lowp", "guard", "swing", "fend", "load")
        mine, theirs = ((hand("r") + hand("l")) / 2, (rh + lh) / 2) if both else (hand("r"), rh)
        g = frame(np.array([0, 1., 0]) if abs(d[1]) < .9 else np.array([0, 0, -1.]), d)
        g = np.stack([np.cross(g[:, 1], d), g[:, 1], d], 1)
        g[:, 0] = unit(g[:, 0])
        g[:, 1] = np.cross(d, g[:, 0])
        out[len(BONES) + i] = np.column_stack([g, mine + (gun[0] - theirs) * .8])
    return out


def items():
    """What is held: boxes along +z, from where the first capsule begins. (bone, from, to, color)"""
    iron, wood = (.13, .13, .15), (.36, .24, .15)
    return [(0, (-.022, -.075, -.02), (.022, .01, .26), wood), (0, (-.018, -.02, .2), (.018, .03, .5), iron), (0, (-.010, .0, .5), (.010, .022, .80), iron),
            (1, (-.015, -.02, -.02), (.015, .025, .20), iron), (1, (-.014, -.11, -.03), (.014, .0, .03), wood),
            (2, (-.017, -.017, -.10), (.017, .017, .30), wood), (2, (-.028, -.028, .30), (.028, .028, .62), wood)]


def posed(f, m):
    w = f["w"]
    return np.einsum("nb,bij,nj->ni", w, m, np.column_stack([f["v"], np.ones(len(w))])), np.einsum("nb,bij,nj->ni", w, m[..., :3], f["n"])


def figure(k, name):
    z = np.load(f"{DIR}/{name}.low.npz")
    j = {n[6:]: z[n] for n in z.files if n.startswith("joint_")}
    v, n, uv, w, tri = z["v"], z["n"], z["uv"].copy(), np.pad(z["w"], ((0, 0), (0, ITEMS))), z["tri"]
    part = np.zeros(len(v), int)
    part[tri.ravel()] = np.repeat(z["part"], 3)
    # the picture: how each spot differs from the middle color of what it is of; half is the same
    col = np.asarray(Image.open(f"{DIR}/{name}.color.png").convert("RGB")).astype(float) / 255
    alpha = np.asarray(Image.open(f"{DIR}/{name}.alpha.png").convert("L")).astype(float) / 255
    ao = np.asarray(Image.open(f"{DIR}/{name}.shade.png").convert("L")).astype(float) / 255
    S = len(col)
    of = np.full((S, S), -1)
    for t, p in zip(tri, z["part"]):
        fill(of, uv[t] * [S, -S] + [0, S], p)
    for p in (SKIN, HAIR, TOP, BOTTOM):
        on = (of == p) & (alpha > .5)
        if on.any():
            m = np.median(col[on], 0)
            loud = np.percentile(col[on].mean(-1), 90) > 3 * np.percentile(col[on].mean(-1), 10)  # (stripes)
            # (what lies between the islands goes with the nearest of them: the bake ran over by some pixels)
            col[of == p] = .5 * (col[of == p] / np.maximum(m, .02)) ** (.8 if p == SKIN else .7 if p == HAIR else .4 if loud and p == TOP else .8)
    col[of == FIXED] *= .5
    col = col * (.42 + .58 * ao[..., None] ** 1.2)
    out = of < 0
    for _ in range(8):  # grow the islands
        for d, ax in ((1, 0), (-1, 0), (1, 1), (-1, 1)):
            near = np.roll(~out, d, ax) & out
            col[near] = np.roll(col, d, ax)[near]
            alpha[near] = np.roll(alpha, d, ax)[near]
            out &= ~near
    pic = np.dstack([col, np.where(np.isin(of, (SKIN, TOP, BOTTOM, FIXED)), 1, alpha)])
    q = S // SIDE
    pic = pic.reshape(SIDE, q, SIDE, q, 4).mean((1, 3))
    # iron and wood for what they hold: two spots in the corner
    vs, ns, us, ws, ps, ts = [v], [n], [uv], [w], [part], [tri]
    size = 1.24 / 1.75 if KIND[k] == 2 else 1
    for b, lo, hi, c in items():
        lo, hi = np.array(lo) * size, np.array(hi) * size
        for ax in range(3):
            for sgn in (-1, 1):
                a, e = [(1, 2), (2, 0), (0, 1)][ax]
                quad = np.array([[lo, hi][sgn > 0]] * 4, float)
                for i, (p, r) in enumerate(((0, 0), (1, 0), (1, 1), (0, 1))[::sgn]):
                    quad[i, a], quad[i, e] = (lo, hi)[p][a], (lo, hi)[r][e]
                nn = np.zeros(3)
                nn[ax] = sgn
                at = sum(len(x) for x in vs)
                ww = np.zeros((4, ALL))
                ww[:, len(BONES) + b] = 1
                vs.append(quad); ns.append(np.tile(nn, (4, 1))); us.append(np.full((4, 2), -1.0 - (c[0] > .2)))
                ws.append(ww); ps.append(np.full(4, FIXED)); ts.append(np.array([[at, at + 1, at + 2], [at, at + 2, at + 3]]))
    f = dict(v=np.concatenate(vs), n=np.concatenate(ns), uv=np.concatenate(us), w=np.concatenate(ws), part=np.concatenate(ps), tri=np.concatenate(ts), pic=pic)
    body = f["w"][:, :len(BONES)].sum(1) > .5
    M = []
    for pose, step in F.POSES + F.MORE:
        m = bones(j, KIND[k], pose, step)
        if pose in F.TURNED:
            m = np.diag([-1., 1, -1]) @ m
        low = posed(f, m)[0][body, 1].min()
        up = (.015 if pose in F.LAID else .05 if pose == "run" and step in (0, 3) else 0) - low
        m[:, 1, 3] += up * (np.abs(m[:, :, :3]).sum((1, 2)) > 0)
        M.append(m)
    f["m"] = np.array(M)
    return f


def fill(img, p, value):
    x0, y0 = np.floor(p.min(0)).astype(int).clip(0)
    x1, y1 = np.ceil(p.max(0)).astype(int)
    y, x = np.mgrid[y0:min(y1 + 1, len(img)), x0:min(x1 + 1, len(img))]
    a, b, c = p
    d = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
    if abs(d) < 1e-9 or not x.size:
        return
    u = ((x + .5 - a[0]) * (c[1] - a[1]) - (y + .5 - a[1]) * (c[0] - a[0])) / d
    v = ((b[0] - a[0]) * (y + .5 - a[1]) - (b[1] - a[1]) * (x + .5 - a[0])) / d
    img[y, x] = np.where((u > -.02) & (v > -.02) & (u + v < 1.02), value, img[y, x])


def picture(f, m, turn, tints, size=(220, 150), ppm=78, pitch=.45):
    """A look at one of them, to judge them by: not what the game draws."""
    v, n = posed(f, m)
    c, s = np.cos(turn), np.sin(turn)
    Y = np.array([[c, 0, s], [0, 1, 0], [-s, 0, c]])
    X = np.array([[1, 0, 0], [0, np.cos(pitch), -np.sin(pitch)], [0, np.sin(pitch), np.cos(pitch)]])
    v, n = v @ (X @ Y).T, n @ Y.T
    H, W = size
    p = np.stack([v[:, 0] * ppm + W / 2, H - 18 - v[:, 1] * ppm, v[:, 2]], 1)
    img, z = np.tile(np.array([.22, .24, .25]), (H, W, 1)), np.full((H, W), -9.)
    light = unit(np.array([-.5, .8, .5]))
    for t in f["tri"]:
        a, b, c = p[t]
        d = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
        if abs(d) < 1e-6:
            continue
        x0, x1 = int(max(min(a[0], b[0], c[0]), 0)), int(min(max(a[0], b[0], c[0]) + 1, W))
        y0, y1 = int(max(min(a[1], b[1], c[1]), 0)), int(min(max(a[1], b[1], c[1]) + 1, H))
        if x0 >= x1 or y0 >= y1:
            continue
        y, x = np.mgrid[y0:y1, x0:x1] + .5
        u = ((x - a[0]) * (c[1] - a[1]) - (y - a[1]) * (c[0] - a[0])) / d
        w = ((b[0] - a[0]) * (y - a[1]) - (b[1] - a[1]) * (x - a[0])) / d
        k = np.stack([1 - u - w, u, w], -1)
        depth = k @ p[t, 2]
        on = (k > -1e-6).all(-1) & (depth > z[y0:y1, x0:x1])
        uv = f["uv"][t]
        if uv[0, 0] < 0:
            q = np.tile(np.array([.13, .13, .15, 1]) if uv[0, 0] > -1.5 else np.array([.36, .24, .15, 1]), (*on.shape, 1)) * [.5, .5, .5, 1]
        else:
            g = (k @ uv) * [SIDE, -SIDE] + [0, SIDE]
            q = f["pic"][g[..., 1].astype(int).clip(0, SIDE - 1), g[..., 0].astype(int).clip(0, SIDE - 1)]
        on &= q[..., 3] > .5
        no = k @ n[t]
        lum = .55 + .6 * np.clip(no @ light, -.2, 1)
        part = f["part"][t[0]]
        tint = np.ones(3) if part == FIXED else tints[part]
        img[y0:y1, x0:x1][on] = (q[..., :3] * 2 * tint * lum[..., None])[on]
        z[y0:y1, x0:x1][on] = depth[on]
    return (img.clip(0, 1) * 255).astype(np.uint8)


if __name__ == "__main__":
    figs = [figure(k, n) for k, n in enumerate(NAMES)]
    sheet = np.zeros((SIDE * 2, SIDE * 4, 4))
    for k, f in enumerate(figs):
        y, x = divmod(k, 4)
        sheet[y * SIDE:(y + 1) * SIDE, x * SIDE:(x + 1) * SIDE] = f["pic"]
    Image.fromarray((sheet.clip(0, 1) * 255 + .5).astype(np.uint8), "RGBA").save(f"{HERE}/../people.png")
    out = []
    for k, (n, f) in enumerate(zip(NAMES, figs)):
        w = np.argsort(-f["w"], 1)[:, :2]
        a = np.take_along_axis(f["w"], w[:, :1], 1)[:, 0]
        uv = f["uv"] * [1, -1] + [0, 1]
        y, x = divmod(k, 4)
        uv = np.where(f["uv"] < 0, f["uv"], (uv + [x, y]) / [4, 2])
        out.append(dict(name=n, v=f["v"].round(5).ravel().tolist(), n=f["n"].round(4).ravel().tolist(), uv=uv.round(6).ravel().tolist(),
                        bones=np.column_stack([w[:, 0], w[:, 1], a.round(3), f["part"]]).ravel().tolist(), tri=f["tri"][:, ::-1].ravel().tolist(),
                        poses=f["m"].round(5).reshape(-1).tolist()))
    json.dump(dict(bones=ALL, poses=len(F.POSES + F.MORE), figures=out), open(f"{DIR}/people.json", "w"))
    print("PEOPLE", [len(f["tri"]) for f in figs])
    if "--look" in sys.argv:
        hexc = lambda h: np.array([h >> 16, h >> 8 & 255, h & 255]) / 255
        tints = [[hexc(c) for c in t] for t in ((0xe4b48c, 0x4a3226, 0x5a7490, 0x44587a), (0x92603f, 0x2a2120, 0x7a8a5c, 0x5a5248), (0xd49c74, 0x2a2120, 0xd8d4c8, 0x34405a),
                                                 (0xf0c8a0, 0x9a6e3e, 0xa84436, 0x44587a), (0xb87e58, 0x4a3226, 0x7c5a78, 0x2e2e34), (0xe4b48c, 0x2a2120, 0xc89a3c, 0x34405a),
                                                 (0xf0c8a0, 0x6e4a30, 0xc89a3c, 0x44587a), (0xd49c74, 0x2a2120, 0xb8705c, 0x7a5a44))]
        P = {(p, k): i for i, (p, k) in enumerate(F.POSES + F.MORE)}
        rows = [[picture(f, f["m"][0], t, tt) for t in (0.5,)] + [picture(f, f["m"][P[q]], .7, tt) for q in sys.argv[3].split(",") for q in [(q.split(".")[0], int(q.split(".")[1]))]] for f, tt in zip(figs, tints)]
        Image.fromarray(np.concatenate([np.concatenate(r, 1) for r in rows])).save(f"{DIR}/look.png")
