"""The portraits of Phase 5: each head of people.py's gallery, lit from one side, seen from a little beside it.

    blender -b --python-exit-code 1 -P faces_blender.py -- DIR NAME...

Leaves NAME.light.png (every part in gray about its own middle color, lit) and NAME.parts.png (red skin, green hair,
blue what is worn, white the eyes, yellow teeth and bone, pink the tongue, light blue raw flesh).
"""
import json
import os
import sys
import bpy
import numpy as np
from bpy_extras.object_utils import world_to_camera_view
from mathutils import Matrix, Quaternion, Vector

DIR, *ONLY = sys.argv[sys.argv.index("--") + 1:]
# (undead and howls lie in folders of that name: their heads loll, each another way)
DEAD = DIR.rstrip("/").endswith(("undead", "howls", "brutes"))
BRUTES = DIR.rstrip("/").endswith("brutes")
if DEAD:
    sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
    import wrecks
HOWLS = DIR.rstrip("/").endswith("howls")
SIZE = 224
PARTS = [(1, 0, 0, 1), (0, 1, 0, 1), (0, 0, 1, 1), (0, 0, 1, 1), (1, 1, 1, 1), (1, 1, 0, 1), (1, 0, 1, 1), (0, 1, 1, 1)]


def middle(img):
    """The usual color of a picture."""
    a = np.empty(len(img.pixels), np.float32)
    img.pixels.foreach_get(a)
    a = a.reshape(-1, 4)
    a = a[(a[:, 3] > .5) & (a[:, :3].sum(1) > .05)][::17]
    return np.median(a[:, :3], 0)


