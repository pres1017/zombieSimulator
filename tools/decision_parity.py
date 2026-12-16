"""Do the faster decision helpers give exactly the old answers? (Phase 2, package 5.)

Runs a stretch from a checkpoint and, at every call the engine makes, asks the
reference version of the helper too (the code as it was, kept verbatim here)
and compares. Nothing the reference does is visible to the run: it only reads.

    python tools/decision_parity.py ck_576.pkl.gz --ticks 24 -o parity.json

Exit status 1 if any answer differs.
"""
from __future__ import annotations

import argparse
import json
import math
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))


def help_call_for_reference(sim, i: int):
    """Sim.help_call_for as it was at af5824f."""
    from zombiesim.constants import M_INSIDE
    if not sim.help_calls:
        return None
    H = sim.H
    wb = sim.world.b
    if H.radio[i] < 2 and not (H.b[i] >= 0 and wb["radio"][H.b[i]] >= 1):
        return None
    if H.mode[i] != M_INSIDE or sim.traffic.parked_vehicle(int(H.b[i]), i) is None:
        return None
    for c in sim.help_calls:
        if sim.tick - c["tick"] > 24 or c["caller"] == i:
            continue
        if H.group[i] >= 0 and H.group[i] == H.group[c["caller"]]:
            continue
        if sim.social.get(i, c["caller"]) < 3.5 and H.compassion[i] < 7.5:
            continue
        d = math.hypot(float(wb["x"][c["b"]] - H.x[i]), float(wb["y"][c["b"]] - H.y[i]))
        if d > 20000:
            continue
        return c["caller"], c["b"]
    return None


def watch_help_calls(sim):
    """Wrap sim.help_call_for: every call also asks the reference. Returns the tally (live)."""
    real = sim.help_call_for
    tally = {"calls": 0, "answered": 0, "differ": 0, "first": None, "new_s": 0.0, "ref_s": 0.0}

    def both(i):
        t = time.perf_counter()
        ref = help_call_for_reference(sim, i)
        tally["ref_s"] += time.perf_counter() - t
        t = time.perf_counter()
        new = real(i)
        tally["new_s"] += time.perf_counter() - t
        tally["calls"] += 1
        tally["answered"] += new is not None
        if ref != new:
            tally["differ"] += 1
            if tally["first"] is None:
                tally["first"] = {"tick": int(sim.tick), "person": int(i), "reference": ref, "new": new}
        return new
    sim.help_call_for = both
    return tally


def main(argv=None):
    from zombiesim import checkpoint
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("checkpoint")
    ap.add_argument("--ticks", type=int, default=24)
    ap.add_argument("-o", "--out", default=None)
    a = ap.parse_args(argv)
    meta, sim = checkpoint.load(a.checkpoint)
    checkpoint.attach(sim, None, meta)
    t0 = int(sim.tick)
    tally = watch_help_calls(sim)
    for _ in range(a.ticks):
        sim.step()
    rep = {"checkpoint": a.checkpoint, "from_tick": t0, "ticks": a.ticks, "help_call_for": tally,
           "help_calls_open": len(sim.help_calls)}
    print(json.dumps(rep, indent=1, default=str))
    if a.out:
        Path(a.out).write_text(json.dumps(rep, indent=1, default=str))
    return 1 if tally["differ"] else 0


if __name__ == "__main__":
    sys.exit(main())
