"""Build a World from OpenStreetMap data for one real county, once.

    python -m zombiesim build-map --county "Navarro County" --state Texas --out maps/navarro

The result (world.npz, world.json, build_report.md) is what runs load with
`county.source: map`. Everything OpenStreetMap doesn't say is inferred here
and listed in the build report:

  * what an untagged building is (from shops and amenities inside it, land
    use, its size and whether it sits in town or out on a homestead)
  * floors, how many people fit, how strong the walls are, what is stored
  * which real buildings play the hospital, sheriff, gun shop, food depot
  * extra rural homes, when the map is missing some, so the census
    population has somewhere to live

Map data (c) OpenStreetMap contributors, available under the ODbL.
"""
from __future__ import annotations

import json
import math
from collections import Counter, defaultdict
from pathlib import Path

import numpy as np
from matplotlib.path import Path as MPath
from scipy.sparse import csr_matrix
from scipy.sparse.csgraph import connected_components
from scipy.spatial import cKDTree

from .constants import *  # noqa: F403
from .osm_fetch import fetch
from .world import World
from .worldgen import B_COLUMNS, BSPEC, LANES, SPEED

ROAD_CLASS = {
    "motorway": R_INTERSTATE, "motorway_link": R_INTERSTATE, "trunk": R_HIGHWAY, "trunk_link": R_HIGHWAY,
    "primary": R_HIGHWAY, "primary_link": R_HIGHWAY, "secondary": R_COUNTY, "secondary_link": R_COUNTY,
    "tertiary": R_COUNTY, "tertiary_link": R_COUNTY, "unclassified": R_COUNTY, "residential": R_STREET,
    "living_street": R_STREET, "track": R_TRACK,
}
SHOP_TYPE = {"supermarket": B_GROCERY, "grocery": B_GROCERY, "greengrocer": B_GROCERY, "butcher": B_GROCERY,
             "convenience": B_STORE, "weapons": B_GUNSHOP, "guns": B_GUNSHOP, "hunting": B_GUNSHOP,
             "chemist": B_PHARMACY}
AMENITY_TYPE = {"hospital": B_HOSPITAL, "clinic": B_CLINIC, "doctors": B_CLINIC, "dentist": B_CLINIC,
                "pharmacy": B_PHARMACY, "police": B_SHERIFF, "fire_station": B_FIRE, "school": B_SCHOOL,
                "college": B_SCHOOL, "kindergarten": B_SCHOOL, "place_of_worship": B_CHURCH, "fuel": B_GAS,
                "restaurant": B_RESTAURANT, "fast_food": B_RESTAURANT, "cafe": B_RESTAURANT, "bar": B_RESTAURANT,
                "nursing_home": B_NURSING, "social_facility": B_NURSING, "bank": B_OFFICE, "townhall": B_OFFICE,
                "courthouse": B_OFFICE, "post_office": B_OFFICE, "library": B_OFFICE, "community_centre": B_CHURCH}
BUILDING_TYPE = {"house": B_HOUSE, "detached": B_HOUSE, "residential": B_HOUSE, "semidetached_house": B_HOUSE,
                 "terrace": B_HOUSE, "bungalow": B_HOUSE, "static_caravan": B_HOUSE, "apartments": B_APARTMENT,
                 "dormitory": B_APARTMENT, "farm": B_FARMHOUSE, "cabin": B_CABIN, "church": B_CHURCH,
                 "chapel": B_CHURCH, "school": B_SCHOOL, "hospital": B_HOSPITAL, "retail": B_STORE,
                 "commercial": B_STORE, "supermarket": B_GROCERY, "office": B_OFFICE, "industrial": B_FACTORY,
                 "warehouse": B_FACTORY, "garage": B_SHED, "garages": B_SHED, "shed": B_SHED, "roof": B_SHED,
                 "carport": B_SHED, "barn": B_SHED, "farm_auxiliary": B_SHED, "storage_tank": B_SHED,
                 "hangar": B_SHED, "greenhouse": B_SHED, "fire_station": B_FIRE, "hotel": B_MOTEL,
                 "civic": B_OFFICE, "government": B_OFFICE, "public": B_OFFICE}


class Projector:
    """Equirectangular projection around the county, meters from the bounding box's SW corner."""

    def __init__(self, minlat, minlon, maxlat, maxlon, margin=800.0):
        self.lat0 = (minlat + maxlat) / 2
        self.kx = 111320.0 * math.cos(math.radians(self.lat0))
        self.ky = 110540.0
        self.minlat, self.minlon, self.margin = minlat, minlon, margin
        self.W = (maxlon - minlon) * self.kx + 2 * margin
        self.H = (maxlat - minlat) * self.ky + 2 * margin

    def xy(self, lat, lon):
        return ((np.asarray(lon) - self.minlon) * self.kx + self.margin,
                (np.asarray(lat) - self.minlat) * self.ky + self.margin)

    def params(self) -> dict:
        """Saved in world.json so later tools can place things: x = (lon - minlon) * kx + ox, and
        y the same with lat, ky, oy (terrain.to_latlon is the inverse)."""
        return {"minlat": self.minlat, "minlon": self.minlon, "lat0": self.lat0, "kx": self.kx, "ky": self.ky,
                "margin": self.margin, "ox": self.margin, "oy": self.margin}


def _geom(e):
    g = e.get("geometry") or []
    return [(p["lat"], p["lon"]) for p in g if p]


def _rings(rel) -> list:
    """Assemble a relation's outer member ways into closed rings."""
    pool = [[(p["lat"], p["lon"]) for p in m.get("geometry", []) if p]
            for m in rel.get("members", []) if m.get("type") == "way" and m.get("role") in ("outer", "")]
    pool = [w for w in pool if len(w) >= 2]
    rings = []
    while pool:
        ring = pool.pop()
        grew = True
        while ring[0] != ring[-1] and grew:
            grew = False
            for k, w in enumerate(pool):
                if w[0] == ring[-1]:
                    ring = ring + w[1:]
                elif w[-1] == ring[-1]:
                    ring = ring + w[::-1][1:]
                elif w[-1] == ring[0]:
                    ring = w[:-1] + ring
                elif w[0] == ring[0]:
                    ring = w[::-1][:-1] + ring
                else:
                    continue
                pool.pop(k)
                grew = True
                break
        if len(ring) >= 4:
            rings.append(ring)
    return rings


def _area(xs, ys) -> float:
    return 0.5 * abs(float(np.dot(xs, np.roll(ys, -1)) - np.dot(ys, np.roll(xs, -1))))


