"""Replay checks: is a resumed run the same run?

A run that is saved and loaded, any number of times, must go on exactly as
if it had never stopped: the same events in the same order, the same people
in the same places, the same random numbers still to come. This module holds
the helpers that check it, for the tests (tests/test_checkpoint_determinism.py),
the benchmark runner (tools/bench.py) and, later, a port of the engine that
wants to check itself against this one.

    state = flat_state(sim)              # {"H.x": "3fa1...", "social.trust": ..., "rng": ...}
    digest = state_digest(sim)           # one SHA-256 over all of it
    diff_state(state_a, state_b)         # the fields that differ
    rng_states(sim)                      # every random generator's position, by where it lives
    lines = read_events(run_dir)         # the decompressed event log, line by line, in order
    first_difference(lines_a, lines_b)   # where two logs part: index, tick, both lines, fields

What the digest leaves out: the output sinks (log, frames), wall-clock
timers, file paths, and caches that only make the same answer faster
(shortest-path trees, nearby-building lists). Sets are hashed sorted, since
their order is not part of the state (code that walks a set must sort it);
dicts and lists are hashed in order, since their order is.
"""
from __future__ import annotations

import gzip
import hashlib
import json
from collections import OrderedDict, deque
from pathlib import Path

import numpy as np
from scipy.spatial import cKDTree

# attributes that are not the simulation's state: sinks, clocks, paths, derived caches
SKIP = {
    "log", "snap", "_vis", "out_dir", "verbose", "_t_start", "timing", "_timing",
    "_cache",          # Router: shortest-path trees, rebuilt on demand
    "_nearby",         # Sim: buildings near a point, rebuilt on demand
    "_road_idx",       # World: nearest-road index, rebuilt on demand
    "_calls_seen", "_calls_sorted",   # Sim: whether help_calls is in tick order (checked when it changes)
}


def _sort_key(v):
    if isinstance(v, (int, float, np.integer, np.floating)):
        return (0, float(v), "")
    if isinstance(v, tuple):
        return (1, 0.0, repr(tuple(_sort_key(x) for x in v)))
    return (2, 0.0, repr(v))


class _Hasher:
    """Feeds a canonical byte form of any engine value into SHA-256."""

    def __init__(self):
        self.seen: dict[int, str] = {}

    def digest(self, v, path: str) -> str:
        h = hashlib.sha256()
        self.feed(h, v, path)
        return h.hexdigest()

    def feed(self, h, v, path: str) -> None:
        if v is None or isinstance(v, (bool, int, float, str, bytes, np.bool_)):
            h.update(f"{type(v).__name__}:{v!r};".encode())
        elif isinstance(v, (np.integer, np.floating)):
            h.update(f"{v.dtype}:{v!r};".encode())
        elif isinstance(v, np.ndarray):
            h.update(f"nd{v.dtype}{v.shape};".encode())
            if v.dtype == object:
                for x in v.ravel():
                    self.feed(h, x, path)
            else:
                h.update(np.ascontiguousarray(v).tobytes())
        elif isinstance(v, cKDTree):
            h.update(b"kdtree;")                       # a lookup over these points: the points are the state
            self.feed(h, np.asarray(v.data), path)
        elif hasattr(type(v), "__replay__"):
            h.update(f"{type(v).__qualname__}:replay;".encode())   # its logical state, not its layout
            self.feed(h, v.__replay__(), path)
        elif isinstance(v, np.random.Generator):
            h.update(json.dumps(v.bit_generator.state, sort_keys=True, default=str).encode())
        elif isinstance(v, np.random.RandomState):
            st = v.get_state()
            h.update(repr((st[0], st[1].tobytes(), st[2:])).encode())
        elif isinstance(v, (set, frozenset)):
            h.update(f"set{len(v)};".encode())
            for x in sorted(v, key=_sort_key):
                self.feed(h, x, path)
        elif isinstance(v, (dict, OrderedDict)):
            h.update(f"dict{len(v)};".encode())
            for k, x in v.items():
                if isinstance(k, str) and k in SKIP:
                    continue
                self.feed(h, k, path)
                self.feed(h, x, path)
        elif isinstance(v, (list, tuple, deque)):
            h.update(f"{type(v).__name__}{len(v)};".encode())
            for x in v:
                self.feed(h, x, path)
        elif callable(v) and not hasattr(v, "__dict__"):
            h.update(f"fn:{getattr(v, '__qualname__', type(v).__name__)};".encode())
        elif hasattr(v, "__dict__") or hasattr(v, "__slots__"):
            ref = self.seen.get(id(v))
            if ref is not None:
                h.update(f"ref:{ref};".encode())      # met before (often a back-reference to the sim)
                return
            self.seen[id(v)] = path
            h.update(f"obj:{type(v).__qualname__};".encode())
            for k, x in _attrs(v):
                h.update(k.encode())
                self.feed(h, x, f"{path}.{k}")
        else:
            h.update(f"{type(v).__qualname__}:{v!r};".encode())


