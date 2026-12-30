"""The people of Phase 5 (docs/phase-5a.md), first half: bodies, clothes and hair from MakeHuman's own files
(released as CC0 by their makers, see docs/credits.md), put together and laid out for Blender (people_blender.py).

    python3 -I people.py DATA OUT        DATA: makehuman's `data` directory, OUT: any empty directory

What comes out for each figure: its parts with their pictures, which of the 15 bones each vertex hangs on, and
where the joints are. Meters, y up, facing +z.
"""
import json
import os
import sys
import numpy as np
from PIL import Image, ImageFilter

DATA, OUT = (sys.argv + ["", ""])[1:3]
SKIN, HAIR, TOP, BOTTOM, FIXED = range(5)
BONES = ["pelvis", "torso", "head", "larm", "rarm", "lfore", "rfore", "lhand", "rhand", "lthigh", "rthigh", "lshin", "rshin", "lfoot", "rfoot"]
if __name__ == "__main__":
    base = np.load(f"{DATA}/3dobjs/base.npz")
    targets = np.load(f"{DATA}/targets.npz")
    names = base["fgstr"].tobytes().decode()
    at = list(base["fgidx"]) + [len(names)]
    groups = [names[a:b] for a, b in zip(at[:-1], at[1:])]
    rig = json.load(open(f"{DATA}/rigs/default.mhskel"))
    weights = json.load(open(f"{DATA}/rigs/default_weights.mhw"))["weights"]


def bone_of(n):
    """Which of mine a bone of theirs belongs to, and how much."""
    side = {".L": "l", ".R": "r"}.get(n[-2:], "")
    if n == "root" or n.startswith("pelvis"):
        return [("pelvis", 1)]
    if n == "spine05":
        return [("pelvis", .7), ("torso", .3)]
    if n == "spine04":
        return [("pelvis", .2), ("torso", .8)]
    if n.startswith(("spine", "breast", "clavicle", "shoulder")):
        return [("torso", 1)]
    if n == "neck01":
        return [("torso", .5), ("head", .5)]
    for a, b in (("upperarm", "arm"), ("lowerarm", "fore"), ("wrist", "hand"), ("metacarpal", "hand"), ("finger", "hand"),
                 ("upperleg", "thigh"), ("lowerleg", "shin"), ("foot", "foot"), ("toe", "foot")):
        if n.startswith(a):
            return [(side + b, 1)]
    return [("head", 1)]


if __name__ == "__main__":
    W = np.zeros((len(base["coord"]), len(BONES)))
    for n, pairs in weights.items():
        for mine, k in bone_of(n):
            for v, w in pairs:
                W[int(v), BONES.index(mine)] += w * k
    W /= np.maximum(W.sum(1, keepdims=True), 1e-9)


def body(sex, age, race, muscle, weight, tall):
    """The base mesh after its targets. age: {young, old, child: share}, race: share, muscle and weight 0 to 1."""
    v = base["coord"].astype(float).copy()

    def add(name, w):
        if w > 1e-4 and f"targets/{name}.index" in targets.files:
            v[targets[f"targets/{name}.index"]] += targets[f"targets/{name}.vector"] * 1e-3 * w

    three = lambda x: {"min": max(0, 1 - 2 * x), "average": 1 - abs(2 * x - 1), "max": max(0, 2 * x - 1)}
    for a, wa in age.items():
        for r, wr in race.items():
            add(f"macrodetails/{r}-{sex}-{a}", wa * wr)
        for m, wm in three(muscle).items():
            for f, wf in three(weight).items():
                add(f"macrodetails/universal-{sex}-{a}-{m}muscle-{f}weight", wa * wm * wf)
                add(f"macrodetails/proportions/{sex}-{a}-{m}muscle-{f}weight-idealproportions", wa * wm * wf * .35)
    return v * .1


def scale_of(v, line):
    a, b, was = int(line[1]), int(line[2]), float(line[3])
    return line[0][0], (a, b, was)


