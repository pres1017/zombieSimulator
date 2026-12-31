"""The map builder, on a tiny made-up county written as an Overpass cache."""
from __future__ import annotations

import json
import os
import subprocess
import sys
from pathlib import Path

import numpy as np
import pytest

ROOT = Path(__file__).resolve().parents[1]
ZSIM = ROOT / "rust/target/release/zsim"
sys.path.insert(0, str(ROOT / "tools"))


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
    # a main street north of the houses: the hospital on the east side, offices and shops on the west
    street = [(0.637, j, kind) for j, kind in enumerate(["office", "retail", "warehouse", "retail", "hospital", "office"])]
    street += [(0.662, j, kind) for j, kind in enumerate(["retail", "office", "retail"])]
    for a, j, kind in street:
        c = pt(a, 0.35 + 0.05 * j + 0.025); dl, dn = 0.00012, 0.0002
        g = [{"lat": c["lat"] - dl, "lon": c["lon"] - dn}, {"lat": c["lat"] - dl, "lon": c["lon"] + dn},
             {"lat": c["lat"] + dl, "lon": c["lon"] + dn}, {"lat": c["lat"] + dl, "lon": c["lon"] - dn}]
        g.append(g[0]); k += 1
        bl.append({"type": "way", "id": k, "geometry": g, "tags": {"building": kind}})
    J("buildings", bl)
    creek = [pt(0.4625, x / 20) for x in range(21)]   # through the houses at lat 0.4625 (the row at 0.462)
    lake = [pt(0.1, 0.1), pt(0.1, 0.3), pt(0.25, 0.3), pt(0.25, 0.1), pt(0.1, 0.1)]
    J("water", [{"type": "way", "id": 7001, "geometry": creek, "tags": {"waterway": "river", "name": "Fake Creek"}},
                {"type": "way", "id": 7002, "geometry": lake, "tags": {"natural": "water", "name": "Fake Lake"}}])
    J("landuse", [])
    J("pois", [])
    J("places", [{"type": "node", "id": 8001, "lat": lat0 + 0.52 * dlat, "lon": lon0 + 0.5 * dlon, "tags": {"place": "town", "name": "Faketown", "population": "800"}}])


def test_a_creek_is_one_cell_wide_and_never_runs_through_a_mapped_building(tmp_path):
    from mapbuild.osm_build import build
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


def test_a_house_on_a_lake_shore_stands_on_dry_ground_joined_to_the_land():
    """A reservoir drawn at full pool swallows shore houses on a 50 m grid: their cells, and a strip
    back to the land when they stand further out, become shore; the rest of the lake stays."""
    from scipy.ndimage import label
    from mapbuild.osm_build import _lake_shore
    water = np.zeros((20, 20), bool)
    water[:, 8:] = True                       # a lake east of x = 400 m
    deep = water.copy()
    xs = np.array([425.0, 575.0, 100.0])      # one on the edge cell, one three cells out, one inland
    ys = np.array([500.0, 800.0, 100.0])
    dried = _lake_shore(water, deep, xs, ys, 50.0)
    assert dried == 5                         # the edge one's cell; the other's and three back to the land
    assert not water[10, 8] and not water[16, 11] and not water[16, 8]
    assert not deep[16, 11] and deep[0, 19]
    lab, _ = label(~water)
    assert lab[16, 11] == lab[16, 0]          # joined to the land, not an island
    assert water.sum() == 240 - 5