def _attrs(v):
    d = dict(getattr(v, "__dict__", {}))
    for s in getattr(type(v), "__slots__", ()):
        if hasattr(v, s):
            d[s] = getattr(v, s)
    return [(k, d[k]) for k in sorted(d) if k not in SKIP]


def _is_engine(v) -> bool:
    return hasattr(v, "__dict__") and type(v).__module__.startswith("zombiesim") and not callable(v)


def flat_state(sim, depth: int = 2) -> dict[str, str]:
    """{path: sha256} for every attribute of the sim and of its subsystems (to `depth` levels),
    so a difference can be named ("social.trust", "H.x"). Containers are hashed whole."""
    hs = _Hasher()
    hs.seen[id(sim)] = "sim"
    out: dict[str, str] = {}

    def walk(obj, prefix, d):
        for k, v in _attrs(obj):
            p = f"{prefix}{k}"
            if p == "social.trust" and hasattr(obj, "N"):
                # its logical state (sorted pairs and values), whichever form holds it: the old dict or TrustStore
                from .trust import trust_arrays
                out[p] = hs.digest(tuple(np.ascontiguousarray(a) for a in trust_arrays(v, obj.N)), p)
                continue
            if _is_engine(v) and d < depth and id(v) not in hs.seen:
                hs.seen[id(v)] = p
                walk(v, p + ".", d + 1)
            else:
                out[p] = hs.digest(v, p)
    walk(sim, "", 0)
    return out


def state_digest(sim) -> str:
    """One SHA-256 over the whole simulation state (see flat_state)."""
    h = hashlib.sha256()
    for k, v in sorted(flat_state(sim).items()):
        h.update(f"{k}={v}\n".encode())
    return h.hexdigest()


def diff_state(a: dict, b: dict) -> list[str]:
    """The paths whose hashes differ, or that one side lacks."""
    return sorted(k for k in a.keys() | b.keys() if a.get(k) != b.get(k))


def rng_states(sim) -> dict[str, str]:
    """{path: short hash of the generator's position} for every numpy generator the sim holds."""
    out: dict[str, str] = {}
    seen: set[int] = set()

    def walk(obj, path, d):
        if id(obj) in seen or d > 6:
            return
        seen.add(id(obj))
        if isinstance(obj, np.random.Generator):
            st = json.dumps(obj.bit_generator.state, sort_keys=True, default=str)
            out[path] = hashlib.sha256(st.encode()).hexdigest()[:16]
            return
        if isinstance(obj, dict):
            for k, v in obj.items():
                walk(v, f"{path}[{k!r}]", d + 1)
        elif isinstance(obj, (list, tuple)):
            for i, v in enumerate(obj[:64]):
                walk(v, f"{path}[{i}]", d + 1)
        elif hasattr(obj, "__dict__") and type(obj).__module__.startswith(("zombiesim", "numpy")):
            for k, v in _attrs(obj):
                walk(v, f"{path}.{k}" if path else k, d + 1)
    walk(sim, "", 0)
    return out


