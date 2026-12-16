"""Where a tick's time goes, and how much of the people's thinking repeats itself (a diagnosis).

Three passes over the same stretch, each from the same starting state, so they
don't disturb each other's numbers:
  1. phases: wall time per part of the tick, with counters on the decisions
     (how many, of which kind, how many options weighed, how many came out
     the same as before). Nested parts are labelled "(in decide)" and not
     added to the tick total.
  2. cProfile: the functions that cost the most, by their own time.
  3. tracemalloc: where memory is allocated, over a shorter stretch.

    python tools/profile_engine.py -c configs/navarro.yaml --seed 1 --start 708 --ticks 24 -o commute.json
    python tools/profile_engine.py --checkpoint ck_5760.pkl.gz --ticks 24 -o day20.json
"""
from __future__ import annotations

import argparse
import collections
import cProfile
import io
import json
import pstats
import sys
import time
import tracemalloc
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))

# (owner path from the sim, attribute, label, nested inside another timed part?)
PARTS = [
    ("", "_world_events", "world events", False),
    ("", "_emit", "emit (sound, light)", False),
    ("sound", "build", "sound field", False),
    ("light", "build", "light field", False),
    ("zombies", "build_moans", "moans", False),
    ("zombies", "step", "zombie movement", False),
    ("zombies", "sweep_walls", "zombies at walls", False),
    ("specials", "step", "specials", False),
    ("zombies", "buildings_step", "zombies in buildings", False),
    ("", "_recount_occupancy", "recount occupancy", False),
    ("", "_recount_zombies", "recount zombies", False),
    ("hordes", "step", "hordes", False),
    ("", "_perceive", "perception", False),
    ("know", "tick", "knowledge (know.py)", False),
    ("refuge", "tick", "refuge", False),
    ("", "_routine", "routine", False),
    ("", "_decide", "decisions", False),
    ("actions", "tick_walkers", "walkers", False),
    ("", "_look_ahead", "look ahead", False),
    ("traffic", "step", "traffic", False),
    ("actions", "tick_ongoing", "ongoing actions", False),
    ("", "_rescuers", "rescuers", False),
    ("watch", "step", "watch", False),
    ("combat", "encounters", "encounters", False),
    ("", "_turning", "turning", False),
    ("evacuation", "step", "evacuation", False),
    ("", "_needs", "needs", False),
    ("", "_social", "social", False),
    ("ai", "context", "ai.context (in decide)", True),
    ("ai", "options", "ai.options (in decide)", True),
    ("actions", "start", "actions.start (in decide)", True),
    ("router", "_tree", "routing trees (anywhere)", True),
    ("interiors", "tick", "interiors (rooms)", True),
]


def _owner(sim, path):
    if path == "":
        return sim
    if path in ("zombies", "combat"):
        import importlib
        return importlib.import_module(f"zombiesim.{path}")
    return getattr(sim, path, None)


def build(a):
    from zombiesim import checkpoint
    from zombiesim.config import load_config
    from zombiesim.sim import Sim
    if a.checkpoint:
        meta, sim = checkpoint.load(a.checkpoint)
        checkpoint.attach(sim, None, meta)
    else:
        ov = (a.set or []) + [f"run.seed={a.seed}", "run.snapshot_every_ticks=0", "run.live_every_ticks=0",
                              "run.progress_every_ticks=0"]
        sim = Sim(load_config(a.config, ov), out_dir=None, verbose=False)
    while sim.tick < a.start:
        sim.step()
    return sim