def wear(path, v):
    """A thing worn: its vertices on this body, its weights, and what it hides."""
    folder = os.path.dirname(path)
    scale, pairs, off, gone, mode, kind = {}, [], [], np.zeros(len(v), bool), "", ""
    for l in open(path):
        f = l.split()
        if not f or f[0] == "#":
            continue
        if f[0] in ("x_scale", "y_scale", "z_scale"):
            ax, (a, b, was) = scale_of(v, f)
            scale[ax] = abs(v[a, "xyz".index(ax)] - v[b, "xyz".index(ax)]) / (was * .1)
        elif f[0] in ("verts", "delete_verts", "weights"):
            mode = f[0]
        elif f[0] == "material":
            kind = f[1]
        elif mode == "verts" and f[0].lstrip("-").isdigit():
            if len(f) == 1:
                pairs.append(([int(f[0])] * 3, [1, 0, 0]))
                off.append([0, 0, 0])
            else:
                pairs.append(([int(x) for x in f[:3]], [float(x) for x in f[3:6]]))
                off.append([float(x) for x in f[6:9]])
        elif mode == "delete_verts" and f[0].isdigit():
            k = 0
            while k < len(f):
                if k + 2 < len(f) and f[k + 1] == "-":
                    gone[int(f[k]):int(f[k + 2]) + 1] = True
                    k += 3
                else:
                    gone[int(f[k])] = True
                    k += 1
    ids, w = np.array([p[0] for p in pairs]), np.array([p[1] for p in pairs], float)
    s = np.array([scale.get(a, 1) for a in "xyz"])
    # (offsets are in their decimeters)
    p = (v[ids] * w[..., None]).sum(1) + np.array(off) * .1 * s
    z = np.load(path.replace(".mhclo", ".npz"))
    pic = None
    m = os.path.join(folder, kind)
    if os.path.exists(m):
        for l in open(m):
            if l.startswith("diffuseTexture"):
                pic = os.path.normpath(os.path.join(os.path.dirname(m), l.split()[1]))
    return dict(v=p, w=np.maximum((W[ids] * w[..., None]).sum(1), 0), f=z["fvert"], uv=z["texco"], fuv=z["fuvs"], pic=pic, gone=gone)


def islands(n, faces):
    """Which connected piece each vertex belongs to."""
    p = np.arange(n)

    def root(a):
        while p[a] != a:
            p[a] = p[p[a]]
            a = p[a]
        return a
    for f in faces:
        r = root(f[0])
        for q in f[1:]:
            p[root(q)] = r
    return np.array([root(k) for k in range(n)])


def plain(path, out, logo=False, even=True):
    """A picture of cloth or hair without its color: how light it is, about its middle. The mark of its makers on a
    shirt is painted over with the cloth beside it."""
    img = Image.open(path).convert("RGBA")
    img.thumbnail((1024, 1024))
    a = np.asarray(img).astype(float)
    g = a[..., :3] @ [.3, .5, .2]
    if logo:
        red = (a[..., 0] > a[..., 2] + 25) & (a[..., 3] > 0)
        red = np.asarray(Image.fromarray((red * 255).astype(np.uint8)).filter(ImageFilter.MaxFilter(9))) > 0
        around = np.asarray(Image.fromarray(np.where(red, np.nan_to_num(np.median(g[~red])), g).astype(np.uint8)).filter(ImageFilter.GaussianBlur(12))).astype(float)
        g = np.where(red, around, g)
    Image.fromarray(np.dstack([g, g, g, a[..., 3]]).clip(0, 255).astype(np.uint8), "RGBA").save(out)
    return out