def _oriented(xs, ys):
    """Angle, width and depth of a footprint from its principal axis."""
    cx, cy = xs.mean(), ys.mean()
    X = np.stack([xs - cx, ys - cy], 1)
    if len(X) < 3:
        return 0.0, 8.0, 8.0
    _, _, vt = np.linalg.svd(X, full_matrices=False)
    ax = vt[0]
    ang = math.atan2(ax[1], ax[0])
    u = X @ ax
    v = X @ np.array([-ax[1], ax[0]])
    return ang, float(max(3.0, u.max() - u.min())), float(max(3.0, v.max() - v.min()))


def _simplify(xs, ys, max_pts=14):
    n = len(xs)
    if n <= max_pts:
        return xs, ys
    idx = np.unique(np.linspace(0, n - 1, max_pts).astype(int))
    return xs[idx], ys[idx]


# --------------------------------------------------------------------- what is stored where
def stock(t: int, area: float, rng, town: int) -> dict:
    """Supplies, generators, radios by type and size (inferred: OSM says nothing about these)."""
    a = max(area, 30.0)
    s = {}
    if t == B_GROCERY:
        s = dict(food=min(14000.0, a * rng.uniform(1.5, 3.0)), water=min(5000.0, a * rng.uniform(0.4, 1.0)), chronic=500)
    elif t == B_STORE:
        s = dict(food=rng.uniform(20, 400), water=rng.uniform(10, 250))
    elif t == B_RESTAURANT:
        s = dict(food=rng.uniform(250, 800), water=rng.uniform(40, 120))
    elif t == B_GAS:
        s = dict(fuel=rng.uniform(8000, 40000), food=rng.uniform(150, 500), water=rng.uniform(150, 500))
    elif t == B_PHARMACY:
        s = dict(meds=rng.uniform(80, 320), chronic=rng.uniform(4000, 18000), food=rng.uniform(50, 200), water=rng.uniform(80, 300))
    elif t == B_CLINIC:
        s = dict(meds=rng.uniform(30, 100), chronic=rng.uniform(1000, 3000), food=40)
    elif t == B_HOSPITAL:
        s = dict(meds=900, chronic=12000, food=3500, water=2500, generator=1, gen_fuel=72, radio=1)
    elif t == B_SCHOOL:
        s = dict(food=min(1500.0, a * 0.2), water=200)
    elif t == B_CHURCH:
        s = dict(food=rng.uniform(10, 150))
    elif t == B_SHERIFF:
        s = dict(ammo=9000, guns=40, generator=1, gen_fuel=48, radio=2, food=400, water=300)
    elif t == B_FIRE:
        s = dict(food=60, generator=1, gen_fuel=48, radio=1)
    elif t == B_NURSING:
        s = dict(chronic=4000, food=1500, water=800, meds=40)
    elif t == B_MOTEL:
        s = dict(food=60)
    elif t == B_FACTORY:
        s = dict(food=60)
    elif t == B_OFFICE:
        s = dict(food=20)
    return s


def floors_for(t: int, area: float, tags: dict) -> int:
    lv = tags.get("building:levels")
    if lv:
        try:
            return max(1, min(12, int(float(lv.split(";")[0]))))
        except ValueError:
            pass
    if t == B_HOSPITAL:
        return 3 if area > 3000 else 2
    if t == B_APARTMENT:
        return 2 if area < 900 else 3
    if t in (B_OFFICE, B_MOTEL) and area > 600:
        return 2
    if t == B_SCHOOL and area > 4000:
        return 2
    return 1


def capacity_for(t: int, area: float, floors: int) -> int:
    per = {B_HOUSE: 30, B_FARMHOUSE: 30, B_CABIN: 25, B_APARTMENT: 30, B_HOSPITAL: 25, B_NURSING: 25,
           B_SCHOOL: 6, B_CHURCH: 4, B_MOTEL: 30}.get(t, 12)
    return int(max(2, min(5000, area * floors / per)))


def walls_for(t: int, area: float) -> tuple[float, float]:
    """Barricade hit points and how many of the dead the walls hold before giving (inferred)."""
    hp0, hold0 = BSPEC[t][2], BSPEC[t][3]
    perim = 4.0 * math.sqrt(max(area, 20.0))
    hold = max(6.0, hold0 * 0.4 + perim / 6.0)
    hp = hp0 * max(0.6, min(4.0, math.sqrt(max(area, 40.0) / 150.0)))
    return float(hp), float(hold)


