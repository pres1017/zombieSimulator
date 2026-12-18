"""Phase 3 C2: the sound, light and moan fields in Rust against the Python reference.

    OPENBLAS_NUM_THREADS=1 python tools/phase3/c2_scenarios.py --out /tmp/c2 [--map small|east|navarro]
        [--only dogs,moans] [--seed N] [--json report.json]

Each scenario runs the world and field stages (`--through fields`) in both engines from one patched
input (tools/phase3/c1_scenarios.py does the plumbing). The results must be the same state, field
for field and event for event, with one explained exception: a field's `level` may differ by at
most one float32 ulp in a cell, because numpy's float32 power (its SIMD loop) does not always round
`(1 - d/r) ** falloff` the way the correctly rounded float64 power does (Rust uses the latter). The
check then requires the same lit cells and the same winning source (x, y, building, kind) in every
cell, so a listener would follow the same sound. Exit 0 when every scenario passes.
"""
from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

import numpy as np

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools" / "phase3"))
import c1_scenarios as c1  # noqa: E402
import export_state as ex  # noqa: E402

FIELDS = ("sound", "light", "moan")
LEVELS = {f"sim.{f}.level" for f in FIELDS}


def crowds() -> dict:
    """Three crowds of the dead outdoors, fresh (fed_t = 0): 40 around (2250, 2250) in one 500 m
    block, 25 in the map's corner, 30 straddling the block edge at x = 5000."""
    rng = np.random.default_rng(7)
    pts = [(2250 + rng.uniform(-200, 200, 40), 2250 + rng.uniform(-200, 200, 40)),
           (rng.uniform(1, 60, 25), rng.uniform(1, 60, 25)),
           (5000 + rng.uniform(-120, 120, 30), 3200 + rng.uniform(-120, 120, 30))]
    x = np.concatenate([p[0] for p in pts]).round(1).tolist()
    y = np.concatenate([p[1] for p in pts]).round(1).tolist()
    n = len(x)
    return {"sim.Z.n": n, "sim.Z.alive": [True] * n, "sim.Z.x": x, "sim.Z.y": y, "sim.Z.b": [-1] * n,
            "sim.Z.state": [0] * n, "sim.Z.fed_t": [0] * n}


COLLAPSE = ["outside.mode=collapse"]
DARK_TOWN = {"sim.power_fail_tick": 0, "sim.water_fail_tick": 100000}

# name: (sets, patch, ticks, expectations) as in c1_scenarios, plus report checks below
SCENARIOS: dict[str, tuple[list[str], dict, int, list]] = {
    # Friday 20:00 to midnight: talking and house lights, nothing else
    "default": ([], {}, 48, [("generator_dry", None), ("dog_warning", None)]),
    # by day the light field is cleared and built empty
    "day": (["run.start_hour=10"], {}, 48, []),
    # dusk (19:00 at tick 6) and dawn (06:30 at tick 6)
    "dusk": (["run.start_hour=18.5"], {}, 12, []),
    "dawn": (["run.start_hour=6"], {}, 12, []),
    "step10": (["run.tick_minutes=10"], {}, 48, []),
    # everyone asleep: no talking, no house lights
    "silence": ([], {"sim.H.asleep": True}, 24, []),
    # the grid down from tick 0: the buildings' generators start, the plant's too; low fuel runs
    # some dry in the first tick
    "generators": (COLLAPSE, {**DARK_TOWN, "sim.world.b.gen_fuel": 0.05}, 24, [("generator_dry", "any")]),
    "generators_full": (COLLAPSE, DARK_TOWN, 48, []),
    # crowds of the dead outdoors: moans every third tick, one at the map's corner, one straddling
    # a block edge
    "moans": ([], crowds(), 12, []),
    # the dead near every dog: barking, and the first bark warns the people inside
    "dogs": ([], {"sim.z_cnt3": 1}, 6, [("dog_warning", "any"), ("aware", "any")]),
    # everything at once on one dark night: generators, floodlights, dogs, talking, moans
    "overlap": (COLLAPSE, {**DARK_TOWN, "sim.z_cnt3": 1, **crowds()}, 12, [("dog_warning", "any")]),
}


def light_lit(rep: dict) -> dict[int, int]:
    """Lit light cells after each fields stage that changed them: {tick: cells}."""
    out = {}
    for r in rep.get("reports", []):
        if r["stage"] == "fields":
            for c in r["changes"]:
                if c.startswith("light: "):
                    out[r["tick"]] = int(c.split("-> ")[1].split(" ")[0])
    return out


