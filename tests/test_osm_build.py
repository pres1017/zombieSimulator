"""The map builder, on a tiny made-up county written as an Overpass cache."""
from __future__ import annotations

import json
from pathlib import Path

import numpy as np


def write_fake_county(root: Path) -> None:
    """Six square kilometres: a town grid with a creek (tagged a river) through a row of houses,
    a highway, a lake and some farms along the highway."""
    out = root / "osm"
    out.mkdir(parents=True, exist_ok=True)
    lat0, lon0, dlat, dlon = 32.0, -96.5, 0.06, 0.07          # about 6.7 x 6.6 km
    pt = lambda a, b: {"lat": lat0 + a * dlat, "lon": lon0 + b * dlon}
    ring = [pt(0, 0), pt(0, 1), pt(1, 1), pt(1, 0), pt(0, 0)]
    J = lambda name, els: (out / f"{name}.json").write_text(json.dumps({"elements": els}))
    J("boundary", [{"type": "relation", "id": 1, "bounds": {"minlat": lat0, "minlon": lon0, "maxlat": lat0 + dlat, "maxlon": lon0 + dlon},
                    "members": [{"type": "way", "role": "outer", "geometry": ring}], "tags": {"name": "Fake County"}}])
    roads, nid = [], [100]
    def way(pts, hw, wid):
        ids = []
        for p in pts: nid[0] += 1; ids.append(nid[0])
        roads.append({"type": "way", "id": wid, "nodes": ids, "geometry": pts, "tags": {"highway": hw, "name": f"r{wid}"}})
    # a highway across the county, and a grid of streets in town; shared nodes need shared ids
    grid = {}
    def gid(i, j):
        if (i, j) not in grid: nid[0] += 1; grid[(i, j)] = nid[0]
        return grid[(i, j)]
    w = 1000
    for i in range(6):     # streets east-west at lat 0.40..0.65, west-east 0.35..0.65
        a = 0.40 + 0.05 * i
        pts = [pt(a, 0.35 + 0.05 * j) for j in range(7)]
        roads.append({"type": "way", "id": w, "nodes": [gid(i, j) for j in range(7)], "geometry": pts, "tags": {"highway": "residential"}}); w += 1
    for j in range(7):
        pts = [pt(0.40 + 0.05 * i, 0.35 + 0.05 * j) for i in range(6)]
        roads.append({"type": "way", "id": w, "nodes": [gid(i, j) for i in range(6)], "geometry": pts, "tags": {"highway": "residential"}}); w += 1
    hw = [pt(0.0, 0.5)] + [pt(0.40 + 0.05 * i, 0.50) for i in range(6)] + [pt(1.0, 0.5)]
    roads.append({"type": "way", "id": w, "nodes": [9001] + [gid(i, 3) for i in range(6)] + [9002], "geometry": hw, "tags": {"highway": "primary", "ref": "TX 1"}})
    J("roads", roads)
    # houses along the streets; the creek runs right beside the row at lat 0.475
    bl = []
    k = 50000
    for i in range(5):
        for j in range(6):
            for f in (0.012, 0.025, 0.038):
                c = pt(0.40 + 0.05 * i + 0.012, 0.35 + 0.05 * j + f)
                dl, dn = 0.00006, 0.00008
                g = [{"lat": c["lat"] - dl, "lon": c["lon"] - dn}, {"lat": c["lat"] - dl, "lon": c["lon"] + dn},
                     {"lat": c["lat"] + dl, "lon": c["lon"] + dn}, {"lat": c["lat"] + dl, "lon": c["lon"] - dn}]
                g.append(g[0]); k += 1
                bl.append({"type": "way", "id": k, "geometry": g, "tags": {"building": "house"}})
    for a in [x / 100 for x in range(5, 36, 2)] + [x / 100 for x in range(70, 96, 2)]:
        c = pt(a, 0.508); dl, dn = 0.00008, 0.0001
        g = [{"lat": c["lat"] - dl, "lon": c["lon"] - dn}, {"lat": c["lat"] - dl, "lon": c["lon"] + dn},
             {"lat": c["lat"] + dl, "lon": c["lon"] + dn}, {"lat": c["lat"] + dl, "lon": c["lon"] - dn}]
        g.append(g[0]); k += 1
        bl.append({"type": "way", "id": k, "geometry": g, "tags": {"building": "farmhouse"}})
    J("buildings", bl)
    creek = [pt(0.4625, x / 20) for x in range(21)]   # through the houses at lat 0.4625 (the row at 0.462)
    lake = [pt(0.1, 0.1), pt(0.1, 0.3), pt(0.25, 0.3), pt(0.25, 0.1), pt(0.1, 0.1)]
    J("water", [{"type": "way", "id": 7001, "geometry": creek, "tags": {"waterway": "river", "name": "Fake Creek"}},
                {"type": "way", "id": 7002, "geometry": lake, "tags": {"natural": "water", "name": "Fake Lake"}}])
    J("landuse", [])
    J("pois", [])
    J("places", [{"type": "node", "id": 8001, "lat": lat0 + 0.52 * dlat, "lon": lon0 + 0.5 * dlon, "tags": {"place": "town", "name": "Faketown", "population": "800"}}])


def test_a_creek_is_one_cell_wide_and_never_runs_through_a_mapped_building(tmp_path):
    from zombiesim.osm_build import build
    write_fake_county(tmp_path)
    build("Fake County", "Texas", tmp_path, population=300, verbose=False)
    W = np.load(tmp_path / "world.npz")
    cell = json.loads((tmp_path / "world.json").read_text())["water_cell"]
    wat, deep = W["water"], W["deep"]
    mapped = ~W["foot_src_inferred"]
    ix = (W["b_x"][mapped] / cell).astype(int)
    iy = (W["b_y"][mapped] / cell).astype(int)
    assert not wat[iy, ix].any()
    creek = wat & ~deep
    assert creek.any()
    assert creek.sum(axis=0).max() == 1       # an east-west creek: one cell in each column
    assert deep.sum() > 50                    # the lake keeps its cells