# --------------------------------------------------------------------- the build
def build(county: str, state: str, out_dir: Path, population: int, seat_name: str | None = None,
          seed: int = 1, verbose: bool = True, terrain: bool = True, elev_source=None) -> Path:
    """`terrain`: also fetch the elevation grid (terrain.py); `elev_source(lat, lon)` stands in for
    the download (tests)."""
    out_dir = Path(out_dir)
    rng = np.random.default_rng(seed)
    data = fetch(county, state, out_dir / "osm", verbose=verbose)
    report: dict = {"inferred": Counter(), "notes": []}
    say = print if verbose else (lambda *a, **k: None)

    # ---------------------------------------------------------- boundary and projection
    brel = data["boundary"]["elements"][0]
    bd = brel["bounds"]
    P = Projector(bd["minlat"], bd["minlon"], bd["maxlat"], bd["maxlon"])
    W, H = P.W, P.H
    rings = _rings(brel)
    county_paths = []
    for r in rings:
        x, y = P.xy([p[0] for p in r], [p[1] for p in r])
        county_paths.append(MPath(np.column_stack([x, y])))

    def in_county(xs, ys):
        pts = np.column_stack([xs, ys])
        m = np.zeros(len(pts), bool)
        for cp in county_paths:
            m |= cp.contains_points(pts)
        return m

    say(f"county {county}: {W / 1000:.1f} x {H / 1000:.1f} km")

    # ---------------------------------------------------------- water
    cell = 50.0
    nx, ny = int(math.ceil(W / cell)), int(math.ceil(H / cell))
    water = np.zeros((ny, nx), bool)
    deep = np.zeros((ny, nx), bool)
    lakes = []

    def fill(xs, ys, grids):
        x0, x1 = max(0, int(xs.min() / cell)), min(nx - 1, int(xs.max() / cell) + 1)
        y0, y1 = max(0, int(ys.min() / cell)), min(ny - 1, int(ys.max() / cell) + 1)
        if x1 < x0 or y1 < y0:
            return 0
        gx, gy = np.meshgrid(np.arange(x0, x1 + 1), np.arange(y0, y1 + 1))
        pts = np.column_stack([(gx.ravel() + 0.5) * cell, (gy.ravel() + 0.5) * cell])
        inside = MPath(np.column_stack([xs, ys])).contains_points(pts).reshape(gy.shape)
        for g in grids:
            g[y0:y1 + 1, x0:x1 + 1] |= inside
        return int(inside.sum())

    def line(xs, ys, half, grids, value=True):
        for (xa, ya), (xb, yb) in zip(zip(xs[:-1], ys[:-1]), zip(xs[1:], ys[1:])):
            d = math.hypot(xb - xa, yb - ya)
            n = max(1, int(d / (cell * 0.4)))
            for k in range(n + 1):
                t = k / n
                x, y = xa + (xb - xa) * t, ya + (yb - ya) * t
                if not (-half <= x <= W + half and -half <= y <= H + half):
                    continue   # off the map (a negative index would wrap the whole row)
                if value and half * 2 < cell:
                    # narrower than a cell: just the cells the line runs through, so a creek
                    # tagged as a river is one cell wide, not a band of two or three
                    ix0 = ix1 = min(nx - 1, max(0, int(x / cell)))
                    iy0 = iy1 = min(ny - 1, max(0, int(y / cell)))
                else:
                    ix0, ix1 = max(0, int((x - half) / cell)), min(nx - 1, int((x + half) / cell))
                    iy0, iy1 = max(0, int((y - half) / cell)), min(ny - 1, int((y + half) / cell))
                for g in grids:
                    g[iy0:iy1 + 1, ix0:ix1 + 1] = value

    for e in data["water"]["elements"]:
        t = e.get("tags", {})
        if e["type"] == "way" and t.get("waterway"):
            # rivers and canals get in the way; creeks and ditches can be waded and stay off the mask
            g = _geom(e)
            if t["waterway"] in ("river", "canal") and len(g) >= 2:
                xs, ys = P.xy([p[0] for p in g], [p[1] for p in g])
                line(xs, ys, 20, [water])
            continue
        polys = []
        if e["type"] == "way":
            g = _geom(e)
            if len(g) >= 4 and g[0] == g[-1]:
                polys.append(g)
        else:
            polys += [r for r in _rings(e) if r[0] == r[-1]]   # an unclosed ring would close with a long straight edge
        for g in polys:
            xs, ys = P.xy([p[0] for p in g], [p[1] for p in g])
            n = fill(xs, ys, [water, deep])
            if n and t.get("name"):
                lakes.append((n, t["name"], float(xs.mean()), float(ys.mean()), xs, ys))
    lakes.sort(key=lambda r: -r[0])
    say(f"water: {water.mean():.1%} of the map, deep {deep.mean():.1%}; biggest: {', '.join(l[1] for l in lakes[:3])}")

    # ---------------------------------------------------------- roads
    ways = []
    usage = Counter()
    for e in data["roads"]["elements"]:
        hw = e.get("tags", {}).get("highway")
        if hw not in ROAD_CLASS or "nodes" not in e:
            continue
        g = _geom(e)
        if len(g) != len(e["nodes"]) or len(g) < 2:
            continue
        ways.append(e)
        for nid in e["nodes"]:
            usage[nid] += 1
        usage[e["nodes"][0]] += 1
        usage[e["nodes"][-1]] += 1
    node_xy: dict[int, tuple] = {}
    keep_nodes = set()
    edges = []                    # (a, b, cls, length, bridge, ref)
    for e in ways:
        tags = e["tags"]
        cls = ROAD_CLASS[tags["highway"]]
        bridge = tags.get("bridge") in ("yes", "viaduct")
        ref = tags.get("ref") or tags.get("name") or ""
        g = _geom(e)
        xs, ys = P.xy([p[0] for p in g], [p[1] for p in g])
        ids = e["nodes"]
        for nid, x, y in zip(ids, xs, ys):
            node_xy[nid] = (float(x), float(y))
        # keep junctions, ends, and enough shape points to follow the curve
        last_k = 0
        seg_len = 0.0
        prev_dir = None
        for k in range(1, len(ids)):
            d = math.hypot(xs[k] - xs[k - 1], ys[k] - ys[k - 1])
            seg_len += d
            dirn = math.atan2(ys[k] - ys[k - 1], xs[k] - xs[k - 1])
            turn = abs((dirn - prev_dir + math.pi) % (2 * math.pi) - math.pi) if prev_dir is not None else 0
            prev_dir = dirn
            end = k == len(ids) - 1
            if end or usage[ids[k]] > 1 or seg_len > 140 or (turn > 0.35 and seg_len > 25):
                a, b = ids[last_k], ids[k]
                if a != b:
                    edges.append((a, b, cls, seg_len, bridge, ref))
                    keep_nodes.add(a)
                    keep_nodes.add(b)
                last_k = k
                seg_len = 0.0
    nodes = sorted(keep_nodes)
    nxs = np.array([node_xy[n][0] for n in nodes], np.float32)
    nys = np.array([node_xy[n][1] for n in nodes], np.float32)
    inside = in_county(nxs, nys)
    idx_of = {n: k for k, n in enumerate(nodes)}
    # roads that leave the county: the inside end becomes a way out
    exits_raw = {}
    E = []
    for a, b, cls, L, br, ref in edges:
        ia, ib = idx_of[a], idx_of[b]
        if inside[ia] and inside[ib]:
            E.append((ia, ib, cls, L, br))
        elif inside[ia] != inside[ib] and cls <= R_COUNTY:
            k = ia if inside[ia] else ib
            if k not in exits_raw or cls < exits_raw[k][0]:
                exits_raw[k] = (cls, ref)
    # keep the connected network
    keep = np.flatnonzero(inside)
    remap = -np.ones(len(nodes), np.int64)
    remap[keep] = np.arange(len(keep))
    E = [(int(remap[a]), int(remap[b]), c, L, br) for a, b, c, L, br in E]
    nxs, nys = nxs[keep], nys[keep]
    n_nodes = len(nxs)
    ea = np.array([e[0] for e in E])
    eb = np.array([e[1] for e in E])
    gmat = csr_matrix((np.ones(len(E)), (ea, eb)), shape=(n_nodes, n_nodes))
    ncomp, lab = connected_components(gmat, directed=False)
    big = np.bincount(lab).argmax()
    main = np.flatnonzero(lab == big)
    tree = cKDTree(np.column_stack([nxs[main], nys[main]]))
    linked = 0
    for c in range(ncomp):
        if c == big:
            continue
        idx = np.flatnonzero(lab == c)
        d, k = tree.query(np.column_stack([nxs[idx], nys[idx]]))
        j = int(np.argmin(d))
        if d[j] < 2500:
            E.append((int(idx[j]), int(main[k[j]]), R_TRACK, float(d[j]) * 1.1, False))
            linked += 1
    gmat = csr_matrix((np.ones(len(E)), ([e[0] for e in E], [e[1] for e in E])), shape=(n_nodes, n_nodes))
    _, lab = connected_components(gmat, directed=False)
    big = np.bincount(lab).argmax()
    keep2 = np.flatnonzero(lab == big)
    remap2 = -np.ones(n_nodes, np.int64)
    remap2[keep2] = np.arange(len(keep2))
    E = [(int(remap2[a]), int(remap2[b]), c, L, br) for a, b, c, L, br in E if remap2[a] >= 0 and remap2[b] >= 0]
    nxs, nys = nxs[keep2], nys[keep2]
    report["notes"].append(f"{linked} small road pieces joined to the network with farm tracks")
    e_u, e_v, e_cls, e_len, e_br = [], [], [], [], []
    seen = set()
    for a, b, c, L, br in E:
        key = (min(a, b), max(a, b))
        if a == b or key in seen:
            continue
        seen.add(key)
        e_u += [a, b]
        e_v += [b, a]
        e_cls += [c, c]
        e_len += [L + 1, L + 1]
        e_br += [br, br]
    e_u = np.array(e_u, np.int32)
    e_v = np.array(e_v, np.int32)
    e_cls = np.array(e_cls, np.int8)
    e_br = np.array(e_br, bool)
    lanes = {R_INTERSTATE: 2, R_HIGHWAY: 1, R_COUNTY: 1, R_STREET: 1, R_TRACK: 1}
    e_lanes = np.array([lanes[int(c)] for c in e_cls], np.int8)
    e_speed = np.array([SPEED[int(c)] for c in e_cls], np.float32)
    # bridges carry roads over water
    for a, b, br in zip(e_u, e_v, e_br):
        if br and a < b:
            line(np.array([nxs[a], nxs[b]]), np.array([nys[a], nys[b]]), 12, [water, deep], False)
    cx_mid, cy_mid = W / 2, H / 2
    exits = []
    for k, (cls, ref) in exits_raw.items():
        j = int(remap[k]) if remap[k] >= 0 else -1
        j = int(remap2[j]) if j >= 0 else -1
        if j < 0:
            continue
        ang = math.degrees(math.atan2(nys[j] - cy_mid, nxs[j] - cx_mid))
        dirn = ["east", "northeast", "north", "northwest", "west", "southwest", "south", "southeast"][int(((ang + 22.5) % 360) // 45)]
        name = (ref.replace(";", "/") + " " + dirn).strip() if ref else f"county road {dirn}"
        exits.append({"node": j, "name": name, "minor": cls > R_HIGHWAY, "cls": int(cls)})
    exits.sort(key=lambda e: (e["minor"], e["name"]))
    # the emergency broadcast sends people out the biggest road; among those, the northern end
    # (for Navarro that is I-45 toward Dallas)
    evac_exit = min(range(len(exits)), key=lambda k: (exits[k]["cls"], -float(nys[exits[k]["node"]])))
    say(f"evacuation route: {exits[evac_exit]['name']}")
    say(f"roads: {len(nxs):,} nodes, {len(e_u) // 2:,} segments, {sum(1 for e in exits if not e['minor'])} highway exits")

    # ---------------------------------------------------------- places and towns
    places = []
    for e in data["places"]["elements"]:
        t = e.get("tags", {})
        if t.get("place") not in ("city", "town", "village", "hamlet") or "name" not in t:
            continue
        lat, lon = (e["lat"], e["lon"]) if "lat" in e else (e["center"]["lat"], e["center"]["lon"])
        x, y = P.xy(lat, lon)
        if not in_county(np.array([x]), np.array([y]))[0]:
            continue
        try:
            pop = int(str(t.get("population", "0")).replace(",", ""))
        except ValueError:
            pop = 0
        places.append({"name": t["name"], "x": float(x), "y": float(y), "pop": pop, "kind": t["place"]})
    seat = None
    if seat_name:
        seat = next((p for p in places if p["name"] == seat_name), None)
    if seat is None:
        seat = max(places, key=lambda p: p["pop"])
    towns = []
    for p in sorted(places, key=lambda p: -p["pop"]):
        if p["kind"] == "hamlet" or p["pop"] < 100:
            towns.append({"name": p["name"], "x": p["x"], "y": p["y"], "pop": max(p["pop"], 60), "seat": False,
                          "r": 350.0, "hamlet": True})
        else:
            dens = 900.0 if p["pop"] > 5000 else 650.0
            towns.append({"name": p["name"], "x": p["x"], "y": p["y"], "pop": p["pop"], "seat": p is seat,
                          "r": math.sqrt(p["pop"] / dens / math.pi) * 1000.0 * 1.15})
    towns.sort(key=lambda t: (not t["seat"], t.get("hamlet", False), -t["pop"]))
    say(f"towns: {', '.join(t['name'] for t in towns if not t.get('hamlet'))}")

    def town_of(x, y):
        best, bd = -1, 1e18
        for k, t in enumerate(towns):
            d = math.hypot(x - t["x"], y - t["y"])
            if d < t["r"] * 1.15 and d / t["r"] < bd:
                best, bd = k, d / t["r"]
        return best

    # ---------------------------------------------------------- land use and points of interest
    landuse = []
    for e in data["landuse"]["elements"]:
        g = _geom(e)
        if len(g) >= 4:
            xs, ys = P.xy([p[0] for p in g], [p[1] for p in g])
            landuse.append((e["tags"].get("landuse"), MPath(np.column_stack([xs, ys])), xs.min(), xs.max(), ys.min(), ys.max()))

    def landuse_at(x, y):
        for kind, path, x0, x1, y0, y1 in landuse:
            if x0 <= x <= x1 and y0 <= y <= y1 and path.contains_point((x, y)):
                return kind
        return None

    pois = []
    for e in data["pois"]["elements"]:
        t = e.get("tags", {})
        lat, lon = (e["lat"], e["lon"]) if "lat" in e else (e.get("center", {}).get("lat"), e.get("center", {}).get("lon"))
        if lat is None:
            continue
        x, y = P.xy(lat, lon)
        kind = None
        if t.get("amenity") in AMENITY_TYPE:
            kind = AMENITY_TYPE[t["amenity"]]
        elif "shop" in t:
            kind = SHOP_TYPE.get(t["shop"], B_STORE)
        elif "office" in t:
            kind = B_OFFICE
        elif t.get("tourism") in ("hotel", "motel"):
            kind = B_MOTEL
        elif t.get("leisure") in ("marina", "slipway"):
            kind = B_DOCK
        if kind is None:
            continue
        pois.append({"x": float(x), "y": float(y), "type": kind, "name": t.get("name"), "tags": t})

    # ---------------------------------------------------------- buildings
    cols = {k: [] for k in B_COLUMNS}
    extra = {"fw": [], "fd": [], "fang": [], "area": [], "osm": [], "src": []}
    poly_ptr = [0]
    poly_xy: list = []
    names: dict[int, str] = {}
    node_tree = cKDTree(np.column_stack([nxs, nys]))

    def add_b(btype, x, y, area, fang, fw, fd, xs=None, ys=None, town=-1, osm_id=0, src="osm", name=None, tags=None, **kw):
        tags = tags or {}
        floors = floors_for(btype, area, tags)
        hp, hold = walls_for(btype, area)
        row = {k: d for k, (_, d) in B_COLUMNS.items()}
        row.update(type=btype, x=x, y=y, cap=capacity_for(btype, area, floors), floors=floors, hp=hp, hold=hold,
                   town=town, node=int(node_tree.query((x, y))[1]))
        row.update(stock(btype, area, rng, town))
        row.update(kw)
        for k in cols:
            cols[k].append(row[k])
        extra["fw"].append(fw)
        extra["fd"].append(fd)
        extra["fang"].append(fang)
        extra["area"].append(area)
        extra["osm"].append(osm_id)
        extra["src"].append(src)
        if xs is None:
            c, s_ = math.cos(fang), math.sin(fang)
            hw_, hd_ = fw / 2, fd / 2
            corners = [(-hw_, -hd_), (hw_, -hd_), (hw_, hd_), (-hw_, hd_)]
            xs = np.array([x + u * c - v * s_ for u, v in corners])
            ys = np.array([y + u * s_ + v * c for u, v in corners])
        sx_, sy_ = _simplify(np.asarray(xs), np.asarray(ys))
        poly_xy.extend(np.column_stack([sx_, sy_]).ravel().tolist())
        poly_ptr.append(len(poly_xy) // 2)
        bid = len(cols["type"]) - 1
        if name:
            names[bid] = name
        return bid

    raw = []
    for e in data["buildings"]["elements"]:
        g = _geom(e)
        if len(g) < 3:
            continue
        xs, ys = P.xy([p[0] for p in g], [p[1] for p in g])
        cx, cy = float(xs.mean()), float(ys.mean())
        raw.append((e, xs, ys, cx, cy, _area(xs, ys)))
    rc = np.array([[r[3], r[4]] for r in raw])
    ok = in_county(rc[:, 0], rc[:, 1])
    raw = [r for r, k in zip(raw, ok) if k]
    say(f"buildings in the county: {len(raw):,}")
    bxy = np.array([[r[3], r[4]] for r in raw])
    btree = cKDTree(bxy)
    # points of interest claim the building they sit in (or the nearest one close by)
    claim: dict[int, dict] = {}
    unplaced = []
    for p in pois:
        d, k = btree.query((p["x"], p["y"]))
        if d < 45 or MPath(np.column_stack([raw[k][1], raw[k][2]])).contains_point((p["x"], p["y"])):
            old = claim.get(int(k))
            prio = {B_HOSPITAL: 9, B_SHERIFF: 8, B_FIRE: 7, B_PHARMACY: 6, B_GROCERY: 5, B_SCHOOL: 5, B_GAS: 4}
            if old is None or prio.get(p["type"], 1) > prio.get(old["type"], 1):
                claim[int(k)] = p
        else:
            unplaced.append(p)
    # rural homesteads: buildings within 90 m of each other; the most house-like is the house
    town_idx = np.array([town_of(x, y) for x, y in bxy])
    areas = np.array([r[5] for r in raw])
    rural = town_idx < 0
    homestead_house = np.zeros(len(raw), bool)
    if rural.any():
        ridx = np.flatnonzero(rural)
        rt = cKDTree(bxy[ridx])
        pairs = rt.query_pairs(90.0, output_type="ndarray")
        gm = csr_matrix((np.ones(len(pairs)), (pairs[:, 0], pairs[:, 1])), shape=(len(ridx), len(ridx))) if len(pairs) else csr_matrix((len(ridx), len(ridx)))
        _, glab = connected_components(gm, directed=False)
        groups = defaultdict(list)
        for k, gl in zip(ridx, glab):
            groups[gl].append(k)
        for members in groups.values():
            # house-like: 70-450 m2, closest to 180 m2
            cand = [k for k in members if 60 <= areas[k] <= 500]
            if cand:
                homestead_house[min(cand, key=lambda k: abs(areas[k] - 180))] = True
    for k, (e, xs, ys, cx, cy, area) in enumerate(raw):
        tags = e.get("tags", {})
        bt = tags.get("building", "yes")
        town = int(town_idx[k])
        p = claim.get(k)
        name = None
        if p is not None:
            btype = p["type"]
            name = p["name"]
        elif bt in BUILDING_TYPE:
            btype = BUILDING_TYPE[bt]
        else:
            report["inferred"]["building use (from land use, size, setting)"] += 1
            lu = landuse_at(cx, cy)
            if area < 45:
                btype = B_SHED
            elif town < 0:
                if homestead_house[k]:
                    btype = B_FARMHOUSE if (lu in ("farmland", "farmyard", "meadow") or rng.random() < 0.62) else B_HOUSE
                elif area > 2500:
                    btype = B_FACTORY
                else:
                    btype = B_SHED              # barns, workshops, sheds
            elif lu in ("commercial", "retail"):
                btype = B_STORE if area < 2500 else B_GROCERY if area < 6000 else B_FACTORY
            elif lu == "industrial":
                btype = B_FACTORY
            elif area <= 380:
                btype = B_HOUSE
            elif area <= 1200:
                d_c = math.hypot(cx - towns[town]["x"], cy - towns[town]["y"]) / max(1.0, towns[town]["r"])
                btype = B_STORE if d_c < 0.35 else (B_APARTMENT if rng.random() < 0.35 else B_STORE)
            elif area <= 5000:
                btype = B_OFFICE if rng.random() < 0.4 else B_FACTORY
            else:
                btype = B_FACTORY
        if bt == "static_caravan":
            report["inferred"]["mobile homes treated as houses"] += 1
        ang, fw, fd = _oriented(xs, ys)
        extra_kw = {}
        if btype == B_FARMHOUSE:
            extra_kw = dict(well=rng.random() < 0.8, stove=rng.random() < 0.55,
                            hens=int(rng.integers(8, 60)) if rng.random() < 0.45 else 0,
                            crop=float(rng.uniform(800, 3000)) if rng.random() < 0.3 else 0.0,
                            combine=rng.random() < 0.16, fuel=float(rng.uniform(100, 900)) if rng.random() < 0.5 else 0.0,
                            generator=1 if rng.random() < 0.3 else 0, gen_fuel=float(rng.uniform(20, 80)),
                            radio=int(rng.choice([0, 1, 2], p=[0.5, 0.32, 0.18])))
            report["inferred"]["farm wells, hens, crops, generators, radios"] += 1
        elif btype == B_HOUSE and town < 0:
            extra_kw = dict(well=rng.random() < 0.35, stove=rng.random() < 0.3)
        add_b(btype, cx, cy, area, ang, fw, fd, xs, ys, town=town, osm_id=int(e["id"]), name=name, tags=tags, **extra_kw)
    # points of interest with no building drawn: give them one
    for p in unplaced:
        if p["type"] in (B_DOCK,):
            continue
        town = town_of(p["x"], p["y"])
        add_b(p["type"], p["x"], p["y"], 400.0, 0.0, 20, 20, town=town, src="inferred", name=p["name"], tags=p["tags"])
        report["inferred"]["buildings added for points of interest with no outline"] += 1

    def arr(k):
        return np.array(cols[k], dtype=B_COLUMNS[k][0])

    # ---------------------------------------------------------- key places
    pois_out: dict[str, int] = {}
    T = arr("type")
    X, Y = arr("x"), arr("y")
    A = np.array(extra["area"])
    seat_i = next(k for k, t in enumerate(towns) if t["seat"])
    sx0, sy0 = towns[seat_i]["x"], towns[seat_i]["y"]
    dseat = np.hypot(X - sx0, Y - sy0)

    def pick(role, types, near_seat=True, name_has=None, fallback=None, label=None, prefer_big=False):
        cand = np.flatnonzero(np.isin(T, types))
        if name_has:
            named = [k for k in cand if name_has.lower() in (names.get(int(k)) or "").lower()]
            if named:
                cand = np.array(named)
        taken = set(pois_out.values())
        cand = np.array([k for k in cand if int(k) not in taken], np.int64)
        if len(cand) == 0 and fallback is not None:
            cand = np.array([k for k in fallback() if int(k) not in taken], np.int64)
            if len(cand):
                report["notes"].append(f"{role}: no {B_NAMES[types[0]]} on the map; inferred one ({label})")
        if len(cand) == 0:
            return -1
        score = dseat[cand] if near_seat else -A[cand]
        if prefer_big:
            score = score - A[cand] * 0.5
        b = int(cand[int(np.argmin(score))])
        pois_out[role] = b
        if label and b not in names:
            names[b] = label
        return b

    pick("hospital", [B_HOSPITAL], name_has="hospital")
    pick("sheriff", [B_SHERIFF], name_has="sheriff")
    pick("fire_station", [B_FIRE])
    pick("main_pharmacy", [B_PHARMACY])
    # the gun shop: a store downtown if none is tagged
    def downtown_store():
        c = np.flatnonzero((T == B_STORE) & (dseat < 900) & (A > 120) & (A < 900))
        return c[np.argsort(dseat[c])][:1] if len(c) else c
    gs = pick("gunshop", [B_GUNSHOP], fallback=downtown_store, label=f"the gun shop in {towns[seat_i]['name']}")
    if gs >= 0:
        cols["type"][gs] = B_GUNSHOP
        cols["ammo"][gs] = 6000.0
        cols["guns"][gs] = 60
        cols["hp"][gs] = float(BSPEC[B_GUNSHOP][2])
        cols["hold"][gs] = float(BSPEC[B_GUNSHOP][3])
    # the food depot: the biggest warehouse-sized building within reach of the interstate
    inter = np.flatnonzero(e_cls == R_INTERSTATE)
    if len(inter):
        it = cKDTree(np.column_stack([nxs[e_u[inter]], nys[e_u[inter]]]))
        dI, _ = it.query(np.column_stack([X, Y]))
    else:
        dI = np.full(len(X), 1e9)
    cand = np.flatnonzero((T == B_FACTORY) & (dI < 1500) & (dseat < 12000))
    if len(cand):
        dep = int(cand[np.argmax(A[cand])])
        cols["type"][dep] = B_DEPOT
        for k, v in dict(food=float(rng.uniform(52000, 65000)), water=float(rng.uniform(8000, 14000)), fenced=True,
                         floodlight=True, generator=1, gen_fuel=420.0, fuel=6000.0, radio=1, chronic=300.0, meds=30.0,
                         hp=float(BSPEC[B_DEPOT][2]), hold=float(BSPEC[B_DEPOT][3])).items():
            cols[k][dep] = v
        cols["cap"][dep] = max(cols["cap"][dep], 420)
        names[dep] = names.get(dep) or "a wholesale food distribution warehouse by the interstate"
        pois_out["depot"] = dep
        report["notes"].append(f"food depot: the largest warehouse near I-45 ({A[dep]:,.0f} m2) plays the depot (inferred)")
    # radio station and nursing home, if not tagged
    def downtown_office():
        c = np.flatnonzero(np.isin(T, [B_OFFICE, B_STORE]) & (dseat < 1500) & (A > 150))
        c = np.array([k for k in c if int(k) not in set(pois_out.values())], np.int64)
        return c[np.argsort(dseat[c])][:1]
    rs = pick("radio_station", [B_RADIO], fallback=downtown_office, label=f"a radio station in {towns[seat_i]['name']}")
    if rs >= 0:
        cols["type"][rs] = B_RADIO
        cols["radio"][rs] = 2
        cols["generator"][rs] = 1
        cols["gen_fuel"][rs] = 96.0
    def big_home():
        c = np.flatnonzero((T == B_APARTMENT) & (dseat < 4000))
        return c[np.argsort(-A[c])][:1] if len(c) else c
    nh = pick("nursing_home", [B_NURSING], fallback=big_home, label=f"a care home in {towns[seat_i]['name']}")
    if nh >= 0:
        cols["type"][nh] = B_NURSING
        for k, v in stock(B_NURSING, A[nh], rng, 0).items():
            cols[k][nh] = v
    # the lake: a marina at a slipway (or the nearest shore), and a cabin on an island if there is one
    lake = {}
    if lakes:
        n, lname, lx, ly, lxs, lys = lakes[0]
        lake = {"name": lname, "x": lx, "y": ly}
        isl = None
        for e in data["places"]["elements"]:
            t = e.get("tags", {})
            if t.get("place") in ("island", "islet"):
                c = e.get("center") or {"lat": e.get("lat"), "lon": e.get("lon")}
                if c.get("lat") is None:
                    continue
                ix, iy = P.xy(c["lat"], c["lon"])
                if MPath(np.column_stack([lxs, lys])).contains_point((ix, iy)):
                    isl = (float(ix), float(iy), t.get("name"))
                    break
        near_deep = _near_lake(np.array([q["x"] for q in pois]), np.array([q["y"] for q in pois]), deep, cell, 600.0) if pois else []
        lake_box = (lxs.min() - 2000, lxs.max() + 2000, lys.min() - 2000, lys.max() + 2000)
        slips = [q for q, nd in zip(pois, near_deep) if q["type"] == B_DOCK and nd
                 and lake_box[0] < q["x"] < lake_box[1] and lake_box[2] < q["y"] < lake_box[3]]
        if isl:
            lake.update(island_x=isl[0], island_y=isl[1])
            ib = add_b(B_CABIN, isl[0], isl[1], 70.0, 0.0, 9, 7, town=-1, src="inferred",
                       name=f"the cabin on {isl[2] or 'the island'} in {lname}", boats=1, island=True,
                       stove=True, food=float(rng.uniform(25, 45)), water=20.0)
            pois_out["island_cabin"] = ib
            report["notes"].append(f"a cabin placed on {isl[2] or 'an island'} in {lname} (inferred)")
        if slips or isl:
            if slips:
                sp = min(slips, key=lambda p: (p["x"] - (isl[0] if isl else lx)) ** 2 + (p["y"] - (isl[1] if isl else ly)) ** 2)
                mx, my, mname = sp["x"], sp["y"], sp["name"] or f"a boat ramp on {lname}"
            else:
                mx, my, mname = lx, ly, f"a boat ramp on {lname}"
            mb = add_b(B_DOCK, mx, my, 60.0, 0.0, 12, 6, town=-1, src="inferred", name=mname, boats=4, fuel=300.0,
                       food=20.0, lakeside=True)
            pois_out["marina"] = mb
    # bunkers: under the gun shop, and on a few farms
    def add_bunker(parent, food, timer=True):
        bid = add_b(B_BUNKER, cols["x"][parent], cols["y"][parent], 30.0, 0.0, 5, 5, town=cols["town"][parent],
                    src="inferred", food=food, water=food, well=True, generator=2 if timer else 1,
                    gen_fuel=float(rng.uniform(180, 260)), parent=parent, ammo=float(rng.uniform(200, 1200)), meds=6.0, chronic=200.0)
        cols["child"][parent] = bid
        cols["hp"][bid] = float(BSPEC[B_BUNKER][2])
        cols["hold"][bid] = float(BSPEC[B_BUNKER][3])
        return bid
    if gs >= 0:
        pois_out["gunshop_bunker"] = add_bunker(gs, 365.0)
        names[pois_out["gunshop_bunker"]] = "the bunker under the gun shop"
    farms = [k for k, t in enumerate(cols["type"]) if t == B_FARMHOUSE]
    for k in rng.choice(len(farms), size=max(1, int(len(farms) * 0.006)), replace=False):
        add_bunker(farms[int(k)], float(rng.uniform(120, 400)), timer=rng.random() < 0.5)
    report["inferred"]["prepper bunkers on farms"] += max(1, int(len(farms) * 0.006))

    # ---------------------------------------------------------- homes for everyone
    T = np.array(cols["type"])
    X, Y = np.array(cols["x"]), np.array(cols["y"])
    households = int(round(population / 2.55))
    slots: list[int] = []
    for k, t in enumerate(T):
        if t in (B_HOUSE, B_FARMHOUSE, B_CABIN) and not cols["island"][k]:
            slots.append(k)
        elif t == B_APARTMENT:
            units = max(4, int(extra["area"][k] * cols["floors"][k] / 85))
            slots += [k] * units
    have = len(slots)
    added = 0
    if have < households:
        # the map is missing homes (rural coverage is patchy): add homesteads along country roads,
        # where there are fewest buildings already
        need = households - have
        rural_e = [(a, b) for a, b, c in zip(e_u, e_v, e_cls) if a < b and c in (R_COUNTY, R_HIGHWAY, R_TRACK)]
        lens = np.array([math.hypot(nxs[b] - nxs[a], nys[b] - nys[a]) for a, b in rural_e])
        probs = lens / lens.sum()
        allb = cKDTree(np.column_stack([X, Y]))
        tries = 0
        while added < need and tries < need * 40:
            tries += 1
            a, b = rural_e[int(rng.choice(len(rural_e), p=probs))]
            f = rng.uniform(0.05, 0.95)
            L = math.hypot(nxs[b] - nxs[a], nys[b] - nys[a]) or 1.0
            off = rng.uniform(50, 400) * rng.choice([-1, 1])
            x = nxs[a] + (nxs[b] - nxs[a]) * f - (nys[b] - nys[a]) / L * off
            y = nys[a] + (nys[b] - nys[a]) * f + (nxs[b] - nxs[a]) / L * off
            if not (100 < x < W - 100 and 100 < y < H - 100):
                continue
            ix, iy = int(x / cell), int(y / cell)
            if water[min(ny - 1, iy), min(nx - 1, ix)] or not in_county(np.array([x]), np.array([y]))[0]:
                continue
            if town_of(x, y) >= 0 or allb.query((x, y))[0] < 120:
                continue
            ang = math.atan2(nys[b] - nys[a], nxs[b] - nxs[a])
            farm = rng.random() < 0.6
            kw = dict(well=rng.random() < 0.8, stove=rng.random() < 0.55,
                      hens=int(rng.integers(8, 60)) if rng.random() < 0.45 else 0,
                      combine=rng.random() < 0.16, radio=int(rng.choice([0, 1, 2], p=[0.5, 0.32, 0.18]))) if farm else {}
            k = add_b(B_FARMHOUSE if farm else B_HOUSE, x, y, 170.0, ang, 15, 11, town=-1, src="inferred", **kw)
            slots.append(k)
            added += 1
        report["notes"].append(f"the map had homes for {have:,} households; {added:,} rural homesteads added along "
                               f"county roads to house {population:,} people (inferred)")
    rng.shuffle(slots)
    residences = slots[:households]
    vacant = max(0, len(slots) - households)
    report["notes"].append(f"{households:,} households placed; {vacant:,} homes left empty")

    # ---------------------------------------------------------- assemble and save
    b = {k: np.array(v, dtype=B_COLUMNS[k][0]) for k, v in cols.items()}
    # a mapped building is never standing in a river: where one falls in a river's cell, the
    # cell is the bank (lakes are drawn from their own outlines and keep their cells)
    mapped = np.array([s == "osm" for s in extra["src"]], bool)
    bix = np.clip((b["x"][mapped] / cell).astype(int), 0, nx - 1)
    biy = np.clip((b["y"][mapped] / cell).astype(int), 0, ny - 1)
    banks = water[biy, bix] & ~deep[biy, bix]
    water[biy[banks], bix[banks]] = False
    if banks.any():
        report["notes"].append(f"{int(banks.sum()):,} river cells holding mapped buildings treated as bank")
    # nor in a lake: OpenStreetMap draws a reservoir at full pool, and a 50 m cell whose centre is in
    # it swallows the houses on its shore. Where a mapped building falls in a lake cell, that cell is
    # shore, and so is a strip of cells back to dry land when it sits further out (a point or a spit
    # too narrow for the grid to see)
    shore = _lake_shore(water, deep, b["x"][mapped], b["y"][mapped], cell)
    if shore:
        report["notes"].append(f"{shore:,} lake cells under or behind mapped buildings treated as shore")
    b["lakeside"] = b["lakeside"] | _near_lake(b["x"], b["y"], deep, cell, 120.0)
    world = World(
        name=county, seat=towns[seat_i]["name"], width=W, height=H, water_cell=cell, water=water,
        node_x=nxs.astype(np.float32), node_y=nys.astype(np.float32), e_u=e_u, e_v=e_v,
        e_len=np.array(e_len, np.float32), e_class=e_cls, e_lanes=e_lanes, e_speed=e_speed, e_bridge=e_br,
        exits=exits, evac_exit=evac_exit, b=b, b_names=names, towns=towns, pois=pois_out, lake=lake,
        river_name=next((l[1] for l in lakes if "creek" in l[1].lower()), ""),
    )
    world.residences = np.array(residences, np.int32)
    world.deep = deep
    world.foot = {"fw": np.array(extra["fw"], np.float32), "fd": np.array(extra["fd"], np.float32),
                  "fang": np.array(extra["fang"], np.float32), "area": np.array(extra["area"], np.float32),
                  "poly_ptr": np.array(poly_ptr, np.int32), "poly_xy": np.array(poly_xy, np.float32),
                  "src_inferred": np.array([s != "osm" for s in extra["src"]], bool)}
    world.attribution = "Map data (c) OpenStreetMap contributors, ODbL"
    world.projection = P.params()
    if terrain or elev_source is not None:
        from .terrain import grid
        try:
            e = grid(world.projection, nx, ny, cell, out_dir / "terrain", source=elev_source, verbose=verbose)
            world.elev = np.round(e, 1).astype(np.float32)
            world.attribution += "; elevation: AWS Terrain Tiles (open data)" if elev_source is None else ""
            say(f"terrain: {float(e.min()):.0f} to {float(e.max()):.0f} m")
        except OSError as ex:           # offline: the map works without it
            report["notes"].append(f"no elevation grid ({ex}); rebuild online to add it")
            say(f"terrain: skipped ({ex})")
    out_dir.mkdir(parents=True, exist_ok=True)
    world.save_map(out_dir)
    _write_report(out_dir, world, report, county, state, population, have, added)
    say(f"saved {out_dir}: {world.n_b:,} buildings, {len(residences):,} households")
    return out_dir


def _lake_shore(water: np.ndarray, deep: np.ndarray, xs, ys, cell: float) -> int:
    """Dry the lake cells under buildings (and a straight strip from each back to the nearest dry
    cell), in place in both grids; returns how many cells it dried."""
    from scipy.ndimage import distance_transform_edt
    nyy, nxx = water.shape
    bix = np.clip((np.asarray(xs) / cell).astype(int), 0, nxx - 1)
    biy = np.clip((np.asarray(ys) / cell).astype(int), 0, nyy - 1)
    hit = water[biy, bix] & deep[biy, bix]
    if not hit.any():
        return 0
    _, (ri, ci) = distance_transform_edt(water, return_indices=True)     # each cell's nearest dry cell
    dried = 0
    for y, x in sorted(set(zip(biy[hit].tolist(), bix[hit].tolist()))):
        ty, tx = int(ri[y, x]), int(ci[y, x])
        steps = max(abs(ty - y), abs(tx - x))
        for k in range(steps + 1):
            yy = y + round((ty - y) * k / steps) if steps else y
            xx = x + round((tx - x) * k / steps) if steps else x
            if water[yy, xx]:
                water[yy, xx] = False
                deep[yy, xx] = False
                dried += 1
    return dried


def _near_lake(xs, ys, deep, cell, r):
    from scipy.ndimage import distance_transform_edt
    dist = distance_transform_edt(~deep) * cell
    ny, nx = deep.shape
    ix = np.clip((xs / cell).astype(int), 0, nx - 1)
    iy = np.clip((ys / cell).astype(int), 0, ny - 1)
    return dist[iy, ix] < r


def _write_report(out_dir, world, report, county, state, population, have, added):
    T = world.b["type"]
    src = world.foot["src_inferred"]
    lines = [f"# {county}, {state}: map build report", "",
             "Built from OpenStreetMap. Map data (c) OpenStreetMap contributors, available under the",
             "Open Database License (ODbL): https://www.openstreetmap.org/copyright", "",
             "## What's in it", "",
             f"- {world.width / 1000:.1f} x {world.height / 1000:.1f} km, {world.n_nodes:,} road nodes, "
             f"{world.n_edges // 2:,} road segments, {sum(1 for e in world.exits if not e.get('minor'))} highway exits",
             f"- {world.n_b:,} buildings ({int((~src).sum()):,} from the map, {int(src.sum()):,} added)",
             f"- towns: " + ", ".join(f"{t['name']} ({t['pop']:,})" for t in world.towns if not t.get("hamlet")),
             f"- key places: " + ", ".join(f"{k} = {world.building_label(v)}" for k, v in world.pois.items()),
             "", "## Building uses", ""]
    for t, n in Counter(int(x) for x in T).most_common():
        lines.append(f"- {B_NAMES[t]}: {n:,}")
    lines += ["", "## Filled in (not in the map)", ""]
    for k, v in report["inferred"].most_common():
        lines.append(f"- {k}: {v:,}")
    lines += ["- floors (unless tagged), capacity, barricade strength and how many of the undead the walls hold: every building, from its use and footprint",
              "- food, water, medicine, fuel, ammunition stored: every building, from its use and size",
              "- dogs, guns, vehicles, pantries: assigned with the people at the start of each run"]
    lines += ["", "## Notes", ""] + [f"- {n}" for n in report["notes"] if n]
    (out_dir / "build_report.md").write_text("\n".join(lines) + "\n", encoding="utf-8")
