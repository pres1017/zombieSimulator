"""A county's map: water, roads, buildings, towns, and the two files it is kept in.

`world.npz` holds the arrays and `world.json` the rest. The engine reads both (rust/sim-core/src/geo/),
so what is written here is a format, not only a cache.
"""
from __future__ import annotations

import json
import math
from dataclasses import dataclass, field
from pathlib import Path

import numpy as np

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

    # ------------------------------------------------------------ names of places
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

    # ------------------------------------------------------------ persistence
    def save_map(self, out_dir: Path) -> None:
        """Write world.npz + world.json, with the household slots a run fills."""
        out_dir.mkdir(parents=True, exist_ok=True)
        extra = {f"foot_{k}": v for k, v in (getattr(self, "foot", None) or {}).items()}
        if getattr(self, "elev", None) is not None:
            # metres, the water grid's cells; kept as decimetres (int16) - a tenth of the size
            extra["elev_dm"] = np.round(np.asarray(self.elev, np.float64) * 10).astype(np.int16)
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

    @classmethod
    def load(cls, map_dir: str | Path) -> "World":
        """A map built or cut before."""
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
