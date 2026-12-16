"""The static world: water, roads, buildings, towns. Plus road routing.

A World is produced by a world source (procedural generator today, an
OpenStreetMap loader later). Everything that changes during a run (supplies,
barricades, who is inside) lives in mutable copies held by the simulation.
"""
from __future__ import annotations

import json
import math
from collections import OrderedDict
from dataclasses import dataclass, field
from pathlib import Path

import numpy as np
from scipy.sparse import csr_matrix
from scipy.sparse.csgraph import dijkstra
from scipy.spatial import cKDTree

from .constants import B_NAMES


@dataclass
class World:
    name: str
    seat: str
    width: float
    height: float
    water_cell: float
    water: np.ndarray                 # bool [ny, nx]
    # roads (directed edges; each road appears twice)
    node_x: np.ndarray
    node_y: np.ndarray
    e_u: np.ndarray
    e_v: np.ndarray
    e_len: np.ndarray
    e_class: np.ndarray
    e_lanes: np.ndarray
    e_speed: np.ndarray
    e_bridge: np.ndarray
    exits: list                       # [{"node": int, "name": str}]
    # buildings: dict of numpy arrays, all same length
    b: dict
    b_names: dict                     # building id -> proper name (POIs only)
    towns: list                       # [{"name", "x", "y", "r", "pop"}]
    pois: dict                        # role -> building id
    lake: dict = field(default_factory=dict)
    river_name: str = ""
    evac_exit: int = 1                # the exit the emergency broadcast names

    # ------------------------------------------------------------ derived
    def __post_init__(self) -> None:
        self.n_nodes = len(self.node_x)
        self.n_edges = len(self.e_u)
        self.n_b = len(self.b["type"])
        self.ny, self.nx = self.water.shape
        self.edge_of = {(int(u), int(v)): i for i, (u, v) in enumerate(zip(self.e_u, self.e_v))}
        self.node_tree = cKDTree(np.column_stack([self.node_x, self.node_y]))
        self.b_tree = cKDTree(np.column_stack([self.b["x"], self.b["y"]]))
        order = np.argsort(self.e_u, kind="stable")
        self.out_edges_sorted = order
        self.out_ptr = np.searchsorted(self.e_u[order], np.arange(self.n_nodes + 1))

    # Indexes derived from the roads and buildings: a checkpoint leaves them out and a load rebuilds them
    # from what it holds (the buildings as they are now, added ones included). The nearest-road index is
    # rebuilt when first asked for. Each was checked to give the same answers rebuilt (tests/test_checkpoint_size.py).
    DERIVED = ("edge_of", "node_tree", "b_tree", "out_edges_sorted", "out_ptr", "_road_idx")

    def __getstate__(self) -> dict:
        state = dict(self.__dict__)
        for k in self.DERIVED:
            state.pop(k, None)
        return state

    def __setstate__(self, state: dict) -> None:
        self.__dict__.update(state)               # a checkpoint from before this holds them: kept as they are
        if "edge_of" not in state:
            self.edge_of = {(int(u), int(v)): i for i, (u, v) in enumerate(zip(self.e_u, self.e_v))}
        if "node_tree" not in state:
            self.node_tree = cKDTree(np.column_stack([self.node_x, self.node_y]))
        if "b_tree" not in state:
            self.b_tree = cKDTree(np.column_stack([self.b["x"], self.b["y"]]))
        if "out_edges_sorted" not in state:
            order = np.argsort(self.e_u, kind="stable")
            self.out_edges_sorted = order
            self.out_ptr = np.searchsorted(self.e_u[order], np.arange(self.n_nodes + 1))

    # ------------------------------------------------------------ geometry
    def _cell(self, x, y):
        """Water-grid indices of one point, or None for arrays."""
        if type(x) in (float, int, np.float32, np.float64) and type(y) in (float, int, np.float32, np.float64):
            return (min(self.ny - 1, max(0, int(y / self.water_cell))),
                    min(self.nx - 1, max(0, int(x / self.water_cell))))
        return None

    def water_at(self, x, y):
        c = self._cell(x, y)
        if c is not None:
            return self.water[c]
        ix = np.clip((np.asarray(x) / self.water_cell).astype(np.int64), 0, self.nx - 1)
        iy = np.clip((np.asarray(y) / self.water_cell).astype(np.int64), 0, self.ny - 1)
        return self.water[iy, ix]

    def deep_at(self, x, y):
        deep = getattr(self, "deep", None)
        if deep is None:
            return self.water_at(x, y)
        c = self._cell(x, y)
        if c is not None:
            return deep[c]
        ix = np.clip((np.asarray(x) / self.water_cell).astype(np.int64), 0, self.nx - 1)
        iy = np.clip((np.asarray(y) / self.water_cell).astype(np.int64), 0, self.ny - 1)
        return deep[iy, ix]

    def line_crosses_water(self, x0, y0, x1, y1, step=25.0) -> bool:
        d = math.hypot(x1 - x0, y1 - y0)
        n = max(2, int(d / step))
        t = np.linspace(0.0, 1.0, n)
        return bool(self.water_at(x0 + (x1 - x0) * t, y0 + (y1 - y0) * t).any())

    def nearest_node(self, x: float, y: float) -> int:
        return int(self.node_tree.query((x, y))[1])

    def nearest_road_point(self, x: float, y: float):
        """The nearest point on any road: (edge, px, py, t), t running 0..1 from e_u to e_v."""
        idx = getattr(self, "_road_idx", None)
        if idx is None:
            idx = self._road_idx = RoadIndex(self.node_x, self.node_y, self.e_u, self.e_v, self.e_len)
        return idx.nearest(x, y)

    def nearest_town(self, x: float, y: float):
        best, bd = None, 1e18
        for t in self.towns:
            d = math.hypot(t["x"] - x, t["y"] - y) - t["r"]
            if d < bd:
                best, bd = t, d
        return best, max(0.0, bd)

    def describe_place(self, x: float, y: float) -> str:
        """Human description like 'Ashford' or '14 km west of Ashford'."""
        town, d = self.nearest_town(x, y)
        if d < 300:
            return town["name"]
        ang = math.degrees(math.atan2(y - town["y"], x - town["x"]))
        dirs = ["east", "northeast", "north", "northwest", "west", "southwest", "south", "southeast"]
        dname = dirs[int(((ang + 22.5) % 360) // 45)]
        dist = math.hypot(x - town["x"], y - town["y"]) / 1000
        return f"{dist:.0f} km {dname} of {town['name']}"

    def building_label(self, bid: int) -> str:
        if bid < 0:
            return "outdoors"
        if bid in self.b_names:
            return self.b_names[bid]
        t = int(self.b["type"][bid])
        art = "an" if B_NAMES[t][0] in "aeiou" else "a"
        where = self.describe_place(self.b['x'][bid], self.b['y'][bid])
        if t == 2 or "km" in where:              # "a farm 4 km south of Drane", not "in 4 km ..."
            return f"{art} {B_NAMES[t]} {where}"
        return f"{art} {B_NAMES[t]} in {where}"

    def add_building(self, template: int, name: str | None = None, **vals) -> int:
        """Append one building, copying every column from `template` and then `vals`. Returns its id."""
        bid = self.n_b
        for k, arr in self.b.items():
            v = vals.get(k, arr[template])
            self.b[k] = np.append(arr, np.array([v], dtype=arr.dtype))
        self.n_b = len(self.b["type"])
        self.b_tree = cKDTree(np.column_stack([self.b["x"], self.b["y"]]))
        if name:
            self.b_names[bid] = name
        self._add_footprint(template, bid, vals.get("foot_w"), vals.get("foot_d"))
        return bid

    def _add_footprint(self, template: int, bid: int, fw=None, fd=None) -> None:
        """Keep a real map's footprint table in step: the new building gets a rectangle."""
        foot = getattr(self, "foot", None)
        if not foot or "poly_ptr" not in foot:
            return
        w = float(fw if fw is not None else min(14.0, float(foot["fw"][template])))
        d = float(fd if fd is not None else min(6.0, float(foot["fd"][template])))
        a = float(foot["fang"][template]) if "fang" in foot else 0.0
        vals = {"fw": w, "fd": d, "fang": a, "area": w * d, "src_inferred": True}
        for k, v in vals.items():
            if k in foot and len(foot[k]) == bid:
                foot[k] = np.append(foot[k], np.array([v], dtype=foot[k].dtype))
        x, y = float(self.b["x"][bid]), float(self.b["y"][bid])
        c, s = math.cos(a), math.sin(a)
        pts = [(x + u * c - v * s, y + u * s + v * c)
               for u, v in ((-w / 2, -d / 2), (w / 2, -d / 2), (w / 2, d / 2), (-w / 2, d / 2), (-w / 2, -d / 2))]
        foot["poly_xy"] = np.append(foot["poly_xy"], np.array(pts, np.float32).ravel())
        foot["poly_ptr"] = np.append(foot["poly_ptr"], np.int32(len(foot["poly_xy"]) // 2))

    def add_lake_refuge(self) -> int:
        """A lake with a marina but no island (Navarro's reservoirs): a houseboat anchored out on
        the water, a few hundred meters from the boat ramp, where the dead can't walk. -1 if no spot."""
        if "island_cabin" in self.pois or "marina" not in self.pois or not self.lake:
            return -1
        from scipy.ndimage import distance_transform_edt
        m = self.pois["marina"]
        mx, my = float(self.b["x"][m]), float(self.b["y"][m])
        shore = distance_transform_edt(self.water) * self.water_cell
        ys, xs = np.nonzero((shore >= 150) & (shore <= 600))
        if len(xs) == 0:
            return -1
        px, py = (xs + 0.5) * self.water_cell, (ys + 0.5) * self.water_cell
        d = np.hypot(px - mx, py - my)
        ok = (d > 300) & (d < 2500)
        if not ok.any():
            return -1
        k = int(np.flatnonzero(ok)[np.argmin(d[ok])])
        x, y = float(px[k]), float(py[k])
        lname = self.lake.get("name", "the lake")
        bid = self.add_building(m, name=f"a houseboat anchored out on {lname}", type=3, x=x, y=y, cap=8,
                                floors=1, food=float(30.0), water=float(20.0), fuel=0.0, boats=1, island=True,
                                lakeside=True, stove=True, dogs=0, generator=0)
        self.pois["island_cabin"] = bid
        self.lake.update(island_x=x, island_y=y)
        return bid

    # ------------------------------------------------------------ persistence
    def save(self, out_dir: Path, with_residences: bool = False) -> None:
        """Write world.npz + world.json. Runs save a copy for the viewer; a built map also
        keeps the household slots so runs can load it."""
        out_dir.mkdir(parents=True, exist_ok=True)
        extra = {f"foot_{k}": v for k, v in (getattr(self, "foot", None) or {}).items()}
        if getattr(self, "elev", None) is not None:
            # metres, the water grid's cells; kept as decimetres (int16) - a tenth of the size
            extra["elev_dm"] = np.round(np.asarray(self.elev, np.float64) * 10).astype(np.int16)
        if with_residences:
            extra["residences"] = np.asarray(self.residences, np.int32)
        np.savez_compressed(
            out_dir / "world.npz",
            water=self.water, node_x=self.node_x, node_y=self.node_y, e_u=self.e_u, e_v=self.e_v,
            e_len=self.e_len, e_class=self.e_class, e_lanes=self.e_lanes, e_speed=self.e_speed,
            e_bridge=self.e_bridge, deep=getattr(self, "deep", self.water), **{f"b_{k}": v for k, v in self.b.items()},
            **extra,
        )
        meta = {
            "name": self.name, "seat": self.seat, "width": self.width, "height": self.height,
            "water_cell": self.water_cell, "exits": self.exits, "towns": self.towns,
            "pois": self.pois, "b_names": {str(k): v for k, v in self.b_names.items()},
            "lake": self.lake, "river_name": self.river_name,
            "attribution": getattr(self, "attribution", ""), "evac_exit": self.evac_exit,
        }
        if getattr(self, "projection", None):
            meta["projection"] = self.projection
        (out_dir / "world.json").write_text(json.dumps(meta, indent=1), encoding="utf-8")

    def save_map(self, out_dir: Path) -> None:
        self.save(out_dir, with_residences=True)

    @classmethod
    def load(cls, map_dir: str | Path) -> "World":
        """Load a map built once by `zombiesim build-map`."""
        map_dir = Path(map_dir)
        meta = json.loads((map_dir / "world.json").read_text(encoding="utf-8"))
        z = np.load(map_dir / "world.npz")
        b = {k[2:]: z[k] for k in z.files if k.startswith("b_")}
        w = cls(
            name=meta["name"], seat=meta["seat"], width=meta["width"], height=meta["height"],
            water_cell=meta["water_cell"], water=z["water"], node_x=z["node_x"], node_y=z["node_y"],
            e_u=z["e_u"], e_v=z["e_v"], e_len=z["e_len"], e_class=z["e_class"], e_lanes=z["e_lanes"],
            e_speed=z["e_speed"], e_bridge=z["e_bridge"], exits=meta["exits"], b=b,
            b_names={int(k): v.replace(" (inferred)", "") for k, v in meta["b_names"].items()}, towns=meta["towns"],
            pois={k: int(v) for k, v in meta["pois"].items()}, lake=meta.get("lake", {}),
            river_name=meta.get("river_name", ""), evac_exit=int(meta.get("evac_exit", 1)),
        )
        w.deep = z["deep"]
        w.residences = z["residences"]
        w.foot = {k[5:]: z[k] for k in z.files if k.startswith("foot_")}
        w.attribution = meta.get("attribution", "")
        w.elev = (z["elev_dm"].astype(np.float32) / 10) if "elev_dm" in z.files else None
        w.projection = meta.get("projection")
        return w


class RoadIndex:
    """Find the nearest point on any road (the straight edges between road nodes)."""

    def __init__(self, node_x, node_y, e_u, e_v, e_len, step: float = 40.0):
        self.node_x, self.node_y, self.e_u, self.e_v = node_x, node_y, e_u, e_v
        # Points every `step` metres along each edge, all edges at once. The same numbers as
        # np.linspace(0, 1, k) per edge (index times 1 / (k - 1), the last set to 1) and the same
        # arithmetic in the same types, so the index is the one a loop over the edges builds.
        n_e = len(e_u)
        u, v = np.asarray(e_u, np.int64), np.asarray(e_v, np.int64)
        k = np.maximum(2, (np.asarray(e_len, np.float64) / step).astype(np.int64) + 1)
        es = np.repeat(np.arange(n_e, dtype=np.int32), k)
        start = np.cumsum(k) - k
        local = np.arange(len(es), dtype=np.int64) - np.repeat(start, k)
        t = local.astype(np.float64) * np.repeat(1.0 / (k - 1).astype(np.float64), k)
        t[start + k - 1] = 1.0
        ue, ve = np.repeat(u, k), np.repeat(v, k)
        nx, ny = np.asarray(node_x), np.asarray(node_y)
        xs = nx[ue] + (nx[ve] - nx[ue]) * t
        ys = ny[ue] + (ny[ve] - ny[ue]) * t
        self.tree = cKDTree(np.column_stack([xs, ys]))
        self.es = es

    def nearest(self, x: float, y: float):
        """(edge, px, py, t), t running 0..1 from e_u to e_v."""
        _, ks = self.tree.query((x, y), k=6)
        best = None
        for e in {int(self.es[k]) for k in np.atleast_1d(ks) if k < len(self.es)}:
            u, v = int(self.e_u[e]), int(self.e_v[e])
            ax, ay = float(self.node_x[u]), float(self.node_y[u])
            dx, dy = float(self.node_x[v]) - ax, float(self.node_y[v]) - ay
            L2 = dx * dx + dy * dy
            t = 0.0 if L2 <= 0 else min(1.0, max(0.0, ((x - ax) * dx + (y - ay) * dy) / L2))
            px, py = ax + dx * t, ay + dy * t
            d2 = (px - x) ** 2 + (py - y) ** 2
            if best is None or d2 < best[0]:
                best = (d2, e, px, py, t)
        return best[1:]


def routing_cache_size(value) -> int:
    """run.routing_cache_trees, checked: a whole number of trees, 0 or more."""
    if isinstance(value, (bool, np.bool_)) or not isinstance(value, (int, float, np.integer, np.floating)):
        raise ValueError(f"run.routing_cache_trees must be a whole number of trees, not {value!r}")
    if isinstance(value, (float, np.floating)) and (not math.isfinite(value) or value != int(value)):
        raise ValueError(f"run.routing_cache_trees must be a whole number of trees, not {value!r}")
    n = int(value)
    if n < 0:
        raise ValueError(f"run.routing_cache_trees can't be negative ({n})")
    return n


class Router:
    """Shortest paths on the road graph, cached per destination node.

    Runs Dijkstra *from* the destination over reversed edges, so one call
    answers "next hop toward dest" for every node. Blocked edges get a huge
    cost; the cache is invalidated whenever the blocked set changes.

    The cache holds up to max_cache trees (run.routing_cache_trees), least
    recently used first out; 0 keeps none. It only saves time: the answers
    are the same at any size.
    """

    BLOCKED_COST = 1e9

    def __init__(self, world: World, max_cache: int = 2500):
        self.w = world
        self.max_cache = routing_cache_size(max_cache)
        self.blocked = np.zeros(world.n_edges, dtype=bool)
        self.version = 0
        self._cache: OrderedDict = OrderedDict()
        self._build()

    def _build(self) -> None:
        w = self.w
        t_drive = w.e_len / w.e_speed
        t_drive = np.where(self.blocked, self.BLOCKED_COST, t_drive)
        n = w.n_nodes
        # reversed graph: edge v->u with the cost of u->v
        self.g_drive_rev = csr_matrix((t_drive, (w.e_v, w.e_u)), shape=(n, n))
        self.g_walk_rev = csr_matrix((w.e_len.astype(np.float64), (w.e_v, w.e_u)), shape=(n, n))

    # A checkpoint leaves the trees out: they are derived from the roads (and which are closed), and
    # rebuilt on demand. The live router keeps its cache through a save; a loaded one starts empty.
    def __getstate__(self) -> dict:
        state = dict(self.__dict__)
        state["_cache"] = None
        state.pop("g_drive_rev", None)                    # the road graphs: rebuilt from the roads and what is closed
        state.pop("g_walk_rev", None)
        return state

    def __setstate__(self, state: dict) -> None:
        self.__dict__.update(state)
        self._cache = OrderedDict()                       # a save from before this held its trees: let them go
        if "g_drive_rev" not in state:
            self._build()
        if "max_cache" not in state:
            self.max_cache = 2500
        if "version" not in state:
            self.version = 0

    def set_capacity(self, max_cache) -> None:
        """A new cache size; a smaller one lets the oldest trees go now."""
        self.max_cache = routing_cache_size(max_cache)
        while len(self._cache) > self.max_cache:
            self._cache.popitem(last=False)

    def set_blocked(self, edge: int, blocked: bool = True) -> None:
        if self.blocked[edge] != blocked:
            self.blocked[edge] = blocked
            self.version += 1
            self._cache.clear()
            self._build()

    def _tree(self, dest: int, drive: bool, src: int = -1):
        """Shortest-path tree into dest: (dist, pred). Walking trees search only as far as
        the trip from src needs (a search cut off at a distance is exact inside it) and
        search further when a later trip needs more; driving trees always cover the map."""
        key = (dest, drive)
        hit = self._cache.get(key)
        if hit is not None:
            self._cache.move_to_end(key)
            if len(hit) == 2:                  # cached before searches were cut short
                hit = (*hit, np.inf)
            dist, pred, reach = hit
            if src < 0 or reach == np.inf or np.isfinite(dist[src]):
                return dist, pred
        if drive or src < 0:
            reach = np.inf
        else:
            w = self.w
            crow = math.hypot(float(w.node_x[src] - w.node_x[dest]), float(w.node_y[src] - w.node_y[dest]))
            reach = max(3000.0, 3.0 * crow)
            if hit is not None:
                reach = np.inf if hit[2] >= reach else reach     # a second miss: the whole map
        g = self.g_drive_rev if drive else self.g_walk_rev
        dist, pred = dijkstra(g, directed=True, indices=dest, return_predecessors=True, limit=reach)
        dist, pred = dist.astype(np.float32), pred.astype(np.int32)
        if reach < np.inf and not np.isfinite(dist[src]):
            # farther by road than the search went: the whole map after all
            reach = np.inf
            dist, pred = dijkstra(g, directed=True, indices=dest, return_predecessors=True)
            dist, pred = dist.astype(np.float32), pred.astype(np.int32)
        if self.max_cache > 0:
            self._cache[key] = (dist, pred, reach)
            while len(self._cache) > self.max_cache:
                self._cache.popitem(last=False)
        return dist, pred

    def path(self, src: int, dest: int, drive: bool = True, max_nodes: int = 4000) -> list[int] | None:
        """Node list from src to dest (inclusive), or None if unreachable."""
        if src == dest:
            return [src]
        dist, pred = self._tree(dest, drive, src)
        if not np.isfinite(dist[src]) or dist[src] >= self.BLOCKED_COST:
            return None
        out = [src]
        cur = src
        while cur != dest and len(out) < max_nodes:
            cur = int(pred[cur])
            if cur < 0:
                return None
            out.append(cur)
        return out if cur == dest else None

    def distance(self, src: int, dest: int, drive: bool = True) -> float:
        dist, _ = self._tree(dest, drive, src)
        return float(dist[src])
