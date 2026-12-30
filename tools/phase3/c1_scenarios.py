"""Phase 3 C1: the world stage (clock and world updates) in Rust against the Python reference.

    OPENBLAS_NUM_THREADS=1 python tools/phase3/c1_scenarios.py --zsim rust/target/release/zsim \
        --out /tmp/c1 [--only alert,storm] [--map small|east|navarro] [--json report.json]

For each scenario: `zsim start` builds the tick-zero snapshot (with the scenario's `--set`
overrides), `c1_python.py --ticks 0` applies its state patches (the controlled input both engines
read), then the Python engine (`c1_python.py`) and the Rust engine (`zsim step`) each run the
world stage for the scenario's ticks. The two results must be the same state field for field
(`compare_state.py`, events included), and each scenario's expectations (which events, at which
tick) must hold. Exit 0 when every scenario matches and meets them.
"""
from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
MAPS = {"small": "configs/small.yaml", "east": "configs/navarro_east.yaml", "navarro": "configs/navarro.yaml"}

# an alert that comes quickly: patient zero alone is enough, the authorities take half an hour
FAST_ALERT = ["time.broadcast_after_infected=1", "time.alert_delay_hours=0.5"]

# name: (sets, patch, ticks, expectations); an expectation is (event kind, [ticks]) or
# (event kind, None) for "never"
SCENARIOS: dict[str, tuple[list[str], dict, int, list]] = {
    # Friday 20:00 to midnight at five minutes: nothing is due yet
    "default": ([], {}, 48, [("reports", None), ("alert", None), ("storm", None), ("power_out", None)]),
    # a non-default step: ten-minute ticks to Saturday 04:00 (hourly work every 6 ticks)
    "step10": (["run.tick_minutes=10"] + FAST_ALERT, {}, 48,
               [("reports", [0]), ("alert", [3]), ("roadblocks", [3]), ("cordon", [3 + 36])]),
    # the same alert at five minutes: delay int(0.5*60/5) = 6 ticks; the cordon 6 h later
    # (int(6*60/5) = 72 ticks), lifted int(0.05*288) = 14 ticks after that
    "alert": (FAST_ALERT + ["traffic.cordon_days=0.05"], {}, 96,
              [("reports", [0]), ("alert", [6]), ("roadblocks", [6]), ("outside", [12]),
               ("cordon", [78]), ("cordon_lifted", [92])]),
    # a short cordon: lifted int(0.05*288) = 14 ticks after it starts
    "cordon_short": (FAST_ALERT + ["traffic.cordon_delay_hours=1", "traffic.cordon_days=0.05"], {}, 48,
                     [("alert", [6]), ("cordon", [18]), ("cordon_lifted", [32])]),
    # disabled events: no cordon, and no outbreak at all
    "no_cordon": (FAST_ALERT + ["traffic.cordon=false"], {}, 48,
                  [("alert", [6]), ("cordon", None), ("cordon_lifted", None)]),
    "no_outbreak": (["run.outbreak=false"] + FAST_ALERT, {}, 48, [("reports", None), ("alert", None)]),
    # a forced storm at tick 12 (an hourly tick)
    "storm": ([], {"sim.util.next_storm": 12}, 48, [("storm", [12])]),
    # a storm after the alert: faults on feeders with 20+ buildings are news, crews repair them
    # 4-18 hours later (feeders with zombies on them wait)
    "storm_alert": (FAST_ALERT, {"sim.util.next_storm": 12}, 288,
                    [("storm", [12]), ("power_fault", "any"), ("power_restored", "any")]),
    # the water plant after the alert (hourly work: the first hour after it is tick 12): low diesel
    # and the last tanker long ago bring an escorted tanker at once; with its operators gone the
    # state sends its own
    "plant_staff": (FAST_ALERT, {"sim.util.plant_fuel": 10.0, "sim.util.last_delivery": -1000,
                                 "sim.util.op_quit": True}, 48,
                    [("fuel_delivery", [0]), ("outside_staff", [12])]),
    # the undead at a roadblock: z_near (at tick zero an alias of z_cnt3, the 3x3 zombie count
    # the previous tick's recount left) above 12 in a post's cell
    "overrun": (FAST_ALERT, {"sim.z_cnt3": 13}, 48, [("roadblocks", [6]), ("roadblock_overrun", [6])]),
    # the radio station goes silent at a set tick (after the alert: in the Rust engine nobody leaves it
    # while the county knows of nothing)
    "radio": ([], {"sim.alert_tick": 0, "sim.radio_off_tick": 7}, 48, [("radio_station_silent", [7])]),
    # collapse mode, a forced utility failure just before, at and just after its hourly check;
    # the collapse water timer empties the towers at once, so the water goes in the same tick
    "collapse_23": (["outside.mode=collapse"], {"sim.power_fail_tick": 23, "sim.water_fail_tick": 23}, 48,
                    [("power_out", [24]), ("plant_off", [24]), ("water_out", [24])]),
    "collapse_24": (["outside.mode=collapse"], {"sim.power_fail_tick": 24, "sim.water_fail_tick": 24}, 48,
                    [("power_out", [24]), ("plant_off", [24]), ("water_out", [24])]),
    "collapse_25": (["outside.mode=collapse"], {"sim.power_fail_tick": 25, "sim.water_fail_tick": 25}, 48,
                    [("power_out", [36]), ("plant_off", [36]), ("water_out", [36])]),
    # the town's water towers: the grid fails at tick 0 with no diesel at the plant, which stops
    # ("no power and no diesel"); 2 hours of storage: 1 left after tick 0, none at the hourly tick 12
    "water_towers": (["outside.mode=collapse"],
                     {"sim.power_fail_tick": 0, "sim.water_fail_tick": 100000, "sim.util.storage": 2.0,
                      "sim.util.plant_fuel": 0.0}, 48,
                     [("power_out", [0]), ("plant_off", [0]), ("water_out", [12])]),
    # the model's outside world under strain for two days: blackouts, phases, the grid failing,
    # operators perhaps quitting at the day boundary (a draw: small quits one, East none), daily records
    "strain": (FAST_ALERT + ["outside.loss_for_collapse=0.000001", "outside.follow_days_up=0.05",
                             "outside.grid_fail_hold_days=0.25"],
               {"sim.util.presence": 1.0}, 2 * 288,
               [("outside", "any"), ("blackouts", [0]), ("power_out", [72])]),
    # evening blackouts: stress held between blackouts_at and grid_fails_at
    "blackouts": (FAST_ALERT + ["outside.loss_for_collapse=0.000001", "outside.follow_days_up=0.05"],
                  {"sim.util.presence": 0.45}, 288, [("blackouts", "any"), ("power_out", None)]),
}


