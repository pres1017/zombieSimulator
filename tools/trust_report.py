"""What the relationship memory holds, and why it grows (a diagnosis; it changes nothing).

    # what a checkpoint holds: trust entries, their bytes, how many are redundant or about the dead,
    # and what each part of the checkpoint costs pickled
    python tools/trust_report.py ck_1440.pkl.gz ck_2880.pkl.gz ck_5760.pkl.gz -o report.json
    # ...and watch a stretch after the last one: new vs updated entries, by reason, and reads
    python tools/trust_report.py ck_2880.pkl.gz --watch 288 -o report.json

Sizes are estimates: CPython's own object sizes (sys.getsizeof) for a sample of
entries, scaled to the whole; MB = 10**6 bytes.
"""
from __future__ import annotations

import argparse
import collections
import json
import pickle
import sys
import time
from pathlib import Path

import numpy as np

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))


def _sample(d: dict, k: int = 20000, seed: int = 0):
    keys = list(d.keys())
    if len(keys) <= k:
        return keys
    rng = np.random.default_rng(seed)
    return [keys[i] for i in rng.choice(len(keys), k, replace=False)]


def dict_bytes(d: dict) -> dict:
    """The dict's own table (shallow) and, estimated from a sample, its keys and values too."""
    shallow = sys.getsizeof(d)
    if not d:
        return {"entries": 0, "shallow_mb": round(shallow / 1e6, 2), "retained_mb": round(shallow / 1e6, 2)}
    ks = _sample(d)
    per = np.mean([sys.getsizeof(k) + (sum(sys.getsizeof(x) for x in k) if isinstance(k, tuple) else 0)
                   + _deep(d[k]) for k in ks])
    return {"entries": len(d), "shallow_mb": round(shallow / 1e6, 2), "retained_mb": round((shallow + per * len(d)) / 1e6, 2),
            "bytes_per_entry": round(shallow / len(d) + per, 1)}


def _deep(v) -> int:
    if isinstance(v, (set, frozenset, list, tuple)):
        return sys.getsizeof(v) + sum(sys.getsizeof(x) for x in v)
    if isinstance(v, dict):
        return sys.getsizeof(v) + sum(sys.getsizeof(k) + sys.getsizeof(x) for k, x in v.items())
    return sys.getsizeof(v)


def pickled_parts(sim) -> dict:
    """MB each part of the sim takes pickled on its own (what a checkpoint is made of), biggest first.
    References from one part to the sim or to another part are not followed, so nothing counts twice."""
    import io
    parts = {k: v for k, v in sim.__dict__.items() if k not in ("log", "snap", "_vis")}
    parts.update({f"social.{k}": v for k, v in sim.social.__dict__.items() if k != "sim"})
    big = {id(sim)} | {id(v) for v in parts.values() if hasattr(v, "__dict__")}

    def size(v) -> int:
        buf = io.BytesIO()
        p = pickle.Pickler(buf, protocol=pickle.HIGHEST_PROTOCOL)
        p.persistent_id = lambda o: "ref" if (id(o) in big and o is not v) else None
        p.dump(v)
        return buf.tell()
    out = {}
    for k, v in parts.items():
        try:
            out[k] = size(v)
        except Exception:
            continue
    return {k: round(v / 1e6, 2) for k, v in sorted(out.items(), key=lambda kv: -kv[1])[:30]}