def test_built_and_cropped_maps_carry_their_ground(tmp_path):
    """The elevation grid matches the water grid, and a crop cuts it and moves the projection with it."""
    from mapbuild.crop import crop
    from mapbuild.osm_build import build
    from mapbuild.terrain import to_latlon
    from mapbuild.world import World
    full = tmp_path / "full"
    write_fake_county(full)
    hill = lambda lat, lon: 100.0 + (lat - 32.0) * 2000.0 + (lon + 96.5) * 500.0     # rising to the north-east
    build("Fake County", "Texas", full, population=300, verbose=False, terrain=False, elev_source=hill)
    w = World.load(full)
    assert w.elev.shape == w.water.shape and w.elev.dtype == np.float32
    assert w.elev[-1, -1] > w.elev[0, 0] and w.elev[:, 0].argmax() == w.elev.shape[0] - 1
    lat, lon = to_latlon(w.projection, 25.0, 25.0)           # the south-west cell's centre
    assert abs(w.elev[0, 0] - hill(lat, lon)) < 0.06
    info = crop(full, (w.width / 2, 0.0, w.width, w.height), tmp_path / "east", name="East", verbose=False)
    c = World.load(tmp_path / "east")
    assert c.elev.shape == c.water.shape
    x0 = info["box"][0]
    k = int(x0 / w.water_cell)
    assert np.array_equal(c.elev, w.elev[:, k:k + c.elev.shape[1]])
    # the same spot on the ground, in each map's own coordinates
    assert np.allclose(to_latlon(c.projection, 25.0, 25.0), to_latlon(w.projection, x0 + 25.0, 25.0))
    # a map built without it loads without it
    build("Fake County", "Texas", tmp_path / "flat", population=300, verbose=False, terrain=False) if write_fake_county(tmp_path / "flat") is None else None
    assert World.load(tmp_path / "flat").elev is None


def test_a_cropped_county_keeps_what_is_inside(tmp_path):
    from mapbuild.crop import crop
    from mapbuild.osm_build import build
    from mapbuild.world import World
    full = tmp_path / "full"
    write_fake_county(full)
    build("Fake County", "Texas", full, population=300, verbose=False)
    w = World.load(full)
    box = (0.0, 0.0, w.width / 2, w.height)
    info = crop(full, box, tmp_path / "half", name="Half", verbose=False)
    c = World.load(tmp_path / "half")
    x1, y1 = info["box"][2], info["box"][3]
    assert c.name == "Half" and c.seat == "Faketown"
    assert len(c.b["x"]) == int(((w.b["x"] < x1) & (w.b["y"] < y1)).sum()) == info["buildings"]
    assert 0 < len(c.b["x"]) < len(w.b["x"])
    assert (c.node_x >= 0).all() and (c.node_x <= x1).all() and (c.node_y >= 0).all() and (c.node_y <= y1).all()
    assert (c.e_u < len(c.node_x)).all() and (c.e_v < len(c.node_x)).all() and (c.e_len > 0).all()
    # roads cut by the box end on its edge and lead out of the county
    assert info["exits"] + info["minor_exits"] >= 2
    edge = [e for e in c.exits if abs(c.node_x[e["node"]] - x1) < 1.0]
    assert edge and all(e["name"].startswith("the ") and "east" in e["name"] for e in edge)
    # what the half lost, its own buildings play
    assert "hospital" in w.pois and not any("could play" in n for n in info["stand_ins"])
    for role in ("hospital", "sheriff", "fire_station", "main_pharmacy", "gunshop"):
        assert 0 <= c.pois[role] < len(c.b["x"])
    assert len(set(c.pois.values())) == len(c.pois)
    assert c.water.shape == (round(y1 / c.water_cell), round(x1 / c.water_cell))


def test_the_engine_runs_a_county_built_and_cut_here(tmp_path):
    """What the two files are for: `zsim` reads them, finds homes for everybody and plays an hour."""
    if not ZSIM.exists():
        assert not os.environ.get("ZSIM_REQUIRED"), "no zsim: cargo build --release -p sim-cli"
        pytest.skip("no zsim: cargo build --release -p sim-cli (in rust/)")
    from mapbuild.crop import crop
    from mapbuild.osm_build import build
    from mapbuild.world import World
    full = tmp_path / "full"
    write_fake_county(full)
    build("Fake County", "Texas", full, population=300, verbose=False)
    w = World.load(full)
    crop(full, (0.0, 0.0, w.width / 2, w.height), tmp_path / "half", name="Half", verbose=False)
    for name, people in (("full", 300), ("half", 115)):
        run = [ZSIM, "run", tmp_path / f"{name}-run", "--new", "--set", f"county.map={tmp_path / name}",
               "--set", "county.source=map", "--set", f"county.population={people}", "--ticks", "12"]
        r = subprocess.run([str(a) for a in run], cwd=ROOT, capture_output=True, text=True)
        assert r.returncode == 0, r.stderr
        head = json.loads(r.stdout)["head"]
        assert head["tick"] == 12
        assert head["living"] + head["infected"] + head["dead"] + head["escaped"] == people