def sh(cmd: list[str], **kw) -> str:
    env = dict(os.environ, OPENBLAS_NUM_THREADS="1")
    r = subprocess.run(cmd, cwd=ROOT, env=env, capture_output=True, text=True, **kw)
    if r.returncode not in (0, 1):
        raise SystemExit(f"{' '.join(cmd)}: exit {r.returncode}\n{r.stderr[-2000:]}")
    return r.stdout


def kinds(lines: list[str]) -> dict[str, list[int]]:
    out: dict[str, list[int]] = {}
    for x in lines:
        e = json.loads(x)
        out.setdefault(e["k"], []).append(e["t"])
    return out


def _sans_awareness(events: list) -> list:
    return [e for e in events if not any(f'"k":"{k}"' in e for k in ("aware", "group_formed", "group_join"))]


def run(name: str, zsim: str, out: Path, map_: str, seed: int | None, table: dict | None = None,
        through: str = "world", python: bool = True) -> dict:
    """One scenario in Rust, held against what it expects, and with `python` also against the Python engine."""
    sets, patch, ticks, expect = (table or SCENARIOS)[name]
    pre = f"{map_}-{name}"
    start = out / f"{pre}-start.zsfx"
    args = [zsim, "start", "--config", MAPS[map_], "-o", str(start)]
    for s in sets + ([f"run.seed={seed}"] if seed is not None else []):
        args += ["--set", s]
    t = time.time()
    st = json.loads(sh(args))
    start_s = time.time() - t
    if st["violations"] != {"roster": 0, "schedule": 0, "cast": 0, "start": 0}:
        raise SystemExit(f"{name}: start violations {st['violations']}")
    py = sys.executable
    inp = out / f"{pre}-input.zsfx"
    pj = json.dumps(patch)
    if len(pj) > 50_000:            # too long for a command line: pass it in a file
        (out / f"{pre}-patch.json").write_text(pj)
        pj = "@" + str(out / f"{pre}-patch.json")
    sh([py, "tools/phase3/c1_python.py", str(start), "--ticks", "0", "--patch", pj, "-o", str(inp)])
    t = time.time()
    p = {"events": []}
    if python:
        p = json.loads(sh([py, "tools/phase3/c1_python.py", str(inp), "--ticks", str(ticks), "--through", through,
                           "-o", str(out / f"{pre}-py.zsfx")]))
    py_s = time.time() - t
    r = json.loads(sh([zsim, "step", str(inp), "--ticks", str(ticks), "--through", through,
                       "-o", str(out / f"{pre}-rs.zsfx")]))
    # the awareness path is the Rust engine's own since C4a: compared everywhere else
    cmp_ = "not compared"
    if python:
        cmp_ = sh([py, "tools/phase3/compare_state.py", str(out / f"{pre}-py.zsfx"), str(out / f"{pre}-rs.zsfx"),
                   "--ignore-c4a"])
    same = "IDENTICAL" in cmp_
    got = kinds(r["events"])
    misses = []
    for k, want in expect:
        have = got.get(k)
        if want is None and have:
            misses.append(f"{k}: expected never, got {have}")
        elif want == "any" and not have:
            misses.append(f"{k}: expected at least once, got none")
        elif isinstance(want, list) and have != want:
            misses.append(f"{k}: expected {want}, got {have}")
    (out / f"{pre}-reports.json").write_text(json.dumps(r, indent=1))
    return {"scenario": name, "map": map_, "sets": sets, "patch": patch, "ticks": ticks,
            "identical": same, "events_py": len(p["events"]), "events_rs": len(r["events"]),
            "events_same": _sans_awareness(p["events"]) == _sans_awareness(r["events"]), "kinds": got, "misses": misses,
            "compare": cmp_.strip().splitlines()[-1], "start_s": round(start_s, 2), "python_s": round(py_s, 2),
            "rust_step_s": r["run"]["step_s"], "rust_stage_s": r.get("stage_s"),
            "rust_peak_rss_mib": r["run"]["peak_rss_mib"], "rust_per_tick_ms": r["run"]["per_tick_ms"],
            "replay": f"zsim start --config {MAPS[map_]} " + " ".join(f"--set {s}" for s in sets) + f" -o START.zsfx && "
                      f"python tools/phase3/c1_python.py START.zsfx --ticks 0 --patch '{json.dumps(patch)}' -o IN.zsfx && "
                      f"zsim step IN.zsfx --ticks {ticks} --through {through} -o RS.zsfx && "
                      f"python tools/phase3/c1_python.py IN.zsfx --ticks {ticks} --through {through} -o PY.zsfx && "
                      f"python tools/phase3/compare_state.py PY.zsfx RS.zsfx"}


def main(argv=None) -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--zsim", default=str(ROOT / "rust/target/release/zsim"))
    ap.add_argument("--out", required=True)
    ap.add_argument("--only", default="")
    ap.add_argument("--map", default="small", choices=sorted(MAPS))
    ap.add_argument("--seed", type=int)
    ap.add_argument("--json")
    a = ap.parse_args(argv)
    out = Path(a.out).resolve()
    out.mkdir(parents=True, exist_ok=True)
    names = [x for x in a.only.split(",") if x] or list(SCENARIOS)
    res, ok = [], True
    for n in names:
        x = run(n, a.zsim, out, a.map, a.seed)
        good = x["identical"] and x["events_same"] and not x["misses"]
        ok &= good
        print(f"{'ok  ' if good else 'FAIL'} {n:13s} ticks {x['ticks']:4d}  events {x['events_rs']:3d}  "
              f"{'identical' if x['identical'] else 'DIFFERENT'}  {x['kinds']}  {'; '.join(x['misses'])}", flush=True)
        res.append(x)
    if a.json:
        Path(a.json).write_text(json.dumps(res, indent=1))
    return 0 if ok else 1


if __name__ == "__main__":
    raise SystemExit(main())