def figure(name, sex, age, race, muscle, weight, tall, skin, clothes, shoes, hair, logo=False, brow="eyebrow006", eye="brown", top_all=False):
    v = body(sex, age, race, muscle, weight, tall)
    joints = {}
    for b, d in rig["bones"].items():
        joints[b] = [v[rig["joints"][d[e]]].mean(0) for e in ("head", "tail")]
    parts = []
    worn = [(wear(f"{DATA}/clothes/{clothes}/{clothes}.mhclo", v), "cloth"), (wear(f"{DATA}/clothes/{shoes}/{shoes}.mhclo", v), "shoes")]
    hidden = np.any([w["gone"] for w, _ in worn], 0)
    faces = np.array([groups[g] == "body" for g in base["group"]])
    fv, fuv = base["fvert"][faces], base["fuvs"][faces]
    keep = ~hidden[fv].all(1)
    parts.append(dict(v=v, w=W, f=fv[keep], uv=base["texco"], fuv=fuv[keep], pic=f"{DATA}/skins/textures/" + (skin[:-1] + "_diffuse" + skin[-1] if skin[-1].isdigit() else skin + "_diffuse") + ".png", part=SKIN, kind="skin"))
    for w, kind in worn:
        w = dict(w)
        w.pop("gone")
        hip = joints["upperleg01.L"][0][1]
        if kind == "shoes":
            parts.append(dict(w, part=FIXED, kind=kind))
            continue
        w["pic"] = plain(w["pic"], f"{OUT}/{name}_cloth.png", logo)
        # shirt or trousers: by the piece it is of, or, where all is one piece, by where it is
        isl = islands(len(w["v"]), w["f"])
        mid = np.zeros(len(isl))
        for i in np.unique(isl[w["f"][:, 0]]):
            k = isl == i
            mid[k] = (w["v"][k, 1].min() + w["v"][k, 1].max()) / 2
        c = w["v"][w["f"]].mean(1)
        span = {i: (w["v"][isl == i, 1].min(), w["v"][isl == i, 1].max()) for i in np.unique(isl[w["f"][:, 0]])}
        up = np.array([1 if span[i][0] > hip - .12 else 0 if span[i][1] < hip + .22 else 2 for i in isl[w["f"][:, 0]]])
        up = np.where(up == 2, (c[:, 1] > hip + .10) | (np.abs(c[:, 0]) > .26), up == 1)
        print(name, "pieces", {int(i): (round(a, 2), round(b, 2)) for i, (a, b) in span.items() if (isl == i).sum() > 100}, "hip", round(hip, 2), "top", up.mean().round(2))
        for part, sel in ((TOP, up), (BOTTOM, ~up)):
            if sel.any():
                parts.append(dict(w, f=w["f"][sel], fuv=w["fuv"][sel], part=part, kind="cloth"))
    for path, part, kind in ((f"{DATA}/hair/{hair}/{hair}.mhclo", HAIR, "hair"), (f"{DATA}/eyebrows/{brow}/{brow}.mhclo", HAIR, "brow"), (f"{DATA}/eyes/low-poly/low-poly.mhclo", FIXED, "eyes")):
        w = wear(path, v)
        w.pop("gone")
        w["pic"] = f"{DATA}/eyes/materials/{eye}_eye.png" if kind == "eyes" else plain(w["pic"], f"{OUT}/{name}_{kind}.png")
        parts.append(dict(w, part=part, kind=kind))
    lo = min(p["v"][np.unique(p["f"])][:, 1].min() for p in parts if p["kind"] in ("shoes", "skin"))
    hi = v[np.unique(fv)][:, 1].max()
    k = tall / (hi - lo)
    J = lambda b, e=0: (joints[b][e] - [0, lo, 0]) * k
    where = dict(hip=(J("upperleg01.L") + J("upperleg01.R")) / 2, waist=J("spine04"), neck=J("neck01"), skull=J("head"), crown=np.array([0, tall, J("head")[2]]))
    for s, t in (("l", ".L"), ("r", ".R")):
        where.update({s + "arm": J("upperarm01" + t), s + "elbow": J("lowerarm01" + t), s + "wrist": J("wrist" + t), s + "palm": J("finger3-1" + t),
                      s + "thigh": J("upperleg01" + t), s + "knee": J("lowerleg01" + t), s + "ankle": J("foot" + t), s + "toe": J("foot" + t, 1)})
    out = {f"joint_{n}": p for n, p in where.items()}
    for n, p in enumerate(parts):
        used, back = np.unique(p["f"], return_inverse=True)
        w = p["w"][used]
        # two bones to a vertex
        low = np.argsort(w, 1)[:, :-2]
        np.put_along_axis(w, low, 0, 1)
        out.update({f"{n}_v": (p["v"][used] - [0, lo, 0]) * k, f"{n}_w": w / np.maximum(w.sum(1, keepdims=True), 1e-9), f"{n}_f": back.reshape(p["f"].shape),
                    f"{n}_uv": p["uv"][p["fuv"]], f"{n}_part": p["part"], f"{n}_kind": p["kind"], f"{n}_pic": p["pic"]})
    np.savez(f"{OUT}/{name}.npz", parts=len(parts), **out)


