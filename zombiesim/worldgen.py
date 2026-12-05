"""Procedural county generator.

Builds a fictional Texas county shaped like the real thing: a county seat on
an interstate, a creek running just north of downtown with a handful of
bridges, a reservoir with an island, small towns on state highways, a grid of
county roads with farms strung along them, and stock ponds.

The output is a World. A future OpenStreetMap loader only has to produce the
same World fields.
"""
from __future__ import annotations

import math

import numpy as np
from scipy.ndimage import distance_transform_edt
from scipy.sparse import csr_matrix
from scipy.sparse.csgraph import connected_components
from scipy.spatial import cKDTree

from .constants import *  # noqa: F403
from .names import BUSINESS_WORDS, LAST
from .world import World

SPEED = {R_INTERSTATE: 31.0, R_HIGHWAY: 25.0, R_COUNTY: 20.0, R_STREET: 11.0, R_TRACK: 7.0}
LANES = {R_INTERSTATE: 2, R_HIGHWAY: 1, R_COUNTY: 1, R_STREET: 1, R_TRACK: 1}

# type: (capacity, floors, barricade hp, holding capacity in zombies)
BSPEC = {
    B_HOUSE: (6, 1, 60, 10), B_APARTMENT: (60, 3, 90, 30), B_FARMHOUSE: (8, 1, 70, 12),
    B_CABIN: (6, 1, 40, 8), B_GROCERY: (80, 1, 80, 30), B_STORE: (40, 1, 60, 20),
    B_PHARMACY: (30, 1, 70, 20), B_GUNSHOP: (25, 2, 1100, 320), B_HOSPITAL: (420, 4, 200, 90),
    B_CLINIC: (40, 1, 80, 25), B_SCHOOL: (600, 2, 120, 40), B_CHURCH: (200, 1, 80, 30),
    B_OFFICE: (60, 2, 80, 25), B_FACTORY: (300, 1, 150, 60), B_DEPOT: (420, 1, 900, 1100),
    B_SHERIFF: (60, 2, 260, 90), B_FIRE: (30, 1, 150, 40), B_GAS: (15, 1, 40, 12),
    B_RESTAURANT: (80, 1, 60, 20), B_RADIO: (20, 2, 120, 30), B_MOTEL: (80, 2, 60, 20),
    B_NURSING: (120, 1, 80, 25), B_BUNKER: (6, 1, 1e9, 1e9), B_SHED: (2, 1, 50, 6),
    B_DOCK: (10, 1, 20, 5),
}

B_COLUMNS = {
    # name: (dtype, default)
    "type": (np.int8, 0), "x": (np.float32, 0.0), "y": (np.float32, 0.0), "cap": (np.int32, 0),
    "floors": (np.int8, 1), "hp": (np.float32, 0.0), "hold": (np.float32, 0.0), "town": (np.int16, -1),
    "node": (np.int32, -1), "food": (np.float32, 0.0), "water": (np.float32, 0.0),
    "meds": (np.float32, 0.0), "chronic": (np.float32, 0.0), "ammo": (np.float32, 0.0),
    "guns": (np.int16, 0), "fuel": (np.float32, 0.0), "well": (np.bool_, False),
    "stove": (np.bool_, False), "hens": (np.int16, 0), "crop": (np.float32, 0.0),
    "combine": (np.bool_, False), "generator": (np.int8, 0), "gen_fuel": (np.float32, 0.0),
    "fenced": (np.bool_, False), "floodlight": (np.bool_, False), "radio": (np.int8, 0),
    "boats": (np.int8, 0), "parent": (np.int32, -1), "child": (np.int32, -1),
    "island": (np.bool_, False), "dogs": (np.int8, 0), "lakeside": (np.bool_, False),
    "core": (np.bool_, False),
}


# --------------------------------------------------------------------- helpers
class WaterGrid:
    def __init__(self, width: float, height: float, cell: float):
        self.cell = cell
        self.nx, self.ny = int(math.ceil(width / cell)), int(math.ceil(height / cell))
        self.g = np.zeros((self.ny, self.nx), dtype=bool)
        yy, xx = np.mgrid[0:self.ny, 0:self.nx]
        self.cx = (xx + 0.5) * cell
        self.cy = (yy + 0.5) * cell

    def disk(self, x: float, y: float, r: float, value: bool = True) -> None:
        c = self.cell
        i0, i1 = max(0, int((x - r) / c)), min(self.nx, int((x + r) / c) + 1)
        j0, j1 = max(0, int((y - r) / c)), min(self.ny, int((y + r) / c) + 1)
        if i0 >= i1 or j0 >= j1:
            return
        sub = (self.cx[j0:j1, i0:i1] - x) ** 2 + (self.cy[j0:j1, i0:i1] - y) ** 2 <= r * r
        self.g[j0:j1, i0:i1][sub] = value

    def polyline(self, pts, halfw: float, value: bool = True) -> None:
        for (x0, y0), (x1, y1) in zip(pts[:-1], pts[1:]):
            d = math.hypot(x1 - x0, y1 - y0)
            n = max(1, int(d / (self.cell * 0.4)))
            for k in range(n + 1):
                t = k / n
                self.disk(x0 + (x1 - x0) * t, y0 + (y1 - y0) * t, halfw, value)

    def at(self, x, y):
        ix = np.clip((np.asarray(x) / self.cell).astype(np.int64), 0, self.nx - 1)
        iy = np.clip((np.asarray(y) / self.cell).astype(np.int64), 0, self.ny - 1)
        return self.g[iy, ix]

    def water_len(self, x0, y0, x1, y1) -> float:
        d = math.hypot(x1 - x0, y1 - y0)
        n = max(2, int(d / 15))
        t = np.linspace(0, 1, n)
        return float(self.at(x0 + (x1 - x0) * t, y0 + (y1 - y0) * t).mean() * d)


