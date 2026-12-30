"""What has become of the heads of the undead, for faces_blender.py: the hair of all (`tousled`), and the brutes (`all_of`,
for the folder `brutes`).

A brute's is the head of an undead person, out of shape: swollen to one side, the jaw torn loose and hanging askew, the cheek open
to the teeth, the scalp to the bone, one eye pushed out and the other grown over or gone. Each of the sixteen another way.
Everything here is in the figure's own space: x to their left, y up, z the way they look.
"""
import bmesh
import bpy
import numpy as np
from mathutils import Matrix, Vector, noise


def step(a, b, x):
    t = np.clip((x - a) / (b - a), 0, 1)
    return t * t * (3 - 2 * t)


class Brute:
    def __init__(self, n, z):
        r = self.r = np.random.default_rng(400 + n)
        self.n = n
        J = {k: np.array(z[f"joint_{k}"], float) for k in ("neck", "crown", "skull", "mouth", "chin", "leye", "reye")}
        self.J = J
        s = self.s = 1 if n % 2 else -1 # (the side that has it worst)
        # (their left eye is at +x)
        eyes = sorted((J["leye"], J["reye"]), key=lambda p: -p[0] * s)
        self.bad, self.good = eyes
        self.mid = np.array([0, (self.bad[1] + J["crown"][1]) / 2, J["skull"][2] + .01])
        self.ear = np.array([s * .072, J["mouth"][1] + .035, J["skull"][2] + .005])
        self.corner = J["mouth"] + [s * .022, 0, -.004]
        self.wide = r.uniform(1.10, 1.34) # the jaw and the neck
        self.drop, self.askew = r.uniform(.012, .036), -s * r.uniform(.008, .030)
        # swellings: where, how far around, how much
        L = self.lumps = []
        L.append((self.mid + [s * .062, r.uniform(-.01, .05), r.uniform(-.02, .05)], r.uniform(.045, .070), r.uniform(.036, .070)))
        self.lid = n % 3 # what the worse eye is: 0 grown over, 1 gone, 2 pushed out
        if self.lid == 0:
            L.append((self.bad + [s * .004, .006, .012], .027, .026))
        L.append((self.ear + [0, -.055, .035], r.uniform(.028, .042), r.uniform(.014, .036)))
        L.append((J["neck"] + [s * .055, .015, .0], .055, r.uniform(.02, .05)))
        L.append((self.good + [-s * .012, .034, .004], .022, r.uniform(.006, .020)))
        for _ in range(int(r.integers(6, 11))):
            a, h = r.uniform(-.4, 2.6) * s, r.uniform(-.09, .09)
            L.append((self.mid + [np.sin(a) * .075, h, np.cos(a) * .088], r.uniform(.010, .024), r.uniform(.008, .022)))
        self.scalp = self.mid + [-s * r.uniform(.0, .045), r.uniform(.045, .062), r.uniform(.03, .06)]
        self.open = r.uniform(.034, .052) # how large the bare bone is
        self.tear = r.uniform(.020, .031)

    def warp(self, p):
        """Where a point of the head as it was has gone."""
        p = np.array(p, float)
        J = self.J
        low = 1 - step(J["mouth"][1] + .01, self.bad[1] + .02, p[:, 1])
        front = step(J["neck"][1] - .16, J["neck"][1] + .02, p[:, 1])
        p[:, 0] *= 1 + (self.wide - 1) * (low * .75 + .25)
        neck = low * front * step(.07, .0, p[:, 2] - J["skull"][2])
        p[:, 0] *= 1 + .22 * neck
        jaw = low * front * step(J["skull"][2] - .01, J["skull"][2] + .05, p[:, 2]) * step(J["mouth"][1] + .002, J["mouth"][1] - .012, p[:, 1])
        p[:, 1] -= self.drop * jaw
        p[:, 0] += self.askew * jaw
        p[:, 2] += .008 * jaw
        q = p.copy()
        for c, r, a in self.lumps:
            c = np.array(c)
            inner = c * .45 + self.mid * .55 if c[1] > J["mouth"][1] - .03 else c - [self.s * .05, 0, 0]
            d = p - inner
            d /= np.maximum(np.linalg.norm(d, axis=1, keepdims=True), 1e-6)
            q += d * (a * np.exp(-(np.linalg.norm(p - c, axis=1) / r) ** 2))[:, None]
        return q

    def along(self, p, a, b):
        ab = b - a
        t = np.clip(((p - a) @ ab) / (ab @ ab), 0, 1)
        return np.linalg.norm(p - (a + t[:, None] * ab), axis=1), t


