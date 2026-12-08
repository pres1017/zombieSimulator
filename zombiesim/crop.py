"""Cut a smaller test county out of a built map.

    python -m zombiesim crop-map --map maps/navarro --box 48000,16000,76000,44000 \
        --name "East Navarro" --out maps/navarro_east

Everything inside the box is kept as it was built: buildings, homes, roads, water,
towns, the lake. Roads that ran on past the box end at its edge, and each becomes a way
out of the county, named for its direction. Places the smaller county needs but no longer
has (a hospital, a sheriff's office, a fire station, a pharmacy, a gun shop) are played
by buildings in its main town, the way the map builder fills gaps in the map.
"""
from __future__ import annotations

import json
import math
from pathlib import Path

import numpy as np
from scipy.spatial import cKDTree

from .constants import (B_APARTMENT, B_CABIN, B_CHURCH, B_CLINIC, B_FACTORY, B_FARMHOUSE, B_FIRE, B_GUNSHOP,
                        B_HOSPITAL, B_HOUSE, B_NAMES, B_NURSING, B_OFFICE, B_PHARMACY, B_RESTAURANT, B_SHERIFF,
                        B_STORE, R_COUNTY, R_NAMES)
from .world import World

HOMES = (B_HOUSE, B_APARTMENT, B_FARMHOUSE, B_CABIN, B_NURSING)
PEOPLE_PER_HOME = 2.55          # Navarro: 57,200 people in 22,431 homes

# role, type it becomes, the kinds of building that can play it (best first), size wanted (m2)
STAND_INS = [
    ("hospital", B_HOSPITAL, (B_CLINIC, B_OFFICE, B_CHURCH, B_STORE, B_FACTORY), 3000.0),
    ("sheriff", B_SHERIFF, (B_OFFICE, B_STORE, B_RESTAURANT), 400.0),
    ("fire_station", B_FIRE, (B_FACTORY, B_OFFICE, B_STORE), 300.0),
    ("main_pharmacy", B_PHARMACY, (B_STORE, B_OFFICE), 250.0),
    ("gunshop", B_GUNSHOP, (B_STORE, B_OFFICE), 200.0),
]


def _clip(ax, ay, bx, by, x0, y0, x1, y1):
    """Where the segment from a (inside) to b (outside) leaves the box."""
    t = 1.0
    for v0, dv, lo, hi in ((ax, bx - ax, x0, x1), (ay, by - ay, y0, y1)):
        if dv > 0 and v0 + dv > hi:
            t = min(t, (hi - v0) / dv)
        elif dv < 0 and v0 + dv < lo:
            t = min(t, (lo - v0) / dv)
    return ax + (bx - ax) * t, ay + (by - ay) * t, t


def _side(x, y, x0, y0, x1, y1) -> str:
    d = {"west": x - x0, "east": x1 - x, "south": y - y0, "north": y1 - y}
    return min(d, key=d.get)