def trust_census(sim) -> dict:
    so, H = sim.social, sim.H
    N = so.N
    from zombiesim.trust import trust_arrays
    t = so.trust
    i, j, vals = trust_arrays(t, N)
    keys = i * N + j
    tb = dict_bytes(t) if isinstance(t, dict) else {"entries": len(t), "retained_mb": round(t.nbytes() / 1e6, 2),
                                                      "bytes_per_entry": round(t.nbytes() / max(1, len(t)), 1)}
    out = {"tick": int(sim.tick), "day": round(sim.tick / sim.ticks_per_day, 2), "N": int(N),
           "trust": tb, "drops": dict_bytes(getattr(so, "_drops", {})),
           "bonds": dict_bytes(so.bonds), "known": dict_bytes(H.known),
           "known_places_total": int(sum(len(s) for s in H.known.values()))}
    if len(t):
        # keys stay inside [0, N*N): no wrapped (negative or too-large) key, so no overflow got in
        out["key_range_ok"] = bool(keys.min() >= 0 and keys.max() < N * N)
        out["max_key"] = int(keys.max())
        rows_alive = H.alive[i]
        both = rows_alive & H.alive[j]
        out["entries_holder_dead"] = int((~rows_alive).sum())
        out["entries_other_dead_holder_alive"] = int((rows_alive & ~H.alive[j]).sum())
        out["entries_both_alive"] = int(both.sum())
        sample = np.random.default_rng(1).choice(len(t), min(len(t), 20000), replace=False)
        base = np.array([so.base_trust(int(i[s]), int(j[s])) for s in sample])
        same = np.abs(vals[sample] - base) < 1e-9
        near = np.abs(vals[sample] - base) < 0.25
        out["share_equal_to_base"] = round(float(same.mean()), 3)
        out["share_within_0_25_of_base"] = round(float(near.mean()), 3)
        out["value_hist"] = {f"{a}-{a + 1}": int(((vals >= a) & (vals < a + 1)).sum()) for a in range(10)}
        out["value_hist"]["10"] = int((vals >= 10).sum())
        per_holder = np.bincount(i, minlength=N)
        out["entries_per_holder"] = {"mean": round(float(per_holder.mean()), 1), "p50": int(np.median(per_holder)),
                                     "p99": int(np.percentile(per_holder, 99)), "max": int(per_holder.max())}
    return out


def watch(sim, ticks: int) -> dict:
    """Step on, counting every trust write (new key or update, and why) and every read."""
    from zombiesim.trust import has_pair
    so = sim.social
    cls = type(so)
    new, upd = collections.Counter(), collections.Counter()
    reads = collections.Counter()
    touched = set()
    orig_adjust, orig_get = cls.adjust, cls.get

    def adjust(self, i, j, delta, why, quiet=False):
        if i != j:
            k = (int(i), int(j))
            (upd if has_pair(self.trust, i, j, self.N) else new)[why] += 1
            touched.add(k)
        return orig_adjust(self, i, j, delta, why, quiet)

    def get(self, i, j):
        k = (int(i), int(j))
        reads["stored" if has_pair(self.trust, i, j, self.N) else "base"] += 1
        touched.add(k)
        return orig_get(self, i, j)
    cls.adjust, cls.get = adjust, get
    n0 = len(so.trust)
    t0 = time.perf_counter()
    try:
        for _ in range(ticks):
            sim.step()
    finally:
        cls.adjust, cls.get = orig_adjust, orig_get
    stored_touched = sum(1 for i, j in touched if has_pair(so.trust, i, j, so.N))
    return {"ticks": ticks, "wall_s": round(time.perf_counter() - t0, 1), "entries_before": n0, "entries_after": len(so.trust),
            "new_by_reason": dict(new.most_common(25)), "updates_by_reason": dict(upd.most_common(25)),
            "reads": dict(reads), "share_of_entries_touched": round(stored_touched / max(1, len(so.trust)), 3)}


def main(argv=None):
    from zombiesim import checkpoint
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("checkpoints", nargs="+")
    ap.add_argument("--watch", type=int, default=0, help="step this many ticks after the last checkpoint, counting")
    ap.add_argument("--parts", action="store_true", help="also the pickled size of each part of the sim (slow)")
    ap.add_argument("-o", "--out", required=True)
    a = ap.parse_args(argv)
    rep = {"census": []}
    sim = None
    for ck in a.checkpoints:
        _, sim = checkpoint.load(ck)
        c = trust_census(sim)
        c["checkpoint"] = str(ck)
        if a.parts:
            c["pickled_mb"] = pickled_parts(sim)
        rep["census"].append(c)
        print(json.dumps(c), flush=True)
    if a.watch and sim is not None:
        checkpoint.attach(sim, None, None)
        rep["watch"] = watch(sim, a.watch)
        print(json.dumps(rep["watch"]), flush=True)
    Path(a.out).write_text(json.dumps(rep, indent=1))


if __name__ == "__main__":
    main()
