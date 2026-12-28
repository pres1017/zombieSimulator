"""The start of a run, stage by stage, for comparing the Rust engine with Python (Phase 3, B3a).

    OPENBLAS_NUM_THREADS=1 python tools/phase3/export_stage.py export --scenario small -o /tmp/small.stage.zsfx
    OPENBLAS_NUM_THREADS=1 python tools/phase3/export_stage.py export --config configs/small.yaml --set run.seed=7 -o X
    python tools/phase3/export_stage.py compare A.zsfx B.zsfx        # names the first difference; exit 1 if any

Sim.__init__ begins with three steps that need nothing else of the Sim, and this file records the
state after each, in the order the constructor runs them:

1. **config**: defaults.yaml, the config file and the --set overrides, merged (header `config_before`,
   canonical JSON as in tickzero snapshots);
2. **strain**: strain.draw([seed, 99]) and the values it writes into the config (`config_after`,
   `strain`);
3. **world**: World.load(map) then add_lake_refuge() for a map county, or worldgen.generate with
   [world_seed, 11] for a synthetic one (every stored `sim.world.*` field of state_inventory.tsv,
   encoded exactly as a tickzero snapshot encodes it), plus what is derived from it:
   `derived.*` = the World's rebuilt indexes (edge_of, out_edges_sorted, out_ptr), the water
   distance grid and `b_near_water` that Sim.__init__ computes, and the answers of the spatial
   indexes (node_tree, b_tree, the nearest-road index) to a fixed script of queries shaped like
   the engine's own calls.

`zsim init` writes the same file from the Rust engine; `compare` checks them column by column.
Provenance (who wrote the file, when, how long each stage took) is never compared.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import platform
import sys
import time
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
import export_state as es  # noqa: E402
import tickzero as tz  # noqa: E402
import zsfx  # noqa: E402

SCHEMA, VERSION = "b3-stage", 1
GRID = 48                       # query grid: GRID x GRID cell centres over the county
BALL_R = (300.0, 1500.0)        # query_ball_point radii (ai/sim/scout use 100s of metres to 1.5 km)


def rng_words(g) -> list[int]:
    s = g.bit_generator.state
    st, inc = s["state"]["state"], s["state"]["inc"]
    return [st >> 64, st & (2**64 - 1), inc >> 64, inc & (2**64 - 1), int(s["has_uint32"]), int(s["uinteger"])]


def world_fields(fields):
    return [f for f in fields if f.kind == "stored" and f.path.startswith("sim.world.")]


def query_points(w) -> dict:
    """The fixed query script: a grid of cell centres, every building, every road node (as float64)."""
    gx = (np.arange(GRID) + 0.5) * (float(w.width) / GRID)
    gy = (np.arange(GRID) + 0.5) * (float(w.height) / GRID)
    grid = np.array([(x, y) for y in gy for x in gx], np.float64)
    bxy = np.column_stack([w.b["x"], w.b["y"]]).astype(np.float64)
    nxy = np.column_stack([w.node_x, w.node_y]).astype(np.float64)
    return {"grid": grid, "b": bxy, "node": nxy}


def index_answers(w) -> dict:
    """What the spatial indexes answer, shaped like the engine's calls (world.py, sim.py, traffic.py,
    zombies.py, scout.py, supplies.py): k nearest, k nearest within a bound, and the ball queries,
    single-point (unsorted, the tree's own order) and many-point (sorted)."""
    q = query_points(w)
    out = {}
    d, i = w.node_tree.query(np.vstack([q["grid"], q["b"]]))                        # nearest_node, worldgen
    out["node_k1_d"], out["node_k1_i"] = d, i.astype(np.int64)
    d, i = w.node_tree.query(q["grid"], k=60, distance_upper_bound=3000)            # traffic.py:409
    out["node_k60_d"], out["node_k60_i"] = d, i.astype(np.int64)
    d, i = w.b_tree.query(np.vstack([q["grid"], q["node"]]), k=8)                    # sim.py:1294
    out["b_k8_d"], out["b_k8_i"] = d, i.astype(np.int64)
    d, i = w.b_tree.query(q["node"], k=1, distance_upper_bound=60.0)                 # zombies.py:415
    out["b_k1ub_d"], out["b_k1ub_i"] = d, i.astype(np.int64)
    for r in BALL_R:                                                                 # ai, sim, scout: one point
        lists = [w.b_tree.query_ball_point((float(x), float(y)), r) for x, y in q["grid"]]
        out[f"b_ball{int(r)}_o"] = np.cumsum([0] + [len(v) for v in lists]).astype(np.int64)
        out[f"b_ball{int(r)}_i"] = np.asarray([k for v in lists for k in v], np.int64)
    lists = w.b_tree.query_ball_point(q["b"][::7], 120.0)                            # supplies.py:249: many points
    out["b_ballmany_o"] = np.cumsum([0] + [len(v) for v in lists]).astype(np.int64)
    out["b_ballmany_i"] = np.asarray([k for v in lists for k in v], np.int64)
    road = [w.nearest_road_point(float(x), float(y)) for x, y in q["grid"]]          # RoadIndex
    out["road_xy"] = np.asarray([[p[0], p[1]] for p in road], np.float64)
    out["road_rest"] = np.asarray([list(p[2:]) for p in road], np.float64)
    return out


def derived(w) -> dict:
    from scipy.ndimage import distance_transform_edt
    out = {}
    keys = list(w.edge_of.keys())
    out["edge_of_u"] = np.asarray([k[0] for k in keys], np.int64)
    out["edge_of_v"] = np.asarray([k[1] for k in keys], np.int64)
    out["edge_of_e"] = np.asarray(list(w.edge_of.values()), np.int64)
    out["out_edges_sorted"] = np.asarray(w.out_edges_sorted, np.int64)
    out["out_ptr"] = np.asarray(w.out_ptr, np.int64)
    # as Sim.__init__ computes them (sim.py, "within a bucket-carry of the creek, a pond or the lake")
    dist = distance_transform_edt(~w.water) * w.water_cell
    bx = np.clip((w.b["x"] / w.water_cell).astype(int), 0, w.nx - 1)
    by = np.clip((w.b["y"] / w.water_cell).astype(int), 0, w.ny - 1)
    out["water_dist"] = np.asarray(dist, np.float64)
    out["b_near_water"] = np.asarray(dist[by, bx] <= 300.0, np.uint8)
    out.update({f"index.{k}": v for k, v in index_answers(w).items()})
    return out


def config_stages(config: str | None, overrides: list[str], engine=None) -> dict:
    """The configuration and strain stages alone, as `zsim init --config-only` prints them."""
    tz.use_engine(engine)
    from zombiesim import strain as strain_mod
    from zombiesim.config import load_config
    cfg = load_config(config, list(overrides))
    before = tz.cfg_to_json(cfg)
    seed = int(cfg.run.seed)
    strain = strain_mod.draw(cfg, seed)
    return {"seed": seed, "config_before": before, "config_after": tz.cfg_to_json(cfg),
            "strain": json.dumps(strain, separators=(",", ":")) if strain is not None else None}


def run_stages(config: str, overrides: list[str], engine=None, with_derived: bool = True) -> tuple[dict, dict]:
    """(header, arrays) for the three stages, run as Sim.__init__ runs them."""
    prov = tz.use_engine(engine)
    from zombiesim import strain as strain_mod
    from zombiesim.config import load_config
    from zombiesim.world import World
    from zombiesim.worldgen import generate
    root = Path(prov["engine_module"]).parents[1]
    times = {}
    with es._cwd(root):
        t = time.perf_counter()
        cfg = load_config(config, list(overrides))
        times["config_s"] = time.perf_counter() - t
        before = tz.cfg_to_json(cfg)
        seed = int(cfg.run.seed)
        t = time.perf_counter()
        strain = strain_mod.draw(cfg, seed)
        times["strain_s"] = time.perf_counter() - t
        after = tz.cfg_to_json(cfg)
        head = {"schema": SCHEMA, "version": VERSION, "seed": seed, "config_before": before, "config_after": after,
                "strain": json.dumps(strain, separators=(",", ":")) if strain is not None else None}
        t = time.perf_counter()
        if cfg.county.get("source") == "map":
            w = World.load(cfg.county.map)
            refuge = w.add_lake_refuge() if cfg.county.get("lake_refuge", True) else None
            head.update(world_source="map", lake_refuge=refuge, worldgen_rng=None)
            d = (root / cfg.county.map).resolve()
            head["map_sha256"] = {p.name: hashlib.sha256(p.read_bytes()).hexdigest()
                                  for p in sorted(d.iterdir()) if p.is_file()}
        else:
            world_seed = int(cfg.county.get("world_seed", 1))
            g = np.random.default_rng([world_seed, 11])
            w = generate(cfg, g)
            head.update(world_source="synthetic", lake_refuge=None, worldgen_rng=rng_words(g), map_sha256={})
        times["world_s"] = time.perf_counter() - t
    fields = tz.load_inventory()
    arrays, present = {}, []
    for f in world_fields(fields):
        name = f.path[len("sim.world."):]
        if not hasattr(w, name):
            continue
        tz.encode([getattr(w, name)], f.t, f.path, arrays)
        present.append(f.path)
    t = time.perf_counter()
    for k, v in (derived(w) if with_derived else {}).items():
        arrays[f"derived.{k}"] = np.ascontiguousarray(v).reshape(-1)     # stage columns are flat
    times["derived_s"] = time.perf_counter() - t
    head["fields"] = present
    head["schema_hash"] = tz.schema_hash(fields)
    head["provenance"] = {"writer": "python", "config_path": config, "overrides": list(overrides),
                          "engine_sha": prov["engine_sha"], "engine_dirty": prov["engine_dirty"],
                          "tooling_sha": tz.git_sha(tz.ROOT), "python": platform.python_version(),
                          "numpy": np.__version__, "machine": platform.machine(),
                          "times_s": {k: round(v, 4) for k, v in times.items()}}
    return head, arrays


# ============================================================================ compare

def _field_of(name: str, fields: list[str]) -> str:
    best = ""
    for f in fields:
        if (name == f or name.startswith(f + "#") or name.startswith(f + ".") or name.startswith(f + "[")
                or name.startswith(f + "<") or name.startswith(f + "{") or name.startswith(f + "?")
                or name.startswith(f + "|")) and len(f) > len(best):
            best = f
    return best or name


# How often a wound infects, and how many are bitten when it begins, are the Rust engine's own rules: its own
# defaults, and no strain moves them. So is the share of runners: it is what it says, where Python's
# weighs less for most bodies.
OWN = ("bite_infect_prob", "scratch_infect_prob", "scratch_carries", "first_cases")
OWN_KINDS = ("runner", "runner_usual")


def shared(text):
    """A configuration or a strain's record, as JSON text, without what is the Rust engine's own."""
    try:
        d = json.loads(text)
    except (TypeError, ValueError):
        return text
    for part in (d.get("infection"), d.get("values")):
        for k in OWN:
            if isinstance(part, dict):
                part.pop(k, None)
                part.pop(f"infection.{k}", None)
        for k in OWN_KINDS:
            if isinstance(part, dict):
                part.pop(f"specials.{k}", None)
    for k in OWN_KINDS:
        if isinstance(d.get("specials"), dict):
            d["specials"].pop(k, None)
    return json.dumps(d, separators=(",", ":"))


def compare(a: Path, b: Path) -> list[str]:
    """Every difference, first one first: header values, then the columns in sorted name order
    (dtype, shape, then the first differing element with its value on both sides)."""
    ha, aa = zsfx.read(a)
    hb, ab = zsfx.read(b)
    out = []
    for k in ("schema", "version", "schema_hash", "seed", "config_before", "config_after", "strain",
              "world_source", "lake_refuge", "worldgen_rng", "map_sha256", "fields"):
        x, y = ha.get(k), hb.get(k)
        if k in ("config_before", "config_after", "strain"):
            x, y = shared(x), shared(y)
        if x != y:
            out.append(f"header {k}: {_short(x)} vs {_short(y)}" + _json_diff(x, y))
    for name in sorted(set(aa) | set(ab)):
        if name not in aa or name not in ab:
            out.append(f"{name}: only in {'first' if name in aa else 'second'} file")
            continue
        x, y = aa[name], ab[name]
        if x.dtype != y.dtype or x.shape != y.shape:
            out.append(f"{name}: {x.dtype}{list(x.shape)} vs {y.dtype}{list(y.shape)}")
            continue
        if x.size == 0:
            continue
        xb = np.ascontiguousarray(x).reshape(-1).view(np.uint8).reshape(x.size, -1)
        yb = np.ascontiguousarray(y).reshape(-1).view(np.uint8).reshape(y.size, -1)
        bad = np.nonzero((xb != yb).any(axis=1))[0]
        if len(bad):
            k = int(bad[0])
            idx = np.unravel_index(k, x.shape) if x.ndim > 1 else (k,)
            out.append(f"{name}{list(map(int, idx))} (field {_field_of(name, ha.get('fields', []))}): "
                       f"{x.reshape(-1)[k]!r} vs {y.reshape(-1)[k]!r}; {len(bad)} element(s) differ")
    return out


def _short(v, n=120):
    s = json.dumps(v) if not isinstance(v, str) else v
    return s if len(s) <= n else s[:n] + "..."


def _json_diff(a, b) -> str:
    """For the config texts: the first dotted key whose value differs."""
    try:
        ja, jb = json.loads(a), json.loads(b)
    except (TypeError, ValueError):
        return ""

    def walk(x, y, path):
        if isinstance(x, dict) and isinstance(y, dict):
            if list(x) != list(y):
                return f"{path or '.'}: keys {list(x)} vs {list(y)}"
            for k in x:
                r = walk(x[k], y[k], f"{path}.{k}" if path else k)
                if r:
                    return r
            return None
        if isinstance(x, list) and isinstance(y, list):
            if len(x) != len(y):
                return f"{path}: length {len(x)} vs {len(y)}"
            for i, (p, q) in enumerate(zip(x, y)):
                r = walk(p, q, f"{path}[{i}]")
                if r:
                    return r
            return None
        if x != y or type(x) is not type(y):
            return f"{path}: {x!r} vs {y!r}"
        return None
    r = walk(ja, jb, "")
    return f" (first: {r})" if r else ""


def main(argv=None) -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="cmd", required=True)
    e = sub.add_parser("export")
    e.add_argument("--scenario", choices=sorted(es.SCENARIOS))
    e.add_argument("--config")
    e.add_argument("--set", action="append", default=[])
    e.add_argument("--engine")
    e.add_argument("-o", "--out", required=True)
    e.add_argument("--no-derived", action="store_true", help="the world alone, without derived.* columns")
    c = sub.add_parser("compare")
    c.add_argument("a")
    c.add_argument("b")
    c.add_argument("--all", action="store_true", help="list every difference, not just the first")
    a = ap.parse_args(argv)
    if a.cmd == "export":
        if a.scenario:
            config, base = es.SCENARIOS[a.scenario]
            overrides = list(base) + a.set
        else:
            config, overrides = a.config, a.set
        head, arrays = run_stages(config, overrides, a.engine, with_derived=not a.no_derived)
        zsfx.write(a.out, head, arrays, bool_as_u1=False)    # bools as |b1, as tickzero and zsim write them
        n = sum(v.nbytes for v in arrays.values())
        print(f"{a.out}: {len(arrays)} columns, {n / 1e6:.1f} MB, world {head['world_source']}, "
              f"times {head['provenance']['times_s']}")
        return 0
    diffs = compare(Path(a.a), Path(a.b))
    if not diffs:
        print(f"MATCH {a.a} {a.b}")
        return 0
    for d in diffs if a.all else diffs[:1]:
        print(f"DIFFERS {d}")
    if not a.all and len(diffs) > 1:
        print(f"  ({len(diffs) - 1} more; --all lists them)")
    return 1


if __name__ == "__main__":
    os.environ.setdefault("OPENBLAS_NUM_THREADS", "1")
    sys.exit(main())