class Roads:
    def __init__(self):
        self.x: list[float] = []
        self.y: list[float] = []
        self.edges: dict[tuple[int, int], int] = {}
        self.forced_bridge: set[tuple[int, int]] = set()

    def node(self, x: float, y: float) -> int:
        self.x.append(float(x))
        self.y.append(float(y))
        return len(self.x) - 1

    def edge(self, a: int, b: int, cls: int, force_bridge: bool = False) -> None:
        if a == b:
            return
        k = (a, b) if a < b else (b, a)
        old = self.edges.get(k)
        if old is None or cls < old:
            self.edges[k] = cls
        if force_bridge:
            self.forced_bridge.add(k)

    def polyline(self, pts, cls: int, step: float) -> list[int]:
        ids: list[int] = []
        for (x0, y0), (x1, y1) in zip(pts[:-1], pts[1:]):
            d = math.hypot(x1 - x0, y1 - y0)
            n = max(1, int(round(d / step)))
            for k in range(n):
                t = k / n
                ids.append(self.node(x0 + (x1 - x0) * t, y0 + (y1 - y0) * t))
        ids.append(self.node(*pts[-1]))
        for a, b in zip(ids[:-1], ids[1:]):
            self.edge(a, b, cls)
        return ids


def wobble(p0, p1, rng, amp: float, n: int = 12):
    """A gently curving polyline between two points (fixed endpoints)."""
    (x0, y0), (x1, y1) = p0, p1
    d = math.hypot(x1 - x0, y1 - y0) or 1.0
    nx_, ny_ = -(y1 - y0) / d, (x1 - x0) / d
    ph1, ph2 = rng.uniform(0, 2 * math.pi, 2)
    f1, f2 = rng.uniform(0.8, 1.6), rng.uniform(2.0, 3.5)
    pts = []
    for i in range(n + 1):
        t = i / n
        off = amp * math.sin(math.pi * t) * (0.7 * math.sin(f1 * math.pi * t + ph1) + 0.3 * math.sin(f2 * math.pi * t + ph2))
        pts.append((x0 + (x1 - x0) * t + nx_ * off, y0 + (y1 - y0) * t + ny_ * off))
    return pts


def ray_to_boundary(x, y, ang, W, H, margin=1.0):
    dx, dy = math.cos(ang), math.sin(ang)
    ts = []
    if dx > 1e-9:
        ts.append((W - margin - x) / dx)
    if dx < -1e-9:
        ts.append((margin - x) / dx)
    if dy > 1e-9:
        ts.append((H - margin - y) / dy)
    if dy < -1e-9:
        ts.append((margin - y) / dy)
    t = min(t for t in ts if t > 0)
    return x + dx * t, y + dy * t