EU, AF, AS = {"caucasian": 1}, {"caucasian": .3, "african": .7}, {"caucasian": .45, "asian": .55}
YOUNG, MID, OLD, KID = {"young": 1}, {"young": .6, "old": .4}, {"young": .12, "old": .88}, {"child": 1}
FIGURES = dict(
    man_a=("male", {"young": .85, "old": .15}, EU, .55, .5, 1.77, "young_lightskinned_male", "male_casualsuit01", "shoes01", "short02"),
    man_b=("male", MID, {"caucasian": .6, "african": .4}, .6, .72, 1.79, "middleage_lightskinned_male", "male_casualsuit05", "shoes01", "short04"),
    man_c=("male", {"young": .7, "old": .3}, AS, .45, .42, 1.73, "young_lightskinned_male2", "male_casualsuit06", "shoes02", "short01"),
    woman_a=("female", {"young": .9, "old": .1}, EU, .5, .45, 1.66, "young_lightskinned_female", "female_casualsuit01", "shoes06", "ponytail01", True),
    woman_b=("female", MID, {"caucasian": .6, "african": .4}, .45, .62, 1.63, "middleage_lightskinned_female", "female_elegantsuit01", "shoes03", "bob02"),
    woman_c=("female", {"young": .75, "old": .25}, AS, .5, .55, 1.65, "young_lightskinned_female2", "male_casualsuit03", "shoes05", "long01"),
    boy=("male", KID, EU, .5, .5, 1.24, "young_lightskinned_male3", "male_casualsuit06", "shoes05", "short03"),
    girl=("female", KID, {"caucasian": .7, "african": .3}, .5, .5, 1.24, "young_lightskinned_female3", "female_casualsuit01", "shoes06", "bob01", True))
# The portraits: 48 heads, by sex, age and where their people came from, two to each (faces_blender.py renders them).
def gallery():
    out = {}
    skins = {"caucasian": "lightskinned", "african": "darkskinned", "asian": "lightskinned"}
    races = {"caucasian": EU, "african": {"african": 1}, "asian": {"asian": .8, "caucasian": .2}}
    hairs = dict(male=["short02", "short04", "short01", "short03", "short04", "short02"], female=["ponytail01", "bob02", "long01", "braid01", "ponytail01", "long01"])
    wears = dict(male=["male_casualsuit01", "male_casualsuit05", "male_casualsuit06"], female=["female_casualsuit01", "female_elegantsuit01", "male_casualsuit03"])
    r = np.random.default_rng(5)
    for sex in ("male", "female"):
        for a, (when, age) in enumerate((("young", YOUNG), ("middleage", {"young": .5, "old": .5}), ("old", OLD), ("young", KID))):
            for b, (race, mix) in enumerate(races.items()):
                for n in range(2):
                    hair = hairs[sex][(a + b + n * 3) % 6]
                    if race == "african" and sex == "male":
                        hair = ("short04", "afro01")[n]
                    if race == "african" and sex == "female" and n:
                        hair = "afro01"
                    if a == 3:
                        hair = (("short01", "short02"), ("long01", "ponytail01"))[sex == "female"][n]
                    cloth = wears[sex][(a * 2 + b + n) % 3] if a < 3 else ("male_casualsuit06" if sex == "male" else "female_casualsuit01")
                    other = list(races)[(b + 1 + n) % 3]
                    blend = {**{k: .8 * v for k, v in mix.items()}}
                    blend[other] = blend.get(other, 0) + .2
                    out[f"face_{len(out):02d}"] = (sex, age, blend, .5, float(r.uniform(.35, .75)), 1.75, f"{when}_{skins[race]}_{sex}", cloth, "shoes01", hair, cloth == "female_casualsuit01", f"eyebrow{1 + int(r.integers(0, 12)):03d}",
                                                   "brown" if race != "caucasian" else ("blue", "green", "brown", "grey")[int(r.integers(0, 4))])
    return out


if __name__ == "__main__":
    os.makedirs(OUT, exist_ok=True)
    for n, a in (gallery() if sys.argv[3:] == ["faces"] else FIGURES).items():
        figure(n, *a)