def rough(p, scale, seed):
    return np.array([noise.fractal(Vector(q) * scale + Vector((seed * 7.3, 0, 0)), 1.0, 2.0, 3) for q in p])


def wreck(b, v, f, uv):
    """The skin with its holes, and the flesh and the bone under it: [(kind, part, v, tris, uvs)]."""
    J = b.J
    keep = v[f].mean(1)[:, 1] > J["neck"][1] - .20
    f, uv = f[keep], uv[keep]
    bm = bmesh.new()
    vs = [bm.verts.new(p) for p in v]
    lay = bm.loops.layers.uv.new("UVMap")
    for q, u in zip(f.tolist(), uv):
        m = 4 if q[3] != q[0] and q[3] != q[2] else 3
        try:
            face = bm.faces.new([vs[i] for i in q[:m]])
        except ValueError:
            continue
        for l, t in zip(face.loops, u):
            l[lay].uv = t
    bmesh.ops.delete(bm, geom=[x for x in bm.verts if not x.link_faces], context="VERTS")
    high = [e for e in bm.edges if min(x.co.y for x in e.verts) > J["neck"][1] - .06]
    bmesh.ops.subdivide_edges(bm, edges=high, cuts=2, use_grid_fill=True, smooth=.6)
    bmesh.ops.triangulate(bm, faces=bm.faces)
    bm.verts.ensure_lookup_table()
    was = np.array([x.co[:] for x in bm.verts])
    now = b.warp(was)
    for x, p in zip(bm.verts, now):
        x.co = p
    bm.normal_update()
    nor = np.array([x.normal[:] for x in bm.verts])
    if ((now - b.mid) * nor)[was[:, 1] > b.bad[1]].sum() < 0:
        nor = -nor
    head = step(J["neck"][1] - .06, J["neck"][1], was[:, 1])
    bump, fine = rough(was, 26, b.n), rough(was, 85, b.n + 40)
    now += nor * (head * (bump * .0065 + fine * .0022))[:, None]
    tri = np.array([[x.index for x in t.verts] for t in bm.faces])
    tuv = np.array([[l[lay].uv[:] for l in t.loops] for t in bm.faces])
    bm.free()
    # what is open: how deep, by the points of the skin as it was
    cheek, t = b.along(was, b.corner, b.ear + [0, -.018, .022])
    front = step(J["skull"][2] - .03, J["skull"][2], was[:, 2])
    holes = {
        "cheek": b.tear * (1.15 - .5 * t) - cheek,
        "scalp": b.open - np.linalg.norm(was - b.scalp, axis=1),
        "nose": np.full(len(was), -1.0) if b.n % 4 == 3 else .013 - np.linalg.norm(was - (J["mouth"] + [0, .036, .014]), axis=1),
        "brow": .017 - b.along(was, b.good + [-b.s * .025, .022, .005], b.good + [b.s * .03, .04, .0])[0] * 1.6,
        "side": .013 - b.along(was, b.good + [-b.s * .012, -.012, .0], J["chin"] + [-b.s * .035, .0, -.03])[0],
        "neck": .030 - np.linalg.norm((was - (J["neck"] + [-b.s * .03, .01, .055])) * [1, .55, 1], axis=1),
    }
    if b.lid == 1:
        holes["eye"] = .019 - np.linalg.norm((was - b.bad)[:, :2], axis=1) - (1 - front)
    deep = np.max(list(holes.values()), 0) + bump * .016 + fine * .007
    if b.lid == 0: # (what has grown over the eye is whole)
        deep = np.where(np.linalg.norm(was - b.bad, axis=1) < .026, -1.0, deep)
    off = deep[tri].mean(1) > 0
    out = [("skin", 0, now, tri[~off], tuv[~off])]
    # the flesh under it, further in where it is open; the bone comes through in the middle of the scalp
    under = now - nor * (.0025 + .009 * step(0, .012, deep) + (0 if b.lid != 1 else .020 * step(.0, .012, holes["eye"])))[:, None]
    under += nor * (rough(was, 60, b.n + 9) * .004)[:, None]
    near = deep[tri].max(1) > -.012
    bone = (holes["scalp"] + bump * .010)[tri].mean(1) > .010
    out.append(("flesh", 5, under, tri[near & ~bone], tuv[near & ~bone]))
    out.append(("bone", 4, under + nor * .004, tri[near & bone], tuv[near & bone]))
    return out


