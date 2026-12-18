"""Phase 3 C1 reference: the Python engine's clock and world updates on a controlled input.

    python tools/phase3/c1_python.py START.zsfx --ticks 48 -o after.zsfx [--patch '{"sim.power_fail_tick": 24}']

Restores a Sim from a tick-zero snapshot (any writer: the Rust `zsim start` output is the usual
input), applies the patches (dotted state paths, set after the restore), then runs only the part
of `Sim.step` before field emission for each tick:

    self.drowned_this_tick = []; self._vis = None; self._world_events()

and advances the clock as `Sim.step` does at its end (`self.tick += 1`), skipping every other
stage and `_record_day`. Writes the resulting snapshot with the snapshot's events followed by the
events logged here, so `compare_state.py` can hold it against the Rust harness
(`zsim step --stages world`). Run from the repository root with OPENBLAS_NUM_THREADS=1.
"""
from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools" / "phase3"))
import export_state as ex  # noqa: E402
import tickzero as tz  # noqa: E402


def set_path(sim, dotted: str, value) -> None:
    """Set a state value by dotted path (attributes, or keys of a dict such as world.b). An array
    is set in place so its aliases follow (z_near is z_cnt3 at tick zero): a scalar fills it, a
    list sets its first len(list) entries."""
    parts = dotted.split(".")
    assert parts[0] == "sim", dotted
    obj = sim
    for p in parts[1:-1]:
        obj = obj[p] if isinstance(obj, dict) else getattr(obj, p)
    last = parts[-1]
    old = obj[last] if isinstance(obj, dict) else getattr(obj, last)
    if hasattr(old, "dtype") and getattr(old, "shape", ()) == ():
        value = type(old)(value)
    elif hasattr(old, "dtype"):
        if isinstance(value, list):
            old[:len(value)] = value
        else:
            old[...] = value
        return
    if isinstance(obj, dict):
        obj[last] = value
    else:
        setattr(obj, last, value)


STAGES = ["world", "fields"]


def fields(sim) -> None:
    """Sim.step from _emit up to zombies.step (C2)."""
    from zombiesim import zombies
    sim._emit()
    sim.sound.build()
    if sim.is_night:
        sim.light.build()
    else:
        sim.light.clear_emitters()
        sim.light.build()
    zombies.build_moans(sim)


def run(path: str, ticks: int, patch: dict, through: str = "world") -> tuple:
    if ticks < 0:
        raise SystemExit("--ticks must be 0 or more")
    k = STAGES.index(through)
    head, sim = ex.restore(path)
    for key, v in patch.items():
        set_path(sim, key, v)
    with ex.capture_events() as got:
        for _ in range(ticks):
            sim.drowned_this_tick = []
            sim._vis = None
            sim._world_events()
            if k >= 1:
                fields(sim)
            sim.tick += 1
    return head, sim, list(got)


def main(argv=None) -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("start")
    ap.add_argument("--ticks", type=int, required=True)
    ap.add_argument("--patch", default="{}", help="JSON object: dotted state path -> value, set after the restore")
    ap.add_argument("-o", "--out", required=True)
    ap.add_argument("--through", default="world", choices=STAGES, help="the last stage run each tick")
    a = ap.parse_args(argv)
    head, sim, got = run(a.start, a.ticks, json.loads(a.patch), a.through)
    prov = tz.use_engine(None)
    pv = head.get("provenance", {})
    cap = {"scenario": pv.get("scenario", "c1"), "config_path": pv.get("config_path"),
           "overrides": pv.get("overrides", []), "config_before": head["config_before"],
           "config_after": head["config_after"], "events": list(head["events"]) + got,
           "construct_s": 0.0, **prov}
    # the harness's partial ticks since tick zero, carried over from the input as zsim step does
    prior = pv.get("partial_ticks") or {}
    total = int(prior.get("count", 0)) + a.ticks
    if total:
        cap["provenance_extra"] = {"partial_ticks": {
            "count": total, "stages": STAGES[:STAGES.index(a.through) + 1] if a.ticks else list(prior.get("stages", [])),
            "note": "harness ticks: only these stages of Sim.step ran; _record_day did not"}}
    ex.export(sim, cap, a.out)
    print(json.dumps({"tick": int(sim.tick), "events": got}))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