def one(name):
    bpy.ops.wm.read_factory_settings(use_empty=True)
    sc = bpy.context.scene
    sc.render.engine = "CYCLES"
    sc.cycles.samples = 40
    sc.cycles.use_denoising = False
    sc.cycles.transparent_max_bounces = 24
    sc.render.resolution_x = sc.render.resolution_y = SIZE
    sc.render.film_transparent = True
    sc.view_settings.view_transform = "Standard"
    z = np.load(f"{DIR}/{name}.npz")
    ways = []
    neck, crown, skull = z["joint_neck"], z["joint_crown"], z["joint_skull"]
    turn_ = Matrix()
    if DEAD:
        r = np.random.default_rng(int(name[-2:]) * 7 + HOWLS)
        side = 1 if int(name[-2:]) % 2 else -1
        # over to a shoulder, down on the chest or thrown back, and looking another way
        roll = side * r.uniform(12, 38) * (.6 if BRUTES else 1)
        nod = r.uniform(-30, -8) if HOWLS else r.choice([r.uniform(-20, -6), r.uniform(4, 24)])
        look = r.uniform(-38, 52) if not HOWLS else r.uniform(-30, 40)
        if BRUTES: # (the worse side to the light and the camera)
            look = (-1 if int(name[-2:]) % 2 else 1) * r.uniform(8, 30) + 22
        turn_ = Matrix.Rotation(np.radians(roll), 4, "Y") @ Matrix.Rotation(np.radians(look), 4, "Z") @ Matrix.Rotation(np.radians(nod), 4, "X")
    pivot = Vector((neck[0], -neck[2], neck[1]))

    def posed(p, w=1.0):
        p = Vector((p[0], -p[2], p[1]))
        return p if w < .01 else pivot + Quaternion().slerp(turn_.to_quaternion(), min(w, 1.0)) @ (p - pivot)
    todo = []
    for k in range(int(z["parts"])):
        kind, part = str(z[f"{k}_kind"]), int(z[f"{k}_part"])
        part = dict(teeth=5, tongue=6).get(kind, part)
        if kind == "shoes":
            continue
        v, f, uv = z[f"{k}_v"], z[f"{k}_f"], z[f"{k}_uv"]
        hold = z[f"{k}_w"][:, 2] if kind not in ("eyes", "teeth", "tongue", "brow", "hair") else np.ones(len(v))
        tri = [list(q) if q[3] != q[0] and q[3] != q[2] else list(q[:3]) for q in f.tolist()]
        todo.append((kind, part, v, f, tri, uv, hold, str(z[f"{k}_pic"])))
    if BRUTES:
        todo = wrecks.all_of(int(name[-2:]), z, todo)
    elif DEAD:
        d = turn_.to_quaternion().inverted() @ Vector((0, 0, -1)) # (which way is down for a head that hangs so)
        for i, (kind, part, v, f, tri, uv, hold, pic) in enumerate(todo):
            if kind == "hair":
                (w, t, u), (sv, st) = wrecks.tousled(int(name[-2:]) + 50 * HOWLS, z, v, f.tolist(), uv, np.array([d.x, d.z, -d.y]))
                todo[i] = (kind, part, w, f, [list(q) if q[3] != q[0] and q[3] != q[2] else list(q[:3]) for q in t], u, np.ones(len(w)), pic)
                todo.append(("strands", part, sv, None, st, np.zeros((len(st), 3, 2)) + .5, np.ones(len(sv)), todo[0][7]))
                break
    for kind, part, v, f, tri, uv, hold, pic in todo:
        me = bpy.data.meshes.new(kind)
        me.from_pydata([posed(p, w) for p, w in zip(v, hold)], [], tri)
        lay = me.uv_layers.new(name="UVMap")
        lay.data.foreach_set("uv", np.concatenate([u[:len(t)] for u, t in zip(uv, tri)]).astype(np.float32).ravel())
        me.polygons.foreach_set("use_smooth", [True] * len(me.polygons))
        ob = bpy.data.objects.new(kind, me)
        sc.collection.objects.link(ob)
        m = bpy.data.materials.new(kind)
        m.use_nodes = True
        n = m.node_tree
        n.nodes.clear()
        tex = n.nodes.new("ShaderNodeTexImage")
        tex.image = bpy.data.images.load(pic)
        tex.image.alpha_mode = "CHANNEL_PACKED"
        mid = middle(tex.image) if kind != "eyes" else np.array([.5, .5, .5])
        # (half gray is the middle; the picture's own colors are in the screen's scale and stay in it)
        tex.image.colorspace_settings.name = "Non-Color"
        by = n.nodes.new("ShaderNodeVectorMath")
        by.operation = "MULTIPLY"
        by.inputs[1].default_value = tuple(float(.42 / max(c, .03)) for c in mid)
        g = n.nodes.new("ShaderNodeGamma")
        g.inputs[1].default_value = 2.2
        bs = n.nodes.new("ShaderNodeBsdfPrincipled")
        bs.inputs["Roughness"].default_value = dict(skin=.52, hair=.62, brow=.7, eyes=.9 if DEAD else .12, teeth=.4, tongue=.4, strands=.4, flesh=.22, bone=.5).get(kind, .85)
        flat = n.nodes.new("ShaderNodeEmission")
        flat.inputs[0].default_value = PARTS[part]
        clear = n.nodes.new("ShaderNodeBsdfTransparent")
        mix = n.nodes.new("ShaderNodeMixShader")
        out = n.nodes.new("ShaderNodeOutputMaterial")
        n.links.new(tex.outputs[0], by.inputs[0])
        n.links.new(by.outputs[0], g.inputs[0])
        n.links.new(g.outputs[0], bs.inputs["Base Color"])
        n.links.new(tex.outputs[1], mix.inputs[0]) if kind in ("hair", "brow") else setattr(mix.inputs[0], "default_value", 1)
        n.links.new(clear.outputs[0], mix.inputs[1])
        n.links.new(bs.outputs[0], mix.inputs[2])
        n.links.new(mix.outputs[0], out.inputs[0])
        me.materials.append(m)
        ways.append((n, bs, flat, mix))
    face = Vector((0, -skull[2] - .02, (skull[1] + crown[1]) / 2 - .035))
    # (the camera goes some of the way after the head: it hangs, and is all in the picture)
    face += (posed((face.x, face.z, -face.y)) - face) * .72
    high = crown[1] - neck[1]
    for at, power, size, c in (((1.3, -1.2, .9), 40, .45, (1, .96, .90)), ((-1.5, -.6, .1), 4, 1.2, (.75, .85, 1)), ((-.6, 1.3, .9), 14, .5, (.8, .9, 1))):
        l = bpy.data.lights.new("l", "AREA")
        l.energy, l.size, l.color = power, size, c
        o = bpy.data.objects.new("l", l)
        o.location = face + Vector(at)
        o.rotation_euler = (face - o.location).to_track_quat("-Z", "Y").to_euler()
        sc.collection.objects.link(o)
    w = bpy.data.worlds.new("w")
    w.use_nodes = True
    w.node_tree.nodes["Background"].inputs[0].default_value = (.26, .29, .34, 1)
    sc.world = w
    cam = bpy.data.cameras.new("c")
    cam.type = "ORTHO"
    cam.ortho_scale = high * (1.5 if BRUTES else 1.5 if DEAD else 1.36)
    o = bpy.data.objects.new("c", cam)
    o.location = face + Vector((.62, -1.5, .06))
    o.rotation_euler = (face + Vector((0, 0, -.022)) - o.location).to_track_quat("-Z", "Y").to_euler()
    sc.collection.objects.link(o)
    sc.camera = o
    sc.render.filepath = f"{DIR}/{name}.light.png"
    bpy.ops.render.render(write_still=True)
    sc.cycles.samples = 8
    sc.view_settings.view_transform = "Raw"
    for n, bs, flat, mix in ways:
        n.links.new(flat.outputs[0], mix.inputs[2])
    sc.world.node_tree.nodes["Background"].inputs[0].default_value = (0, 0, 0, 1)
    sc.render.filepath = f"{DIR}/{name}.parts.png"
    bpy.ops.render.render(write_still=True)
    if DEAD: # where the eyes, the mouth and the chin are in the picture
        spots = [world_to_camera_view(sc, o, posed(z[f"joint_{j}"])) for j in ("leye", "reye", "mouth", "chin")]
        json.dump([(p.x, 1 - p.y) for p in spots], open(f"{DIR}/{name}.spots.json", "w"))
    print("FACE", name)


for n in ONLY:
    one(n)