def teeth(b):
    """Teeth along the torn cheek and where none belong: cones, each a list of points and triangles."""
    r, v, f = b.r, [], []

    def fang(at, to, long, thick):
        to = to / np.linalg.norm(to)
        a = np.cross(to, [.3, .2, 1]); a /= np.linalg.norm(a)
        c = np.cross(to, a)
        o = len(v)
        for k in range(6):
            e = a * np.cos(k * np.pi / 3) + c * np.sin(k * np.pi / 3)
            v.extend([at + e * thick, at + to * long * .6 + e * thick * .75])
        v.append(at + to * long)
        for k in range(6):
            i, j = o + k * 2, o + (k + 1) % 6 * 2
            f.extend([(i, j, i + 1), (j, j + 1, i + 1), (i + 1, j + 1, o + 12)])
    a, e = b.corner, b.ear + [0, -.018, .022]
    for row in (1, -1):
        for t in np.linspace(-.15, .72, 8):
            p = a + (e - a) * t + [0, row * b.tear * .85, 0]
            p[2] += .004 * np.sin(t * 3)
            fang(b.warp([p - [b.s * .004, 0, .003]])[0], np.array([r.uniform(-.25, .25), -row, r.uniform(-.1, .3)]), r.uniform(.009, .017), r.uniform(.0028, .0042))
    if b.n % 2 == 0: # (a row of them out of the swelling)
        c = np.array(b.lumps[2][0])
        for k in range(7):
            p = b.warp([c + [b.s * .006, .018 * np.sin(k), .018 * np.cos(k)]])[0]
            fang(p, p - b.mid + r.uniform(-.03, .03, 3), r.uniform(.008, .018), .0032)
    return np.array(v), np.array(f)


def all_of(n, z, parts):
    """The parts of a head as faces_blender.py wants them, wrecked."""
    b = Brute(n, z)
    J = b.J
    hold = lambda p: step(J["neck"][1] - .03, J["neck"][1] + .07, p[:, 1])
    out = []
    for kind, part, v, f, tri, uv, was, pic in parts:
        if kind in ("hair", "brow"):
            continue
        if kind == "skin":
            for k, p, w, t, u in wreck(b, v, np.array(f), uv):
                if not len(t):
                    continue
                out.append((k, {5: 7, 4: 5}.get(p, p), w, None, t.tolist(), u, hold(w), pic))
            w, t = teeth(b)
            out.append(("bone", 5, w, None, t.tolist(), np.zeros((len(t), 3, 2)) + .5, hold(w), pic))
            continue
        if kind == "eyes":
            left = v[:, 0] * b.s > 0 # (of the worse side)
            w = b.warp(v)
            for of, at in ((left, b.bad), (~left, b.good)):
                m = b.warp([at])[0]
                big = 1.0
                if of is left and b.lid == 2: # (pushed out)
                    big, m2 = 1.75, m + [b.s * .003, -.004, .012]
                else:
                    m2 = m
                w[of] = (v[of] - at) * big + m2
            if b.lid != 2:
                tri = [t for t in tri if not left[t[0]]]
                uv = [u for u, t in zip(uv, f.tolist()) if not left[t[0]]]
            if tri:
                out.append((kind, part, w, None, tri, uv, np.ones(len(w)), pic))
            continue
        w = b.warp(v)
        if kind in ("teeth", "tongue"): # (only gray: their own pictures are of other colors)
            pic, uv = parts[0][7], np.zeros((len(tri), 4, 2)) + .5
        if kind not in ("teeth", "tongue"): # (the shirt, stretched over a hump)
            w = v + (w - v) * step(J["neck"][1] - .30, J["neck"][1], v[:, 1])[:, None]
            w[:, 1] += .035 * np.exp(-((v[:, 0] - b.s * .12) / .09) ** 2) * step(J["neck"][1] - .2, J["neck"][1], v[:, 1])
        out.append((kind, part, w, None, tri, uv, was if kind not in ("teeth", "tongue") else np.ones(len(w)), pic))
    return out


