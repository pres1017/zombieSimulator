"""The people of Phase 5, second half: fewer faces, one small picture each. Run by people.sh:

    blender -b --python-exit-code 1 -P people_blender.py -- DIR [NAME...]

Reads what people.py left in DIR, and leaves NAME.low.npz and NAME.color.png, NAME.alpha.png, NAME.shade.png there.
"""
import sys
import bpy
import numpy as np

DIR, *ONLY = sys.argv[sys.argv.index("--") + 1:]
# faces that each kind of part may keep, and how large its picture is to the others'
FACES = dict(skin=330, cloth=210, shoes=36, hair=170, brow=8, eyes=8)
ROOM = dict(skin=1.35, cloth=.8, shoes=.7, hair=.85, brow=1.0, eyes=1.0)
SIZE = 1024
NB = 15


def material(pic, tag):
    m = bpy.data.materials.new(tag)
    m.use_nodes = True
    n = m.node_tree
    n.nodes.clear()
    tex = n.nodes.new("ShaderNodeTexImage")
    tex.image = bpy.data.images.load(str(pic), check_existing=True)
    tex.image.alpha_mode = "CHANNEL_PACKED"
    uv = n.nodes.new("ShaderNodeUVMap")
    uv.uv_map = "UVMap"
    n.links.new(uv.outputs[0], tex.inputs[0])
    em = n.nodes.new("ShaderNodeEmission")
    out = n.nodes.new("ShaderNodeOutputMaterial")
    n.links.new(em.outputs[0], out.inputs[0])
    n.links.new(tex.outputs["Color"], em.inputs[0])
    to = n.nodes.new("ShaderNodeTexImage")
    n.nodes.active = to
    return m, dict(tree=n, tex=tex, em=em, to=to)