# --------------------------------------------------------------------- generator
def generate(cfg, rng: np.random.Generator) -> World:
    cc = cfg.county
    W, H = cc.width_km * 1000.0, cc.height_km * 1000.0
    water = WaterGrid(W, H, cfg.world.water_cell_m)
    roads = Roads()

    seat_x = W * 0.47 + rng.uniform(-1500, 1500)
    seat_y = H * 0.50 + rng.uniform(-1500, 1500)
    pop = int(cc.population)

    # ---------------------------------------------------------------- towns
    def town_radius(p, density):
        return math.sqrt(p / density / math.pi) * 1000.0

    towns = [{"name": cc.seat, "x": seat_x, "y": seat_y, "pop": int(pop * cc.seat_share), "seat": True}]
    towns[0]["r"] = town_radius(towns[0]["pop"], 1050)
    lake_ang = math.radians(-40 + rng.uniform(-15, 15))
    town_angles = [math.radians(a + rng.uniform(-18, 18)) for a in (95, 185, 265)]
    k = min(W, H) / 52000.0          # distances below were tuned for a 52 km county
    town_dists = [rng.uniform(13000, 17000) * k, rng.uniform(15000, 19000) * k, rng.uniform(10500, 14000) * k]
    for name, share, ang, dist in zip(cc.towns, cc.town_shares, town_angles, town_dists):
        tx = float(np.clip(seat_x + math.cos(ang) * dist, 4000 * k, W - 4000 * k))
        ty = float(np.clip(seat_y + math.sin(ang) * dist, 4000 * k, H - 4000 * k))
        p = int(pop * share)
        towns.append({"name": name, "x": tx, "y": ty, "pop": p, "seat": False, "r": town_radius(p, 1500)})

    # ---------------------------------------------------------------- water
    # Creek: west to east, ~1.2 km north of downtown.
    river_pts = []
    ph = rng.uniform(0, 2 * math.pi, 3)
    for x in np.linspace(0, W, 220):
        y = seat_y + 1250 + 1500 * math.sin(x / 7500 + ph[0]) * (min(1.0, abs(x - seat_x) / 6000)) \
            + 300 * math.sin(x / 1900 + ph[1]) + 150 * math.sin(x / 700 + ph[2])
        river_pts.append((float(x), float(y)))
    water.polyline(river_pts, 32)

    # Reservoir to the southeast with an island.
    lake_cx = seat_x + math.cos(lake_ang) * rng.uniform(11500, 13500) * k
    lake_cy = seat_y + math.sin(lake_ang) * rng.uniform(11500, 13500) * k
    lake_cx, lake_cy = float(np.clip(lake_cx, 7000 * k, W - 7000 * k)), float(np.clip(lake_cy, 6000 * k, H - 6000 * k))
    a, bax = rng.uniform(4500, 5500) * max(k, 0.6), rng.uniform(1900, 2400) * max(k, 0.75)
    rot = rng.uniform(0, math.pi)
    u = (water.cx - lake_cx) * math.cos(rot) + (water.cy - lake_cy) * math.sin(rot)
    v = -(water.cx - lake_cx) * math.sin(rot) + (water.cy - lake_cy) * math.cos(rot)
    th = np.arctan2(v / bax, u / a)
    lph = rng.uniform(0, 2 * math.pi, 3)
    bound = 1 + 0.16 * np.sin(3 * th + lph[0]) + 0.08 * np.sin(5 * th + lph[1]) + 0.05 * np.sin(9 * th + lph[2])
    lake_mask = np.sqrt((u / a) ** 2 + (v / bax) ** 2) < bound
    water.g |= lake_mask
    deep = WaterGrid(W, H, cfg.world.water_cell_m)    # deep enough to drown in: lake and ponds, not the creek
    deep.g |= lake_mask
    # island: a water cell about 700 m from any shore
    dist_to_land = distance_transform_edt(lake_mask) * water.cell
    cand = np.argwhere((dist_to_land > 620) & (dist_to_land < 780))
    if len(cand) == 0:
        cand = np.argwhere(dist_to_land == dist_to_land.max())
    iy, ix = cand[rng.integers(len(cand))]
    island_x, island_y = float(water.cx[iy, ix]), float(water.cy[iy, ix])
    island_r = 190.0
    water.disk(island_x, island_y, island_r, False)
    deep.disk(island_x, island_y, island_r, False)

    # stock ponds
    for _ in range(int(80 * W * H / 52000 ** 2)):
        px, py = rng.uniform(2000, W - 2000), rng.uniform(2000, H - 2000)
        if min(math.hypot(px - t["x"], py - t["y"]) - t["r"] for t in towns) < 800:
            continue
        pr = rng.uniform(25, 60)
        water.disk(px, py, pr)
        deep.disk(px, py, pr)

    # ---------------------------------------------------------------- interstate & highways
    inter_x = seat_x + towns[0]["r"] * 0.55
    ctrl = [(inter_x + rng.uniform(-3000, 3000), 1.0),
            (inter_x + rng.uniform(-1200, 1200), H * 0.25),
            (inter_x, seat_y),
            (inter_x + rng.uniform(-1200, 1200), H * 0.75),
            (inter_x + rng.uniform(-3000, 3000), H - 1.0)]
    inter_pts = []
    for p0, p1 in zip(ctrl[:-1], ctrl[1:]):
        seg = wobble(p0, p1, rng, 500, 8)
        inter_pts.extend(seg if not inter_pts else seg[1:])
    inter_nodes = roads.polyline(inter_pts, R_INTERSTATE, 900)
    exits = [{"node": inter_nodes[0], "name": f"{cc.interstate_name} south"},
             {"node": inter_nodes[-1], "name": f"{cc.interstate_name} north"}]

    hw_nodes_all: list[int] = list(inter_nodes)
    hw_names = ["State Highway 22", "State Highway 31", "FM 709", "US 287"]
    for k, t in enumerate(towns[1:]):
        ang = math.atan2(t["y"] - seat_y, t["x"] - seat_x)
        end = ray_to_boundary(t["x"], t["y"], ang, W, H)
        pts = wobble((seat_x, seat_y), (t["x"], t["y"]), rng, 900, 10)
        pts += wobble((t["x"], t["y"]), end, rng, 700, 8)[1:]
        ids = roads.polyline(pts, R_HIGHWAY, 1000)
        hw_nodes_all += ids
        exits.append({"node": ids[-1], "name": f"{hw_names[k]} out"})
    # fix exit names by direction
    for e in exits[2:]:
        xn, yn = roads.x[e["node"]], roads.y[e["node"]]
        d = "west" if xn < 50 else "east" if xn > W - 50 else "south" if yn < 50 else "north"
        e["name"] = e["name"].rsplit(" ", 1)[0] + f" {d}"
    # an eastern highway passing north of the lake
    east_end = ray_to_boundary(seat_x, seat_y, math.radians(rng.uniform(10, 25)), W, H)
    ids = roads.polyline(wobble((seat_x, seat_y), east_end, rng, 900, 12), R_HIGHWAY, 1000)
    hw_nodes_all += ids
    exits.append({"node": ids[-1], "name": f"{hw_names[3]} east"})

    # ---------------------------------------------------------------- towns: street grids
    town_nodes: list[list[int]] = []
    main_street_lots_axis = {}
    for ti, t in enumerate(towns):
        spacing = 150.0 if t.get("seat") else 175.0
        R = t["r"]
        n = int(R / spacing) + 2
        tang = rng.uniform(-0.15, 0.15)
        ca, sa = math.cos(tang), math.sin(tang)
        grid: dict[tuple[int, int], int] = {}
        tph = rng.uniform(0, 2 * math.pi, 4)
        # an old regular downtown grid; outside it the streets bend, blocks vary and some end in cul-de-sacs
        core = R * 0.38
        for i in range(-n, n + 1):
            for j in range(-n, n + 1):
                gx, gy = i * spacing, j * spacing
                r0 = math.hypot(gx, gy)
                th_ = math.atan2(gy, gx)
                rr = R * (1 + 0.14 * math.sin(3 * th_ + tph[0]) + 0.07 * math.sin(5 * th_ + tph[1]))
                if r0 > rr:
                    continue
                f = min(1.0, max(0.0, (r0 - core) / max(1.0, R - core)))
                if f > 0 and i != 0 and j != 0:
                    if rng.random() < 0.06 * f:
                        continue                      # a missing block corner
                    amp = 0.95 * spacing * f
                    gx += amp * math.sin(gy / (3.2 * spacing) + tph[2]) + rng.uniform(-0.12, 0.12) * spacing * f
                    gy += amp * math.sin(gx / (3.2 * spacing) + tph[3]) + rng.uniform(-0.12, 0.12) * spacing * f
                x = t["x"] + gx * ca - gy * sa
                y = t["y"] + gx * sa + gy * ca
                if not (0 < x < W and 0 < y < H) or water.at(x, y):
                    continue
                grid[(i, j)] = roads.node(x, y)
        for (i, j), a_ in grid.items():
            for di, dj in ((1, 0), (0, 1)):
                b_ = grid.get((i + di, j + dj))
                if b_ is None:
                    continue
                main = (j == 0 and dj == 0) or (i == 0 and di == 0)
                outer = math.hypot(i * spacing, j * spacing) > core
                if main or rng.random() < (0.84 if outer else 0.95):
                    roads.edge(a_, b_, R_STREET, force_bridge=(i == 0 and di == 0))
        town_nodes.append(list(grid.values()))
        main_street_lots_axis[ti] = (t["x"], t["y"], ca, sa, spacing)
        # connect highways / interstate passing through or near town
    all_hw = np.array(hw_nodes_all)
    hwx, hwy = np.array(roads.x)[all_hw], np.array(roads.y)[all_hw]
    for ti, t in enumerate(towns):
        nodes = town_nodes[ti]
        if not nodes:
            continue
        tx_, ty_ = np.array(roads.x)[nodes], np.array(roads.y)[nodes]
        tree = cKDTree(np.column_stack([tx_, ty_]))
        near = np.hypot(hwx - t["x"], hwy - t["y"]) < t["r"] * 1.15 + 300
        for hn in all_hw[near]:
            d, k = tree.query((roads.x[hn], roads.y[hn]))
            if d < 400:
                roads.edge(int(hn), nodes[k], R_STREET)

    # ---------------------------------------------------------------- county road grid
    spacing = 3300.0
    gnx, gny = int(W / spacing) + 1, int(H / spacing) + 1
    grid = {}
    for i in range(gnx + 1):
        for j in range(gny + 1):
            x = min(W - 1, max(1, i * spacing + rng.uniform(-700, 700)))
            y = min(H - 1, max(1, j * spacing + rng.uniform(-700, 700)))
            if water.at(x, y):
                continue
            if any(math.hypot(x - t["x"], y - t["y"]) < t["r"] + 250 for t in towns):
                continue
            grid[(i, j)] = (x, y)
    gid: dict[tuple[int, int], int] = {}
    for key, (x, y) in grid.items():
        gid[key] = roads.node(x, y)
    rural_edges = []
    for (i, j), a_ in gid.items():
        for di, dj in ((1, 0), (0, 1)):
            b_ = gid.get((i + di, j + dj))
            if b_ is None or rng.random() > 0.86:
                continue
            ax, ay, bx, by = roads.x[a_], roads.y[a_], roads.x[b_], roads.y[b_]
            wl = water.water_len(ax, ay, bx, by)
            if wl > 160:
                continue
            pts = wobble((ax, ay), (bx, by), rng, 250, 4)
            n_seg = max(1, int(math.hypot(bx - ax, by - ay) / 1100))
            prev = a_
            mids = []
            for s in range(1, n_seg):
                t_ = s / n_seg
                k = t_ * (len(pts) - 1)
                k0 = int(k)
                f = k - k0
                x = pts[k0][0] + (pts[min(k0 + 1, len(pts) - 1)][0] - pts[k0][0]) * f
                y = pts[k0][1] + (pts[min(k0 + 1, len(pts) - 1)][1] - pts[k0][1]) * f
                mids.append(roads.node(x, y))
            for m in mids + [b_]:
                roads.edge(prev, m, R_COUNTY)
                rural_edges.append((prev, m))
                prev = m
    # link county grid to highways and towns
    rx_all, ry_all = np.array(roads.x), np.array(roads.y)
    county_nodes = sorted({n for e in rural_edges for n in e} | set(gid.values()))
    hw_tree = cKDTree(np.column_stack([rx_all[all_hw], ry_all[all_hw]]))
    for cn in county_nodes:
        d, k = hw_tree.query((rx_all[cn], ry_all[cn]))
        if d < 1300 and not water.water_len(rx_all[cn], ry_all[cn], hwx[k], hwy[k]) > 100:
            roads.edge(cn, int(all_hw[k]), R_COUNTY)
    for ti, t in enumerate(towns):
        nodes = town_nodes[ti]
        if not nodes:
            continue
        tree = cKDTree(np.column_stack([rx_all[nodes], ry_all[nodes]]))
        for cn in county_nodes:
            dc = math.hypot(rx_all[cn] - t["x"], ry_all[cn] - t["y"])
            if dc < t["r"] + 3000:
                d, k = tree.query((rx_all[cn], ry_all[cn]))
                if d < 3200 and water.water_len(rx_all[cn], ry_all[cn], rx_all[nodes[k]], ry_all[nodes[k]]) < 100:
                    roads.edge(cn, nodes[k], R_COUNTY)

    # ---------------------------------------------------------------- hamlets (crossroads villages)
    hamlets = []
    for name in cc.hamlets:
        for _ in range(200):
            cn = county_nodes[rng.integers(len(county_nodes))]
            x, y = rx_all[cn], ry_all[cn]
            if all(math.hypot(x - t["x"], y - t["y"]) > t["r"] + 6000 * k for t in towns + hamlets) \
                    and 3000 < x < W - 3000 and 3000 < y < H - 3000:
                p = int(pop * cc.hamlet_share / len(cc.hamlets))
                hamlets.append({"name": name, "x": float(x), "y": float(y), "pop": p, "seat": False,
                                "r": town_radius(p, 900), "hamlet": True, "hub": int(cn)})
                break
    for h in hamlets:
        sp = 170.0
        n = int(h["r"] / sp) + 1
        grid = {}
        for i in range(-n, n + 1):
            for j in range(-n, n + 1):
                x, y = h["x"] + i * sp, h["y"] + j * sp
                if math.hypot(i * sp, j * sp) > h["r"] or water.at(x, y):
                    continue
                grid[(i, j)] = h["hub"] if (i, j) == (0, 0) else roads.node(x, y)
        for (i, j), a_ in grid.items():
            for di, dj in ((1, 0), (0, 1)):
                b_ = grid.get((i + di, j + dj))
                if b_ is not None:
                    roads.edge(a_, b_, R_STREET)
        town_nodes.append(list(grid.values()))
        towns.append(h)

    # ---------------------------------------------------------------- finalize road graph
    rx_all, ry_all = np.array(roads.x), np.array(roads.y)
    keep_edges = {}
    bridges = set()
    for (a_, b_), cls in roads.edges.items():
        ax, ay, bx, by = rx_all[a_], ry_all[a_], rx_all[b_], ry_all[b_]
        wl = water.water_len(ax, ay, bx, by)
        if wl <= 0:
            keep_edges[(a_, b_)] = cls
            continue
        lakeish = water.water_len(ax, ay, bx, by) > 170
        if cls <= R_HIGHWAY:
            keep = True
        elif cls == R_STREET:
            keep = (a_, b_) in roads.forced_bridge or (not lakeish and rng.random() < 0.1)
        else:
            keep = not lakeish and rng.random() < 0.55
        if keep:
            keep_edges[(a_, b_)] = cls
            bridges.add((a_, b_))
    for (a_, b_) in bridges:
        water.polyline([(rx_all[a_], ry_all[a_]), (rx_all[b_], ry_all[b_])], 12, False)
        deep.polyline([(rx_all[a_], ry_all[a_]), (rx_all[b_], ry_all[b_])], 12, False)

    # drop nodes in water / unused, connect components
    used = sorted({n for e in keep_edges for n in e})
    remap = {old: new for new, old in enumerate(used)}
    nxs, nys = rx_all[used], ry_all[used]
    E = [(remap[a_], remap[b_], cls, (a_, b_) in bridges) for (a_, b_), cls in keep_edges.items()]
    n_nodes = len(used)
    for _ in range(50):
        if not E:
            break
        ea = np.array([e[0] for e in E])
        eb = np.array([e[1] for e in E])
        g = csr_matrix((np.ones(len(E)), (ea, eb)), shape=(n_nodes, n_nodes))
        ncomp, lab = connected_components(g, directed=False)
        if ncomp == 1:
            break
        big = np.bincount(lab).argmax()
        main_idx = np.flatnonzero(lab == big)
        tree = cKDTree(np.column_stack([nxs[main_idx], nys[main_idx]]))
        for c in range(ncomp):
            if c == big:
                continue
            idx = np.flatnonzero(lab == c)
            d, k = tree.query(np.column_stack([nxs[idx], nys[idx]]))
            best = int(np.argmin(d))
            a_, b_ = int(idx[best]), int(main_idx[k[best]])
            E.append((a_, b_, R_TRACK, water.water_len(nxs[a_], nys[a_], nxs[b_], nys[b_]) > 0))
            if E[-1][3]:
                water.polyline([(nxs[a_], nys[a_]), (nxs[b_], nys[b_])], 12, False)
                deep.polyline([(nxs[a_], nys[a_]), (nxs[b_], nys[b_])], 12, False)
    e_u, e_v, e_cls, e_br = [], [], [], []
    for a_, b_, cls, br in E:
        e_u += [a_, b_]
        e_v += [b_, a_]
        e_cls += [cls, cls]
        e_br += [br, br]
    e_u = np.array(e_u, dtype=np.int32)
    e_v = np.array(e_v, dtype=np.int32)
    e_cls = np.array(e_cls, dtype=np.int8)
    e_len = (np.hypot(nxs[e_u] - nxs[e_v], nys[e_u] - nys[e_v]) * 1.04 + 1.0).astype(np.float32)
    e_speed = np.array([SPEED[c] for c in e_cls], dtype=np.float32)
    e_lanes = np.array([LANES[c] for c in e_cls], dtype=np.int8)
    for e in exits:
        e["node"] = remap.get(e["node"], -1)
    exits = [e for e in exits if e["node"] >= 0]
    # every county road that reaches the boundary is a minor exit too
    deg_nodes = set(e_u.tolist())
    for nid in range(n_nodes):
        if nid in deg_nodes and (nxs[nid] < 400 or nxs[nid] > W - 400 or nys[nid] < 400 or nys[nid] > H - 400):
            if all(nid != e["node"] for e in exits):
                exits.append({"node": nid, "name": "county road", "minor": True})
    town_nodes = [[remap[n] for n in tn if n in remap] for tn in town_nodes]

    node_tree = cKDTree(np.column_stack([nxs, nys]))

    # ---------------------------------------------------------------- buildings
    cols = {k: [] for k in B_COLUMNS}
    names: dict[int, str] = {}
    pois: dict[str, int] = {}

    def add_b(btype, x, y, town=-1, **kw):
        cap, floors, hp, hold = BSPEC[btype]
        row = {k: d for k, (_, d) in B_COLUMNS.items()}
        row.update(type=btype, x=x, y=y, cap=cap, floors=floors, hp=hp, hold=hold, town=town)
        row["node"] = int(node_tree.query((x, y))[1])
        row.update(kw)
        for k in cols:
            cols[k].append(row[k])
        return len(cols["type"]) - 1

    # lots along town streets
    eset = {}
    for a_, b_, cls in zip(e_u, e_v, e_cls):
        if a_ < b_:
            eset[(int(a_), int(b_))] = int(cls)
    lots_by_town: list[list[tuple[float, float, float]]] = []
    for ti, t in enumerate(towns):
        tn = set(town_nodes[ti])
        lots = []
        for (a_, b_), cls in eset.items():
            if cls != R_STREET or a_ not in tn or b_ not in tn:
                continue
            ax, ay, bx, by = nxs[a_], nys[a_], nxs[b_], nys[b_]
            L = math.hypot(bx - ax, by - ay)
            if L < 40:
                continue
            ux, uy = (bx - ax) / L, (by - ay) / L
            s = 16.0
            while s < L - 16:
                for side in (-1, 1):
                    x = ax + ux * s - uy * 20 * side
                    y = ay + uy * s + ux * 20 * side
                    if not water.at(x, y):
                        lots.append((x, y, math.hypot(x - t["x"], y - t["y"])))
                s += 30.0
        order = rng.permutation(len(lots))
        lots = [lots[k] for k in order]
        lots_by_town.append(lots)

    def take_lot(ti, near_center=False, max_d=None, min_d=0.0):
        lots = lots_by_town[ti]
        if not lots:
            return None
        if near_center or max_d is not None:
            best, bk = None, -1
            for k, (x, y, d) in enumerate(lots):
                if d < min_d:
                    continue
                if max_d is not None and d > max_d:
                    continue
                if near_center and (best is None or d < best):
                    best, bk = d, k
                elif not near_center:
                    bk = k
                    break
            if bk < 0:
                return None
            return lots.pop(bk)
        return lots.pop()

    seat = towns[0]
    biz = list(BUSINESS_WORDS)
    sur = list(LAST)

    def bizname(kind):
        return f"{biz[rng.integers(len(biz))]} {kind}"

    def place(btype, ti, name=None, role=None, core=False, max_d=None, min_d=0.0, **kw):
        lot = take_lot(ti, near_center=core, max_d=max_d, min_d=min_d)
        if lot is None:
            lot = take_lot(ti)
        if lot is None:
            t = towns[ti]
            lot = (t["x"] + rng.uniform(-100, 100), t["y"] + rng.uniform(-100, 100), 0)
        bid = add_b(btype, lot[0], lot[1], town=ti, core=core, **kw)
        if name:
            names[bid] = name
        if role:
            pois[role] = bid
        return bid

    scale = pop / 57200.0
    S = seat["name"]
    # --- seat core: Main Street
    place(B_SHERIFF, 0, f"{cc.name} Sheriff's Office", "sheriff", core=True, ammo=9000, guns=40,
          generator=1, gen_fuel=48, radio=2, food=400, water=300)
    owner = sur[rng.integers(len(sur))]
    gs = place(B_GUNSHOP, 0, f"{owner}'s Guns & Ammo", "gunshop", core=True, ammo=6000, guns=60, food=20)
    place(B_PHARMACY, 0, f"Main Street Pharmacy", "main_pharmacy", core=True, meds=320, chronic=18000, food=150, water=200)
    place(B_RADIO, 0, f"K{''.join(rng.choice(list('BCDHKLMRTW'), 3))} {rng.integers(88, 108)}.{rng.integers(1, 9)} FM",
          "radio_station", core=True, radio=2, generator=1, gen_fuel=96, food=30)
    for k in range(int(14 * scale)):
        place(B_STORE, 0, None, core=True, food=rng.uniform(50, 400), water=rng.uniform(20, 200))
    for k in range(int(10 * scale)):
        place(B_RESTAURANT, 0, None, core=True, food=rng.uniform(300, 900), water=100)
    for k in range(int(12 * scale)):
        place(B_OFFICE, 0, None, core=True, food=20)
    # --- seat: institutions
    hosp = place(B_HOSPITAL, 0, f"{S} Regional Medical Center", "hospital", max_d=seat["r"] * 0.55, min_d=500,
                 meds=900, chronic=12000, food=3500, water=2500, generator=1, gen_fuel=72, radio=1)
    place(B_NURSING, 0, f"{bizname('Gardens')} Care Home", "nursing_home", max_d=seat["r"] * 0.8,
          chronic=4000, food=1500, water=800, meds=40)
    place(B_PHARMACY, 0, f"{S} Discount Drug", None, max_d=seat["r"] * 0.8, meds=200, chronic=12000, food=200, water=300)
    place(B_FIRE, 0, f"{S} Fire Station 1", "fire_station", max_d=seat["r"] * 0.6, food=100, generator=1, gen_fuel=48, radio=1)
    for k in range(max(2, int(3 * scale))):
        place(B_GROCERY, 0, f"{bizname('Market')}", None, max_d=seat["r"] * 0.9,
              food=rng.uniform(5000, 11000), water=rng.uniform(1500, 4000), chronic=500)
    for k in range(max(2, int(4 * scale))):
        place(B_SCHOOL, 0, f"{S} {['High', 'Middle', 'Elementary', 'Primary'][k % 4]} School", None,
              food=rng.uniform(600, 1500), water=300)
    for k in range(int(9 * scale)):
        place(B_CHURCH, 0, f"{['First Baptist', 'First Methodist', 'St. Mary', 'Church of Christ', 'Grace', 'Calvary', 'Iglesia Bautista', 'Faith Lutheran', 'Assembly of God'][k % 9]} Church",
              None, food=rng.uniform(20, 150))
    for k in range(int(5 * scale)):
        place(B_GAS, 0, None, min_d=300, fuel=rng.uniform(20000, 45000), food=rng.uniform(200, 500), water=rng.uniform(200, 600))
    for k in range(int(30 * scale)):
        place(B_STORE, 0, None, min_d=500, food=rng.uniform(20, 600), water=rng.uniform(10, 300))
    for k in range(int(18 * scale)):
        place(B_RESTAURANT, 0, None, min_d=500, food=rng.uniform(300, 900), water=100)
    for k in range(int(22 * scale)):
        place(B_OFFICE, 0, None, min_d=400, food=20)
    for k in range(2):
        place(B_FACTORY, 0, f"{bizname(['Plastics', 'Glass Works'][k])}", None, min_d=seat["r"] * 0.7, food=100)
    for k in range(int(3 * scale)):
        place(B_CLINIC, 0, f"{bizname('Family Clinic')}", None, meds=80, chronic=2500, food=40)

    # depot: wholesale food warehouse beside the interstate north of town
    ix_ = np.array([nxs[remap[n]] for n in inter_nodes if n in remap])
    iy_ = np.array([nys[remap[n]] for n in inter_nodes if n in remap])
    target_y = seat_y + seat["r"] + 2500
    k = int(np.argmin(np.abs(iy_ - target_y) + (iy_ < seat_y) * 1e6))
    dx_side = 260.0
    dep_x, dep_y = float(ix_[k] + dx_side), float(iy_[k])
    if water.at(dep_x, dep_y):
        dep_x = float(ix_[k] - dx_side)
    dep = add_b(B_DEPOT, dep_x, dep_y, town=-1, food=rng.uniform(52000, 65000), water=rng.uniform(8000, 14000),
                fenced=True, floodlight=True, generator=1, gen_fuel=420, fuel=6000, radio=1, chronic=300, meds=30)
    names[dep] = f"{bizname('Wholesale Foods')} distribution depot"
    pois["depot"] = dep
    # motels by the interstate
    for k in range(2):
        j = min(len(ix_) - 1, max(0, k + int(np.argmin(np.abs(iy_ - seat_y)))))
        add_b(B_MOTEL, float(ix_[j] - 180), float(iy_[j] + 120 * k), town=0, food=60)

    # small towns and hamlets
    for ti, t in enumerate(towns[1:], start=1):
        hamlet = t.get("hamlet", False)
        nm = t["name"]
        if not hamlet:
            place(B_GROCERY, ti, f"{nm} Grocery", None, core=True, food=rng.uniform(1500, 3500), water=rng.uniform(400, 1200))
            place(B_PHARMACY, ti, f"{nm} Pharmacy", None, core=True, meds=rng.uniform(40, 120), chronic=rng.uniform(2000, 6000), food=50)
            place(B_CLINIC, ti, f"{nm} Clinic", None, core=True, meds=40, chronic=1500)
            place(B_SCHOOL, ti, f"{nm} School", None, food=rng.uniform(300, 700), water=150)
            place(B_FIRE, ti, f"{nm} Volunteer Fire Dept", None, core=True, radio=1, food=40)
            for k in range(2):
                place(B_CHURCH, ti, f"{nm} {['Baptist', 'Methodist'][k]} Church", None, food=rng.uniform(10, 80))
            for k in range(2):
                place(B_GAS, ti, None, fuel=rng.uniform(8000, 20000), food=rng.uniform(100, 300), water=rng.uniform(100, 300))
            for k in range(int(t["pop"] / 600)):
                place(B_STORE, ti, None, core=k < 3, food=rng.uniform(20, 300), water=rng.uniform(10, 150))
            for k in range(int(t["pop"] / 800)):
                place(B_RESTAURANT, ti, None, core=True, food=rng.uniform(150, 500), water=60)
        else:
            place(B_GAS, ti, f"{nm} General Store", None, core=True, fuel=rng.uniform(3000, 9000),
                  food=rng.uniform(200, 700), water=rng.uniform(100, 300))
            place(B_CHURCH, ti, f"{nm} Church", None, food=30)

    # ---------------------------------------------------------------- homes
    hh_mean = 2.55
    n_households = int(pop / hh_mean)
    town_pop = [t["pop"] for t in towns]
    town_hh = [int(p / hh_mean) for p in town_pop]
    rural_hh = max(0, n_households - sum(town_hh))
    residences: list[int] = []
    for ti, t in enumerate(towns):
        need = town_hh[ti]
        if t.get("seat"):
            n_apts = int(need * 0.14 / 22)
            for _ in range(n_apts):
                residences += [place(B_APARTMENT, ti, None, min_d=300, water=0)] * 22
            need -= n_apts * 22
        for _ in range(need):
            lot = take_lot(ti)
            if lot is None:
                rural_hh += 1
                continue
            residences.append(add_b(B_HOUSE, lot[0], lot[1], town=ti))

    # rural farms along county roads
    rural_e = [(a_, b_) for (a_, b_), cls in eset.items() if cls in (R_COUNTY, R_HIGHWAY, R_TRACK)
               and not any(math.hypot(nxs[a_] - t["x"], nys[a_] - t["y"]) < t["r"] + 200 for t in towns)]
    lens = np.array([math.hypot(nxs[b_] - nxs[a_], nys[b_] - nys[a_]) for a_, b_ in rural_e])
    probs = lens / lens.sum()
    placed = 0
    tries = 0
    farm_ids = []
    while placed < rural_hh and tries < rural_hh * 20:
        tries += 1
        a_, b_ = rural_e[rng.choice(len(rural_e), p=probs)]
        f = rng.uniform(0.05, 0.95)
        ax, ay, bx, by = nxs[a_], nys[a_], nxs[b_], nys[b_]
        L = math.hypot(bx - ax, by - ay) or 1
        off = rng.uniform(60, 650) * rng.choice([-1, 1])
        x = ax + (bx - ax) * f - (by - ay) / L * off
        y = ay + (by - ay) * f + (bx - ax) / L * off
        if not (50 < x < W - 50 and 50 < y < H - 50) or water.at(x, y):
            continue
        if any(math.hypot(x - t["x"], y - t["y"]) < t["r"] + 150 for t in towns):
            continue
        farm = rng.random() < 0.62
        if farm:
            bid = add_b(B_FARMHOUSE, x, y, well=rng.random() < 0.8, stove=rng.random() < 0.55,
                        hens=int(rng.integers(8, 60)) if rng.random() < 0.45 else 0,
                        crop=float(rng.uniform(800, 3000)) if rng.random() < 0.3 else 0.0,
                        combine=rng.random() < 0.16, fuel=float(rng.uniform(100, 900)) if rng.random() < 0.5 else 0.0,
                        generator=1 if rng.random() < 0.3 else 0, gen_fuel=float(rng.uniform(20, 80)),
                        radio=int(rng.choice([0, 1, 2], p=[0.5, 0.32, 0.18])))   # 2 = CB / ham set
            farm_ids.append(bid)
        else:
            bid = add_b(B_HOUSE, x, y, well=rng.random() < 0.35, stove=rng.random() < 0.3)
        residences.append(bid)
        placed += 1

    # lake: shore cabins, a marina, and the island cabin
    shore = (~water.g) & (distance_transform_edt(~water.g) * water.cell < 120) & \
            (np.hypot(water.cx - lake_cx, water.cy - lake_cy) < a * 1.6)
    shore &= ~(np.hypot(water.cx - island_x, water.cy - island_y) < island_r + 60)
    sh = np.argwhere(shore)
    lake_cabins = []
    if len(sh):
        dists = np.hypot(water.cx[sh[:, 0], sh[:, 1]] - island_x, water.cy[sh[:, 0], sh[:, 1]] - island_y)
        k = int(np.argmin(dists))
        mx, my = float(water.cx[tuple(sh[k])]), float(water.cy[tuple(sh[k])])
        dock = add_b(B_DOCK, mx, my, boats=4, fuel=300, food=20, lakeside=True)
        names[dock] = f"{cc.lake_name} marina"
        pois["marina"] = dock
        for idx in rng.choice(len(sh), size=min(len(sh), int(26 * scale)), replace=False):
            x, y = float(water.cx[tuple(sh[idx])]), float(water.cy[tuple(sh[idx])])
            bid = add_b(B_CABIN, x, y, boats=1 if rng.random() < 0.6 else 0, lakeside=True, stove=rng.random() < 0.5)
            lake_cabins.append(bid)
            residences.append(bid)
    isl = add_b(B_CABIN, island_x, island_y, boats=1, island=True, stove=True, food=float(rng.uniform(25, 45)), water=20)
    names[isl] = f"the cabin on the island in {cc.lake_name}"
    pois["island_cabin"] = isl
    residences.append(isl)

    # bunkers: under the gun shop, and a few prepper homes
    def add_bunker(parent, food, timer=True):
        px, py = cols["x"][parent], cols["y"][parent]
        bid = add_b(B_BUNKER, px, py, town=cols["town"][parent], food=food, water=food, well=True,
                    generator=2 if timer else 1, gen_fuel=float(rng.uniform(180, 260)), parent=parent,
                    ammo=float(rng.uniform(200, 1200)), meds=6, chronic=200)
        cols["child"][parent] = bid
        return bid

    gsb = add_bunker(gs, 365.0)
    names[gsb] = f"the bunker under {names[gs]}"
    pois["gunshop_bunker"] = gsb
    for r in rng.choice(len(farm_ids), size=max(1, int(len(farm_ids) * 0.006)), replace=False):
        add_bunker(farm_ids[r], float(rng.uniform(120, 400)), timer=rng.random() < 0.5)

    b = {k: np.array(v, dtype=B_COLUMNS[k][0]) for k, v in cols.items()}
    b["residences"] = np.array(residences, dtype=np.int32)  # one entry per household slot

    world = World(
        name=cc.name, seat=cc.seat, width=W, height=H, water_cell=water.cell, water=water.g,
        node_x=nxs.astype(np.float32), node_y=nys.astype(np.float32), e_u=e_u, e_v=e_v, e_len=e_len,
        e_class=e_cls, e_lanes=e_lanes, e_speed=e_speed, e_bridge=np.array(e_br, dtype=bool),
        exits=exits, b={k: v for k, v in b.items() if k != "residences"}, b_names=names,
        towns=[{k: v for k, v in t.items() if k != "hub"} for t in towns], pois=pois,
        lake={"name": cc.lake_name, "x": lake_cx, "y": lake_cy, "island_x": island_x, "island_y": island_y},
        river_name=cc.river_name,
    )
    world.residences = b["residences"]
    world.deep = deep.g
    return world