def tousled(n, z, v, f, uv, down, face_bare=False):
    """Hair that nobody has combed since: torn out in patches, on end, and in matted strands that hang `down`.
    Gives back what is left of it and the strands: ((v, tris, uvs), (v, tris))."""
    r = np.random.default_rng(900 + n)
    J = {k: np.array(z[f"joint_{k}"], float) for k in ("crown", "skull", "leye", "reye", "mouth")}
    mid = np.array([0, (J["leye"][1] + J["crown"][1]) / 2, J["skull"][2] + .01])
    out = v - mid
    out /= np.maximum(np.linalg.norm(out, axis=1, keepdims=True), 1e-6)
    big, fine = rough(v, 22, n), rough(v, 75, n + 50)
    w = v + out * (np.maximum(big, -.2) * .020 + fine * .012)[:, None] + rough(v, 40, n + 90)[:, None] * [.008, 0, .008]
    q = np.array(f)
    c = v[q].mean(1)
    torn = rough(c, 17, n + 20) * .8 + rough(c, 60, n + 30) * .4
    left = torn < np.quantile(torn, .87)
    # the strands: from the hair that is left, in clumps that go the same way
    used = np.unique(q[left])
    high = used[w[used][:, 1] > J["mouth"][1] + .03]
    P, T = [], []
    for _ in range(38):
        root = w[r.choice(high)]
        way = (root - mid) / np.linalg.norm(root - mid)
        aside = r.normal(0, 1, 3)
        up = r.uniform() < .16 # (a few stand on end)
        for _ in range(int(r.integers(1, 5))):
            at = root + r.normal(0, .006, 3)
            go = way * (r.uniform(.6, 1.0) if up else r.uniform(.05, .35)) + aside * .28 + r.normal(0, .14, 3) + down * (0 if up else .5)
            long, thick = r.uniform(.020, .045) if up else r.uniform(.035, .095), r.uniform(.0022, .0052)
            across = np.cross(go, way + r.normal(0, .4, 3))
            across /= max(np.linalg.norm(across), 1e-6)
            o = len(P)
            for k in range(7):
                t = k / 6
                P.extend([at - across * thick * (1 - t * .85), at + across * thick * (1 - t * .85)])
                go = go / np.linalg.norm(go) + down * (.25 * t if up else .85) + r.normal(0, .10, 3)
                at = at + go / np.linalg.norm(go) * long / 6
                away = at - mid # (it lies on the head, and does not go into it)
                far = np.linalg.norm(away * [1, .85, .85])
                if far < .090 and at[1] > J["mouth"][1]:
                    at = mid + away * (.090 / max(far, 1e-6))
            for k in range(6):
                a = o + k * 2
                T.extend([(a, a + 1, a + 3), (a, a + 3, a + 2)])
    return (w, [t for t, k in zip(f, left) if k], [u for u, k in zip(uv, left) if k]), (np.array(P), T)