def checks(name: str, rep: dict, rs: Path | None = None) -> list[str]:
    """Scenario-specific checks on the Rust reports (in addition to matching Python)."""
    lit = light_lit(rep)
    bad = []
    if name == "day" and any(lit.values()):
        bad.append(f"day: light cells lit {lit}")
    if name == "dusk" and not (all(v == 0 for t, v in lit.items() if t < 6) and lit.get(6, 0) > 0):
        bad.append(f"dusk: expected dark before tick 6 and lit at 6, got {lit}")
    if name == "dawn" and lit.get(6, -1) != 0:
        bad.append(f"dawn: expected the light field cleared at tick 6, got {lit}")
    if name == "silence" and rs is not None:
        # with everyone asleep nobody talks and no house is lit; what can still be heard is a
        # generator (on Navarro four unpowered rural homes run theirs all night as people sleep)
        _, s = ex.restore(str(rs))
        lit = s.sound.level > 0
        if (s.sound.kind[lit] != s.SND["generator"]).any():
            bad.append("silence: a sound other than a generator")
        if (s.light.level > 0).any():
            bad.append("silence: a light")
    if name == "moans":
        ticks = sorted(r["tick"] for r in rep.get("reports", []) if any(c.startswith("moan: ") for c in r["changes"]))
        if not ticks or ticks[0] != 0 or any(t % 3 for t in ticks):
            bad.append(f"moans: the moan field changed at {ticks} (every third tick from 0 expected)")
    return bad


def field_check(py: Path, rs: Path) -> dict:
    """Compare two results; the only difference allowed is the explained float32-power ulp in
    field levels, with the same lit cells and the same winners."""
    import compare_state as cs
    res = cs.compare(str(py), str(rs))
    paths = {d["path"] for d in res["field_diffs"]}
    out = {"identical": res["identical"], "other_diffs": sorted(paths - LEVELS), "header_diffs": res["header_diffs"],
           "levels": {}}
    if paths & LEVELS:
        _, a = ex.restore(str(py))
        _, b = ex.restore(str(rs))
        for f in FIELDS:
            x, y = getattr(a, f), getattr(b, f)
            ulp = np.abs(x.level.view(np.int32).astype(np.int64) - y.level.view(np.int32).astype(np.int64))
            out["levels"][f] = {
                "cells_differ": int((ulp > 0).sum()), "max_ulp": int(ulp.max()) if len(ulp) else 0,
                "lit_same": bool(((x.level > 0) == (y.level > 0)).all()),
                "winners_same": bool((x.sx == y.sx).all() and (x.sy == y.sy).all() and (x.sb == y.sb).all()
                                     and (x.kind == y.kind).all()),
            }
    out["ok"] = (not out["other_diffs"] and not out["header_diffs"]
                 and all(v["max_ulp"] <= 1 and v["lit_same"] and v["winners_same"] for v in out["levels"].values()))
    return out


def run(name: str, zsim: str, out: Path, map_: str, seed: int | None) -> dict:
    x = c1.run(name, zsim, out, map_, seed, SCENARIOS, "fields")
    pre = f"{map_}-{name}"
    fc = field_check(out / f"{pre}-py.zsfx", out / f"{pre}-rs.zsfx")
    rep = json.loads((out / f"{pre}-reports.json").read_text())
    x["fields"] = fc
    x["misses"] += checks(name, rep, out / f"{pre}-rs.zsfx")
    x["ok"] = fc["ok"] and x["events_same"] and not x["misses"]
    return x


def main(argv=None) -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--zsim", default=str(ROOT / "rust/target/release/zsim"))
    ap.add_argument("--out", required=True)
    ap.add_argument("--only", default="")
    ap.add_argument("--map", default="small", choices=sorted(c1.MAPS))
    ap.add_argument("--seed", type=int)
    ap.add_argument("--json")
    a = ap.parse_args(argv)
    out = Path(a.out).resolve()
    out.mkdir(parents=True, exist_ok=True)
    names = [x for x in a.only.split(",") if x] or list(SCENARIOS)
    res, ok = [], True
    for n in names:
        x = run(n, a.zsim, out, a.map, a.seed)
        ok &= x["ok"]
        lv = {f: (v["cells_differ"], v["max_ulp"]) for f, v in x["fields"]["levels"].items() if v["cells_differ"]}
        print(f"{'ok  ' if x['ok'] else 'FAIL'} {n:15s} ticks {x['ticks']:3d}  events {x['events_rs']:3d}  "
              f"{'identical' if x['identical'] else 'same but levels ' + str(lv) if x['fields']['ok'] else 'DIFFERENT ' + str(x['fields'])}"
              f"  {{{', '.join(f'{k}: {len(v)}' for k, v in x['kinds'].items())}}}  {'; '.join(x['misses'])}", flush=True)
        res.append(x)
    if a.json:
        Path(a.json).write_text(json.dumps(res, indent=1))
    return 0 if ok else 1


if __name__ == "__main__":
    raise SystemExit(main())