def one(name):
    bpy.ops.wm.read_factory_settings(use_empty=True)
    sc = bpy.context.scene
    sc.render.engine = "CYCLES"
    sc.cycles.samples = 24
    sc.cycles.use_denoising = False
    sc.view_settings.view_transform = "Raw"
    z = np.load(f"{DIR}/{name}.npz")
    objs, mats, meta = [], [], []
    for k in range(int(z["parts"])):
        kind = str(z[f"{k}_kind"])
        v, f, uv = z[f"{k}_v"], z[f"{k}_f"], z[f"{k}_uv"]
        tri = [list(q) if q[3] != q[0] and q[3] != q[2] else list(q[:3]) for q in f.tolist()]
        me = bpy.data.meshes.new(kind)
        me.from_pydata([(p[0], -p[2], p[1]) for p in v], [], tri)
        lay = me.uv_layers.new(name="UVMap")
        lay.data.foreach_set("uv", np.concatenate([u[:len(t)] for u, t in zip(uv, tri)]).astype(np.float32).ravel())
        ob = bpy.data.objects.new(f"{k}_{kind}", me)
        sc.collection.objects.link(ob)
        w = z[f"{k}_w"]
        for b in range(NB):
            g = ob.vertex_groups.new(name=f"b{b:02d}")
            for i in np.nonzero(w[:, b] > .02)[0]:
                g.add([int(i)], float(w[i, b]), "REPLACE")
        m, nodes = material(z[f"{k}_pic"], f"{k}")
        me.materials.append(m)
        me.polygons.foreach_set("use_smooth", [True] * len(me.polygons))
        bpy.context.view_layer.objects.active = ob
        ob.select_set(True)
        tris = sum(len(t) - 2 for t in tri)
        want = FACES[kind]
        if tris > want:
            if kind != "hair":
                bpy.ops.object.mode_set(mode="EDIT")
                bpy.ops.mesh.select_all(action="SELECT")
                bpy.ops.mesh.remove_doubles(threshold=1e-5)
                bpy.ops.object.mode_set(mode="OBJECT")
            d = ob.modifiers.new("d", "DECIMATE")
            d.ratio = want / tris
            d.use_collapse_triangulate = True
            bpy.ops.object.modifier_apply(modifier="d")
        new = me.uv_layers.new(name="bake")
        me.uv_layers.active = new
        bpy.ops.object.mode_set(mode="EDIT")
        bpy.ops.mesh.select_all(action="SELECT")
        bpy.ops.uv.smart_project(angle_limit=1.25, island_margin=0.0, scale_to_bounds=False)
        bpy.ops.object.mode_set(mode="OBJECT")
        # (a head has more to show than a sleeve)
        a = np.zeros(len(me.loops) * 2, np.float32)
        me.uv_layers["bake"].data.foreach_get("uv", a)
        area_uv = area = 0
        a2 = a.reshape(-1, 2)
        vs = np.array([q.co for q in me.vertices])
        for p in me.polygons:
            u = a2[list(p.loop_indices)]
            area_uv += abs(np.cross(u[1] - u[0], u[2] - u[0])) / 2
            area += p.area
        a2 *= np.sqrt(area / max(area_uv, 1e-9)) * ROOM[kind]
        if kind == "skin":  # (and the head of it more than the hands)
            for p in me.polygons:
                if vs[list(p.vertices), 2].mean() > z["joint_neck"][1]:
                    a2[list(p.loop_indices)] *= 2.0
        me.uv_layers["bake"].data.foreach_set("uv", a2.ravel())
        ob.select_set(False)
        objs.append(ob)
        mats.append(nodes)
        meta.append((int(z[f"{k}_part"]), kind, len(me.polygons)))
    for o in objs:
        o.select_set(True)
    bpy.context.view_layer.objects.active = objs[0]
    bpy.ops.object.join()
    ob = bpy.context.view_layer.objects.active
    me = ob.data
    me.uv_layers.active = me.uv_layers["bake"]
    bpy.ops.object.mode_set(mode="EDIT")
    bpy.ops.mesh.select_all(action="SELECT")
    bpy.ops.uv.select_all(action="SELECT")
    bpy.ops.uv.pack_islands(rotate=True, margin=0.006)
    bpy.ops.object.mode_set(mode="OBJECT")
    for what in ("color", "alpha", "shade"):
        img = bpy.data.images.new(what, SIZE, SIZE, alpha=False)
        img.colorspace_settings.name = "sRGB" if what == "color" else "Non-Color"
        for n in mats:
            n["to"].image = img
            t = n["tree"]
            if what == "alpha":
                t.links.new(n["tex"].outputs["Alpha"], n["em"].inputs[0])
        bpy.ops.object.bake(type="AO" if what == "shade" else "EMIT", margin=6, use_clear=True)
        img.filepath_raw = f"{DIR}/{name}.{what}.png"
        img.file_format = "PNG"
        img.save()
    me.calc_normals_split()
    n = len(me.loops)
    co, no, uv = np.zeros(len(me.vertices) * 3, np.float32), np.zeros(n * 3, np.float32), np.zeros(n * 2, np.float32)
    vi = np.zeros(n, np.int32)
    me.vertices.foreach_get("co", co)
    me.loops.foreach_get("vertex_index", vi)
    me.loops.foreach_get("normal", no)
    me.uv_layers["bake"].data.foreach_get("uv", uv)
    me.calc_loop_triangles()
    tri = np.array([t.loops for t in me.loop_triangles])
    mat = np.array([me.polygons[t.polygon_index].material_index for t in me.loop_triangles])
    w = np.zeros((len(me.vertices), NB), np.float32)
    names = {g.index: int(g.name[1:3]) for g in ob.vertex_groups}
    for v in me.vertices:
        for g in v.groups:
            w[v.index, names[g.group]] += g.weight
    turn = lambda a: np.stack([a[:, 0], a[:, 2], -a[:, 1]], -1)
    np.savez(f"{DIR}/{name}.low.npz", v=turn(co.reshape(-1, 3))[vi], n=turn(no.reshape(-1, 3)), uv=uv.reshape(-1, 2), w=w[vi], tri=tri,
             part=np.array([m[0] for m in meta])[mat], kind=np.array([m[1] for m in meta])[mat], **{j: z[j] for j in z.files if j.startswith("joint_")})
    print("FIGURE", name, len(tri), "faces", meta)


for n in ONLY:
    one(n)
