"""Does anything in the engine follow a set's order? Find out by shuffling every set.

Runs a county to each checkpoint tick, saves, then carries on twice from the
checkpoint: once as loaded, once with every set laid out differently in memory
(replay.scramble_sets). Any difference in the events or the state after the
window means some code's outcome follows the order a set happens to be stored
in, which a save and load can change. Prints the first difference.

    python tools/order_audit.py -c configs/navarro_east.yaml --seed 11 --at 1440 --at 2880 --window 288 -o /tmp/audit
"""
from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))


def main(argv=None):
    from zombiesim import checkpoint, replay
    from zombiesim.config import load_config
    from zombiesim.sim import Sim
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("-c", "--config", default=None)
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("--at", type=int, action="append", required=True, help="checkpoint tick (repeatable)")
    ap.add_argument("--window", type=int, default=288, help="ticks to compare after each checkpoint")
    ap.add_argument("--shuffles", type=int, default=1, help="differently scrambled copies per checkpoint")
    ap.add_argument("-s", "--set", action="append", default=[])
    ap.add_argument("-o", "--out", required=True)
    a = ap.parse_args(argv)
    out = Path(a.out)
    out.mkdir(parents=True, exist_ok=True)
    ov = a.set + [f"run.seed={a.seed}", "run.snapshot_every_ticks=0", "run.live_every_ticks=0", "run.progress_every_ticks=0"]
    sim = Sim(load_config(a.config, ov), out_dir=out / "main", verbose=False)
    results = []
    for at in sorted(a.at):
        while sim.tick < at:
            sim.step()
        ck = checkpoint.save(sim, out / f"ck_{at}.pkl.gz")
        runs = []
        for k in range(a.shuffles + 1):
            meta, s = checkpoint.load(ck)
            n_sets = replay.scramble_sets(s, seed=k) if k else 0
            d = out / f"w{at}_{k}"
            checkpoint.attach(s, d, meta)
            for _ in range(a.window):
                s.step()
            s.log.close()
            runs.append((n_sets, replay.read_events(d), replay.flat_state(s), replay.rng_states(s)))
        _, ev0, st0, rng0 = runs[0]
        for k, (n_sets, ev, st, rng) in enumerate(runs[1:], 1):
            diff = replay.first_difference(ev0, ev)
            r = {"at": at, "shuffle": k, "sets": n_sets, "events": len(ev0), "same_events": diff is None,
                 "first_difference": diff, "state_fields_differ": replay.diff_state(st0, st),
                 "rng_same": rng == rng0}
            results.append(r)
            print(json.dumps(r, indent=1 if diff else None), flush=True)
        ck.unlink()
    sim.log.close()
    (out / "order_audit.json").write_text(json.dumps(results, indent=1))
    bad = [r for r in results if not r["same_events"] or r["state_fields_differ"] or not r["rng_same"]]
    print(f"{len(results) - len(bad)}/{len(results)} windows unaffected by set order")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