def phases(sim, ticks):
    t = collections.Counter()
    n = collections.Counter()
    undo = []
    for path, attr, label, _ in PARTS:
        o = _owner(sim, path)
        if o is None or not hasattr(o, attr):
            continue
        f = getattr(o, attr)

        def timed(*args, _f=f, _l=label, **kw):
            s = time.perf_counter()
            try:
                return _f(*args, **kw)
            finally:
                t[_l] += time.perf_counter() - s
                n[_l] += 1
        setattr(o, attr, timed)
        undo.append((o, attr, f, path))
    # decisions: how many, and how many came out as they were
    ai, H = sim.ai, sim.H
    dec = collections.Counter()
    n_opts = []
    f_dec, f_opt = ai.decide, ai.options

    def decide(i):
        before = (int(H.action[i]), int(H.target_b[i]))
        k0 = H.decisions[i]
        f_dec(i)
        dec["calls"] += 1
        if H.decisions[i] != k0:
            dec["chosen"] += 1
            dec["same_as_before" if (int(H.action[i]), int(H.target_b[i])) == before else "changed"] += 1

    def options(i, c):
        o = f_opt(i, c)
        n_opts.append(len(o))
        return o
    ai.decide, ai.options = decide, options
    perf0 = dict(sim.perf)
    tick_ms = []
    try:
        for _ in range(ticks):
            s = time.perf_counter()
            sim.step()
            tick_ms.append((time.perf_counter() - s) * 1000)
    finally:
        for o, attr, f, path in undo:
            if path in ("zombies", "combat"):
                setattr(o, attr, f)                 # module functions: put them back
            else:
                o.__dict__.pop(attr, None)          # the instance's own copy goes; the class method shows again
        ai.__dict__.pop("decide", None)
        ai.__dict__.pop("options", None)
    total = sum(tick_ms) / 1000
    top = sum(t[label] for (_, _, label, nested) in PARTS if not nested)
    rows = [{"part": k, "s": round(v, 3), "share_of_ticks": round(v / total, 3), "calls": n[k]}
            for k, v in sorted(t.items(), key=lambda kv: -kv[1])]
    perf = {k: sim.perf.get(k, 0) - perf0.get(k, 0) for k in sim.perf}
    return {"ticks": ticks, "tick_s": round(total, 3), "untimed_share": round(1 - top / total, 3),
            "tick_ms_median": round(sorted(tick_ms)[len(tick_ms) // 2], 1), "tick_ms_max": round(max(tick_ms), 1),
            "parts": rows, "decisions": {**dec, "per_tick": round(dec["calls"] / ticks, 1),
                                          "options_mean": round(sum(n_opts) / max(1, len(n_opts)), 1),
                                          "options_calls": len(n_opts)},
            "perf_counters": perf}


def profile(sim, ticks, top=30):
    pr = cProfile.Profile()
    pr.enable()
    for _ in range(ticks):
        sim.step()
    pr.disable()
    s = io.StringIO()
    st = pstats.Stats(pr, stream=s)
    st.sort_stats("tottime").print_stats(top)
    rows = []
    for (fn, line, name), (cc, nc, tt, ct, _) in sorted(st.stats.items(), key=lambda kv: -kv[1][2])[:top]:
        rows.append({"fn": f"{Path(fn).name}:{line} {name}", "calls": nc, "own_s": round(tt, 3), "cum_s": round(ct, 3)})
    return rows


def allocations(sim, ticks, top=20):
    tracemalloc.start(8)
    s0 = tracemalloc.take_snapshot()
    for _ in range(ticks):
        sim.step()
    s1 = tracemalloc.take_snapshot()
    peak = tracemalloc.get_traced_memory()[1]
    tracemalloc.stop()
    stats = s1.compare_to(s0, "lineno")
    rows = [{"where": f"{Path(x.traceback[0].filename).name}:{x.traceback[0].lineno}", "net_kib": round(x.size_diff / 1024, 1),
             "blocks": x.count_diff} for x in stats[:top]]
    return {"ticks": ticks, "traced_peak_mib": round(peak / 2**20, 1), "net_growth_top": rows}


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("-c", "--config", default=None)
    ap.add_argument("--checkpoint", default=None)
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("-s", "--set", action="append")
    ap.add_argument("--start", type=int, default=0, help="step to this tick first")
    ap.add_argument("--ticks", type=int, default=24)
    ap.add_argument("--alloc-ticks", type=int, default=4)
    ap.add_argument("-o", "--out", required=True)
    a = ap.parse_args(argv)
    sim = build(a)
    from zombiesim import checkpoint
    ck = Path(a.out).with_suffix(".start.pkl.gz")
    checkpoint.save(sim, ck)                    # each pass starts from the same state
    rep = {"start_tick": int(sim.tick), "args": vars(a)}

    def fresh():
        meta, s = checkpoint.load(ck)
        checkpoint.attach(s, None, meta)
        return s
    rep["phases"] = phases(fresh(), a.ticks)
    print(json.dumps(rep["phases"], indent=1), flush=True)
    rep["cprofile_top"] = profile(fresh(), a.ticks)
    rep["allocations"] = allocations(fresh(), a.alloc_ticks)
    ck.unlink()
    Path(a.out).write_text(json.dumps(rep, indent=1))


if __name__ == "__main__":
    main()