def crop(map_dir, box, out_dir, name: str | None = None, seat: str | None = None, verbose: bool = True) -> dict:
    say = print if verbose else (lambda *a, **k: None)
    w = World.load(map_dir)
    cell = float(w.water_cell)
    # whole water cells, so the grid lines up
    x0, y0 = math.floor(box[0] / cell) * cell, math.floor(box[1] / cell) * cell
    x1, y1 = math.ceil(box[2] / cell) * cell, math.ceil(box[3] / cell) * cell
    x1, y1 = min(x1, math.ceil(w.width / cell) * cell), min(y1, math.ceil(w.height / cell) * cell)
    inside = lambda x, y: (x >= x0) & (x < x1) & (y >= y0) & (y < y1)

    # ------------------------------------------------------------ buildings
    b = w.b
    keep = np.flatnonzero(inside(b["x"], b["y"]))
    new_id = np.full(len(b["x"]), -1, np.int64)
    new_id[keep] = np.arange(len(keep))
    nb = {k: v[keep].copy() for k, v in b.items()}
    for k in ("parent", "child"):
        nb[k] = np.where(nb[k] >= 0, new_id[np.maximum(nb[k], 0)], -1).astype(b[k].dtype)
    nb["x"] = (nb["x"] - x0).astype(b["x"].dtype)
    nb["y"] = (nb["y"] - y0).astype(b["y"].dtype)

    # ------------------------------------------------------------ roads
    nx_, ny_ = w.node_x.astype(np.float64), w.node_y.astype(np.float64)
    nin = inside(nx_, ny_)
    xs, ys = list(nx_[nin]), list(ny_[nin])
    node_new = np.full(len(nx_), -1, np.int64)
    node_new[nin] = np.arange(int(nin.sum()))
    E = {k: [] for k in ("u", "v", "len", "cls", "lanes", "speed", "bridge")}

    def add_edge(u, v, L, e):
        E["u"].append(u); E["v"].append(v); E["len"].append(L)
        E["cls"].append(w.e_class[e]); E["lanes"].append(w.e_lanes[e]); E["speed"].append(w.e_speed[e])
        E["bridge"].append(w.e_bridge[e])

    edge_out = {}          # (inside node, outside node) -> new boundary node
    exits = []
    for e in range(len(w.e_u)):
        u, v = int(w.e_u[e]), int(w.e_v[e])
        if nin[u] and nin[v]:
            add_edge(node_new[u], node_new[v], float(w.e_len[e]), e)
            continue
        if not (nin[u] or nin[v]):
            continue
        a, o = (u, v) if nin[u] else (v, u)          # inside, outside
        key = (a, o)
        if key not in edge_out:
            px, py, t = _clip(nx_[a], ny_[a], nx_[o], ny_[o], x0, y0, x1 - 1e-3, y1 - 1e-3)
            edge_out[key] = (len(xs), t)
            xs.append(px); ys.append(py)
            cls = int(w.e_class[e])
            side = _side(px, py, x0, y0, x1, y1)
            exits.append({"node": len(xs) - 1, "name": f"the {R_NAMES.get(cls, 'road')} {side}",
                          "minor": cls >= R_COUNTY, "cls": cls})
        bn, t = edge_out[key]
        L = max(1.0, float(w.e_len[e]) * t)
        if nin[u]:
            add_edge(node_new[u], bn, L, e)
        else:
            add_edge(bn, node_new[v], L, e)
    # the original county's own exits inside the box keep their names
    for ex in w.exits:
        n = int(ex["node"])
        if nin[n]:
            exits.append({**ex, "node": int(node_new[n])})
    # ways out on the same road in both directions share a name: number repeats so they read apart
    seen = {}
    for ex in exits:
        seen[ex["name"]] = seen.get(ex["name"], 0) + 1
    count = {}
    for ex in exits:
        if seen[ex["name"]] > 1 and ex["minor"]:
            count[ex["name"]] = count.get(ex["name"], 0) + 1
            ex["name"] = f"{ex['name']} ({count[ex['name']]})"
    node_x = (np.array(xs) - x0).astype(w.node_x.dtype)
    node_y = (np.array(ys) - y0).astype(w.node_y.dtype)
    # buildings' nearest road node, now
    _, nb["node"] = cKDTree(np.column_stack([node_x, node_y])).query(np.column_stack([nb["x"], nb["y"]]))
    nb["node"] = nb["node"].astype(b["node"].dtype)

    # ------------------------------------------------------------ water, towns, lake
    ix0, iy0, ix1, iy1 = int(x0 / cell), int(y0 / cell), int(x1 / cell), int(y1 / cell)
    water = w.water[iy0:iy1, ix0:ix1].copy()
    deep = w.deep[iy0:iy1, ix0:ix1].copy()
    elev = w.elev[iy0:iy1, ix0:ix1].copy() if getattr(w, "elev", None) is not None else None
    projection = None
    if getattr(w, "projection", None):          # the same ground, from a new origin
        projection = dict(w.projection, ox=w.projection["ox"] - x0, oy=w.projection["oy"] - y0)
    town_new, towns = {}, []
    for k, t in enumerate(w.towns):
        if inside(t["x"], t["y"]):
            town_new[k] = len(towns)
            towns.append({**t, "x": t["x"] - x0, "y": t["y"] - y0, "seat": False})
    nb["town"] = np.array([town_new.get(int(k), -1) for k in nb["town"]], b["town"].dtype)
    big = [t for t in towns if not t.get("hamlet")] or towns
    seat_t = next((t for t in towns if t["name"] == seat), None) or max(big, key=lambda t: t["pop"])
    seat_t["seat"] = True
    si = towns.index(seat_t)
    lake = {}
    if w.lake and inside(w.lake.get("x", -1), w.lake.get("y", -1)):
        lake = {k: (v - x0 if k.endswith("x") else v - y0 if k.endswith("y") else v) for k, v in w.lake.items()}

    # ------------------------------------------------------------ key places
    pois = {k: int(new_id[v]) for k, v in w.pois.items() if new_id[v] >= 0}
    names = {int(new_id[k]): v for k, v in w.b_names.items() if new_id[k] >= 0}
    foot = {}
    if getattr(w, "foot", None):
        for k, v in w.foot.items():
            if k not in ("poly_ptr", "poly_xy") and len(v) == len(b["x"]):
                foot[k] = v[keep].copy()
        if "poly_ptr" in w.foot:
            ptr, xy = w.foot["poly_ptr"], w.foot["poly_xy"].reshape(-1, 2)
            parts, nptr = [], [0]
            for i in keep:
                p = xy[ptr[i]:ptr[i + 1]] - (x0, y0)
                parts.append(p)
                nptr.append(nptr[-1] + len(p))
            foot["poly_ptr"] = np.array(nptr, np.int32)
            foot["poly_xy"] = np.concatenate(parts).astype(np.float32).ravel()
    area = foot.get("area", np.full(len(keep), 200.0))
    from .osm_build import capacity_for, floors_for, stock, walls_for
    rng = np.random.default_rng(7)
    notes = []
    T = nb["type"]
    d_seat = np.hypot(nb["x"] - seat_t["x"], nb["y"] - seat_t["y"])
    in_seat = (nb["town"] == si) | (d_seat < max(1500.0, seat_t.get("r", 0) * 1.5))
    for role, btype, kinds, want in STAND_INS:
        if role in pois:
            continue
        taken = set(pois.values())
        choice = None
        for kind in kinds:
            cand = [int(k) for k in np.flatnonzero((T == kind) & in_seat) if int(k) not in taken]
            if cand:
                choice = min(cand, key=lambda k: abs(math.log(max(area[k], 30.0) / want)) + d_seat[k] / 3000.0)
                break
        if choice is None:
            notes.append(f"{role}: nothing in {seat_t['name']} could play it")
            continue
        was = B_NAMES[int(T[choice])]
        T[choice] = btype
        fl = floors_for(btype, float(area[choice]), {})
        nb["floors"][choice] = fl
        nb["cap"][choice] = capacity_for(btype, float(area[choice]), fl)
        nb["hp"][choice], nb["hold"][choice] = walls_for(btype, float(area[choice]))
        for k in ("food", "water", "meds", "chronic", "ammo", "guns", "fuel", "generator", "gen_fuel", "radio"):
            nb[k][choice] = 0
        for k, v in stock(btype, float(area[choice]), rng, si).items():
            nb[k][choice] = v
        if btype == B_GUNSHOP:
            nb["ammo"][choice], nb["guns"][choice] = 6000.0, 60
        if btype == B_HOSPITAL:
            nb["cap"][choice] = max(int(nb["cap"][choice]), 120)
        pois[role] = choice
        label = f"the {B_NAMES[btype]} in {seat_t['name']}"
        names[choice] = label
        art = "an" if was[0] in "aeiou" else "a"
        notes.append(f"{role}: {art} {was} in {seat_t['name']} ({area[choice]:,.0f} m2) plays it")

    # ------------------------------------------------------------ homes, exits, save
    res = new_id[w.residences]
    residences = res[res >= 0]
    residences = residences[np.isin(T[residences], HOMES)]
    majors = [k for k, ex in enumerate(exits) if not ex["minor"]]
    evac = min(majors, key=lambda k: (exits[k]["cls"], k)) if majors else 0
    out = World(
        name=name or f"{w.name} (cropped)", seat=seat_t["name"], width=float(x1 - x0), height=float(y1 - y0),
        water_cell=cell, water=water, node_x=node_x, node_y=node_y,
        e_u=np.array(E["u"], w.e_u.dtype), e_v=np.array(E["v"], w.e_v.dtype), e_len=np.array(E["len"], w.e_len.dtype),
        e_class=np.array(E["cls"], w.e_class.dtype), e_lanes=np.array(E["lanes"], w.e_lanes.dtype),
        e_speed=np.array(E["speed"], w.e_speed.dtype), e_bridge=np.array(E["bridge"], w.e_bridge.dtype),
        exits=exits, b=nb, b_names=names, towns=towns, pois=pois, lake=lake, river_name=w.river_name, evac_exit=evac)
    out.deep = deep
    out.residences = residences.astype(np.int32)
    out.foot = foot
    out.attribution = getattr(w, "attribution", "")
    out.elev = elev
    out.projection = projection
    out_dir = Path(out_dir)
    out.save_map(out_dir)
    population = int(round(len(residences) * PEOPLE_PER_HOME))
    info = {"name": out.name, "seat": out.seat, "box": [x0, y0, x1, y1], "km": [round((x1 - x0) / 1000, 1), round((y1 - y0) / 1000, 1)],
            "buildings": len(keep), "homes": len(residences), "population": population, "road_nodes": len(node_x),
            "exits": sum(1 for ex in exits if not ex["minor"]), "minor_exits": sum(1 for ex in exits if ex["minor"]),
            "towns": [t["name"] for t in towns if not t.get("hamlet")], "lake": lake.get("name"), "stand_ins": notes}
    lines = [f"# {out.name}: cut from {w.name}", "",
             f"- box {x0:.0f},{y0:.0f} to {x1:.0f},{y1:.0f} in {w.name}'s coordinates ({info['km'][0]} x {info['km'][1]} km)",
             f"- {len(keep):,} buildings, {len(residences):,} homes (about {population:,} people), {len(node_x):,} road nodes",
             f"- towns: {', '.join(info['towns'])}; seat {out.seat}" + (f"; {lake['name']}" if lake else ""),
             f"- ways out: {info['exits']} highways, {info['minor_exits']} smaller roads (roads cut at the edge of the box)",
             ""] + [f"- {n}" for n in notes] + ["", out.attribution if out.attribution.lower().startswith("map data") else f"Map data: {out.attribution}"]
    (out_dir / "build_report.md").write_text("\n".join(lines) + "\n", encoding="utf-8")
    say("\n".join(lines))
    return info
