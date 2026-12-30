"""The portraits of Phase 5: each head of people.py's gallery, lit from one side, seen from a little beside it.

    blender -b --python-exit-code 1 -P faces_blender.py -- DIR NAME...

Leaves NAME.light.png (every part in gray about its own middle color, lit) and NAME.parts.png (red skin, green hair,
blue what is worn, white the eyes).
"""
import sys
import bpy
import numpy as np
from mathutils import Vector

DIR, *ONLY = sys.argv[sys.argv.index("--") + 1:]
SIZE = 224
PARTS = [(1, 0, 0, 1), (0, 1, 0, 1), (0, 0, 1, 1), (0, 0, 1, 1), (1, 1, 1, 1)]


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
    for k in range(int(z["parts"])):
        kind, part = str(z[f"{k}_kind"]), int(z[f"{k}_part"])
        if kind == "shoes":
            continue
        v, f, uv = z[f"{k}_v"], z[f"{k}_f"], z[f"{k}_uv"]
        tri = [list(q) if q[3] != q[0] and q[3] != q[2] else list(q[:3]) for q in f.tolist()]
        me = bpy.data.meshes.new(kind)
        me.from_pydata([(p[0], -p[2], p[1]) for p in v], [], tri)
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
        tex.image = bpy.data.images.load(str(z[f"{k}_pic"]))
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
        bs.inputs["Roughness"].default_value = dict(skin=.52, hair=.62, brow=.7, eyes=.12).get(kind, .85)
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
    neck, crown, skull = z["joint_neck"], z["joint_crown"], z["joint_skull"]
    face = Vector((0, -skull[2] - .02, (skull[1] + crown[1]) / 2 - .035))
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
    cam.ortho_scale = high * 1.36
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
    print("FACE", name)


for n in ONLY:
    one(n)