def scramble_sets(root, seed: int = 0) -> int:
    """Lay out every set reachable from root differently in memory: the same members, walked in
    another order. A run must not notice. Code whose outcome follows a set's order shows up as a
    difference against an unscrambled copy (tools/order_audit.py, the replay tests). Returns how
    many sets it touched."""
    import random
    rng = random.Random(seed)
    seen: set[int] = set()
    n = 0
    stack = [root]
    while stack:
        v = stack.pop()
        if id(v) in seen or isinstance(v, (str, bytes, int, float, np.ndarray, np.generic)):
            continue
        seen.add(id(v))
        if isinstance(v, set):
            items = list(v)
            rng.shuffle(items)
            pad = [object() for _ in range(4 * len(items) + 64)]
            v.clear()
            v.update(pad)
            v.update(items)
            v.difference_update(pad)              # the table stays big: the members sit elsewhere in it
            n += 1
        elif isinstance(v, dict):
            stack.extend(v.values())
        elif isinstance(v, (list, tuple, deque)):
            if len(v) and isinstance(v[0], (int, float, np.generic)):
                continue
            stack.extend(v)
        elif hasattr(v, "__dict__") and type(v).__module__.startswith("zombiesim"):
            stack.extend(v.__dict__.values())
    return n


# ------------------------------------------------------------ event logs
def read_events(run_dir, since_tick: int | None = None, drop_kinds=("branch",)) -> list[str]:
    """The run's events, decompressed, in order (one JSON line each), from `since_tick` on.
    The writer must be closed first (EventLog.close), or the last piece is missing."""
    p = Path(run_dir)
    p = p / "events.jsonl.gz" if p.is_dir() else p
    out = []
    drop = {f'"k":"{k}"' for k in drop_kinds}
    with gzip.open(p, "rt", encoding="utf-8") as f:
        for line in f:
            if since_tick is not None and _tick(line) < since_tick:
                continue
            if drop and any(d in line for d in drop):
                continue
            out.append(line.rstrip("\n"))
    return out


def _tick(line: str) -> int:
    if line.startswith('{"t":'):
        return int(line[5:line.index(",", 5)])
    return int(json.loads(line)["t"])


def events_sha256(lines) -> str:
    h = hashlib.sha256()
    for x in lines:
        h.update(x.encode())
        h.update(b"\n")
    return h.hexdigest()


def first_difference(a: list[str], b: list[str]) -> dict | None:
    """Where two event logs part, or None if they are the same.
    {"index", "tick", "a", "b", "fields": {field: (a, b)}, "len_a", "len_b"}."""
    n = min(len(a), len(b))
    for i in range(n):
        if a[i] != b[i]:
            ra, rb = json.loads(a[i]), json.loads(b[i])
            fields = {k: (ra.get(k), rb.get(k)) for k in sorted(ra.keys() | rb.keys()) if ra.get(k) != rb.get(k)}
            return {"index": i, "tick": ra.get("t"), "a": a[i], "b": b[i], "fields": fields,
                    "len_a": len(a), "len_b": len(b)}
    if len(a) != len(b):
        longer = a if len(a) > len(b) else b
        return {"index": n, "tick": _tick(longer[n]), "a": a[n] if len(a) > n else None,
                "b": b[n] if len(b) > n else None, "fields": {}, "len_a": len(a), "len_b": len(b)}
    return None


def census(sim) -> dict:
    """The headline numbers at this tick."""
    from .constants import M_ESCAPED
    H = sim.H
    here = H.mode != M_ESCAPED
    return {"tick": int(sim.tick), "alive": int(H.alive.sum()), "alive_uninfected_in_county": int((H.alive & ~H.infected & here).sum()),
            "zombies": int(sim.Z.count_alive()), "events": int(sim.log.n) if sim.log is not None else None}
