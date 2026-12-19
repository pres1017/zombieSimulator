"""Phase 3 C3: the undead stage's cost, sparse and crowded, at several numbers of the dead.

    OPENBLAS_NUM_THREADS=1 python tools/phase3/c3_perf.py --out /tmp/c3perf [--map small|east|navarro]
        [--counts 1000,8000,max] [--ticks 72] [--json perf.json]

For each count: the dead placed at tick 0 (sparse: uniform over the map; crowded: within 1.5 km
of an occupied house in town), then `zsim step --through undead` for the ticks. Reports each
stage's milliseconds per tick, the process's peak RSS (the CLI reads and writes the whole state:
that dominates), and the replay commands. Exit 0.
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
import c3_scenarios as c3  # noqa: E402
import export_state as ex  # noqa: E402


def layout(s, kind: str, n: int) -> dict:
    if kind == "sparse":
        g = np.random.default_rng(21)
        return c3.zpatch([{"x": list(np.round(g.uniform(10, s.world.width - 10, n), 1)),
                           "y": list(np.round(g.uniform(10, s.world.height - 10, n), 1))}])
    cx, cy = c3.bxy(s, c3.occupied(s, 5))
    x, y = c3.around(cx, cy, n, 1500, 22)
    return c3.zpatch([{"x": x, "y": y}])


def main(argv=None) -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--zsim", default=str(ROOT / "rust/target/release/zsim"))
    ap.add_argument("--out", required=True)
    ap.add_argument("--map", default="small", choices=sorted(c1.MAPS))
    ap.add_argument("--counts", default="1000,8000,max")
    ap.add_argument("--ticks", type=int, default=72)
    ap.add_argument("--json")
    ap.add_argument("--through", default="undead", help="last stage (C4a: perceive)")
    ap.add_argument("--alert", action="store_true", help="the alert out at tick 0 (word spreading: the busy case)")
    a = ap.parse_args(argv)
    out = Path(a.out).resolve()
    out.mkdir(parents=True, exist_ok=True)
    start = out / f"{a.map}-start.zsfx"
    c1.sh([a.zsim, "start", "--config", c1.MAPS[a.map], "-o", str(start)])
    _, s = ex.restore(str(start))
    res = []
    for c in a.counts.split(","):
        n = s.Z.cap - 16 if c == "max" else min(int(c), s.Z.cap - 16)
        for kind in ("sparse", "crowded"):
            pre = out / f"{a.map}-{kind}-{n}"
            pv = layout(s, kind, n)
            if a.alert:
                pv["sim.alert_tick"] = 0
            (pre.with_suffix(".patch.json")).write_text(json.dumps(pv))
            c1.sh([sys.executable, "tools/phase3/c1_python.py", str(start), "--ticks", "0", "--patch",
                   "@" + str(pre.with_suffix(".patch.json")), "-o", str(pre.with_suffix(".in.zsfx"))])
            r = json.loads(c1.sh([a.zsim, "step", str(pre.with_suffix(".in.zsfx")), "--ticks", str(a.ticks),
                                  "--through", a.through, "--quiet", "-o", str(pre.with_suffix(".out.zsfx"))]))
            ms = {k: round(v * 1000 / a.ticks, 2) for k, v in r["stage_s"].items()}
            x = {"map": a.map, "layout": kind, "alert": a.alert, "dead": n, "ticks": a.ticks, "ms_per_tick": ms,
                 "peak_rss_mib": round(r["run"]["peak_rss_mib"], 1), "read_s": round(r["run"]["read_s"], 2),
                 "encode_s": round(r["run"]["encode_s"], 2), "sha256": r["sha256"],
                 "events": len(r["events"]),
                 # C4b: the one tick the refuges are named, apart from the ordinary ticks
                 "refuge_naming": r.get("refuge_naming"),
                 "refuge_ms_per_ordinary_tick": round((r["stage_s"].get("refuge", 0.0) * 1000
                                                       - (r.get("refuge_naming") or {}).get("ms", 0.0)) / a.ticks, 3),
                 "replay": f"zsim start --config {c1.MAPS[a.map]} -o START.zsfx && python tools/phase3/c1_python.py "
                           f"START.zsfx --ticks 0 --patch @{pre.name}.patch.json -o IN.zsfx && zsim step IN.zsfx "
                           f"--ticks {a.ticks} --through {a.through} -o OUT.zsfx"}
            print(f"{a.map:8s} {kind:8s} {n:6d} dead  " + "  ".join(f"{k} {v:6.2f}" for k, v in ms.items())
                  + f" ms/tick  rss {x['peak_rss_mib']:6.1f} MiB  events {x['events']}"
                  + (f"  naming {x['refuge_naming']['ms']:.1f} ms ({x['refuge_naming']['candidates']} sites,"
                     f" {x['refuge_naming']['people_checked']} checks)" if x["refuge_naming"] else ""), flush=True)
            res.append(x)
            pre.with_suffix(".in.zsfx").unlink(missing_ok=True)
            pre.with_suffix(".out.zsfx").unlink(missing_ok=True)
    start.unlink(missing_ok=True)
    if a.json:
        Path(a.json).write_text(json.dumps(res, indent=1))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
