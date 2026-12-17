"""Routing reference fixtures for the Rust port (Phase 3, milestone A).

Records what the Python router (zombiesim/world.py: Router) is asked and what it answers,
in call order, with the graph it searched, as a .zsfx file (docs/phase3-fixture-format.md).

    # the hand-built edge cases (small; checked into tests/phase3/routing/)
    python tools/phase3/export_routing.py cases -o tests/phase3/routing
    # a county stretch, from a checkpoint (trusted, local: it is unpickled), recorded as the engine runs
    python tools/phase3/export_routing.py trace --checkpoint gen_0005184.ckpt.gz --to-tick 5306 -o day18.zsfx
    # the small generated county from tick 0
    python tools/phase3/export_routing.py trace --set county.population=6000 --set strain.enabled=false --to-tick 288 -o small.zsfx
    # replay a fixture through a fresh Python router: are the answers the same, and how long does it take?
    python tools/phase3/export_routing.py replay day18.zsfx --cache 150 [--from-tick 5306] [--repeat 3] [--json out.json]
    # regenerate the edge cases and compare them with the committed files (exit 1 if any differ)
    python tools/phase3/export_routing.py check
    # compare another engine's answers with a fixture's (rust: zsim replay F --answers A.zsfx)
    python tools/phase3/export_routing.py compare day18.zsfx rust_answers.zsfx

Run from the repository root with OPENBLAS_NUM_THREADS=1. Only load checkpoints you made.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import math
import platform
import subprocess
import sys
import time
from pathlib import Path

import numpy as np

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))
sys.path.insert(0, str(Path(__file__).resolve().parent))

import zsfx  # noqa: E402

OP_PATH, OP_DISTANCE, OP_BLOCK, OP_CAPACITY, OP_TICK = 0, 1, 2, 3, 4


# ------------------------------------------------------------ provenance
def _git(*a):
    try:
        return subprocess.run(["git", "-C", str(ROOT), *a], capture_output=True, text=True, check=True).stdout.strip()
    except Exception:
        return None


def provenance() -> dict:
    import scipy
    return {"source_sha": _git("rev-parse", "HEAD"), "source_dirty": bool(_git("status", "--porcelain", "--untracked-files=no")),
            "numpy": np.__version__, "scipy": scipy.__version__, "python": platform.python_version(),
            "created": time.strftime("%Y-%m-%dT%H:%M:%S%z")}


def map_hash(map_dir) -> str | None:
    if not map_dir:
        return None
    p = Path(map_dir)
    if not p.is_absolute():
        p = ROOT / p
    h = hashlib.sha256()
    for name in ("world.npz", "world.json"):
        h.update((p / name).read_bytes())
    return h.hexdigest()


def _plain(x):
    """Config as JSON-able data. YAML reads keys such as `on`/`off` as booleans and numbers as ints,
    so keys become strings (bool keys as true/false) before sorting."""
    if hasattr(x, "to_plain"):
        x = x.to_plain()
    if isinstance(x, dict) or hasattr(x, "items"):
        return {(json.dumps(k) if not isinstance(k, str) else k): _plain(v) for k, v in x.items()}
    if isinstance(x, (list, tuple)):
        return [_plain(v) for v in x]
    return x


def config_hash(cfg) -> str:
    return hashlib.sha256(json.dumps(_plain(cfg), sort_keys=True, default=str).encode()).hexdigest()


# ------------------------------------------------------------ the graph
def graph_arrays(router) -> dict:
    """The router's inputs, and the reversed CSR graphs exactly as scipy's dijkstra sees them."""
    from scipy.sparse.csgraph._validation import validate_graph
    w = router.w
    out = {"node_x": np.asarray(w.node_x, np.float32), "node_y": np.asarray(w.node_y, np.float32),
           "e_u": np.asarray(w.e_u, np.int32), "e_v": np.asarray(w.e_v, np.int32),
           "e_len": np.asarray(w.e_len, np.float32), "e_speed": np.asarray(w.e_speed, np.float32),
           "blocked0": np.asarray(router.blocked, np.uint8)}
    for name, g in (("drive", router.g_drive_rev), ("walk", router.g_walk_rev)):
        g = validate_graph(g, True, np.float64, dense_output=False)
        out[f"{name}_indptr"] = g.indptr.astype(np.int32)
        out[f"{name}_indices"] = g.indices.astype(np.int32)
        out[f"{name}_data"] = g.data.astype(np.float64)
    return out


# ------------------------------------------------------------ recording
class Recorder:
    """Wraps one Router instance: every path, distance, closure and capacity change is recorded in
    call order with its answer and the number of searches it ran. Answers are not changed."""

    def __init__(self, router):
        from zombiesim import world as world_mod
        self.r = router
        self.rows: list[tuple] = []
        self.nodes: list[int] = []
        self.searches = 0
        self._mod = world_mod
        self._real_dij = world_mod.dijkstra
        cls = type(router)
        self._orig = {k: getattr(cls, k) for k in ("path", "distance", "set_blocked", "set_capacity")}
        rec = self

        def dij(*a, **k):
            rec.searches += 1
            return rec._real_dij(*a, **k)
        world_mod.dijkstra = dij

        def path(src, dest, drive=True, max_nodes=4000):
            s0 = rec.searches
            out = rec._orig["path"](router, src, dest, drive, max_nodes)
            off = len(rec.nodes)
            if out is not None:
                rec.nodes.extend(int(n) for n in out)
            rec.rows.append((OP_PATH, int(src), int(dest), int(bool(drive)), int(max_nodes), 0.0, off,
                             -1 if out is None else len(out), rec.searches - s0))
            return out

        def distance(src, dest, drive=True):
            s0 = rec.searches
            d = rec._orig["distance"](router, src, dest, drive)
            rec.rows.append((OP_DISTANCE, int(src), int(dest), int(bool(drive)), 0, d, len(rec.nodes), -1, rec.searches - s0))
            return d

        def set_blocked(edge, blocked=True):
            rec.rows.append((OP_BLOCK, int(edge), int(bool(blocked)), 0, 0, 0.0, len(rec.nodes), -1, 0))
            return rec._orig["set_blocked"](router, edge, blocked)

        def set_capacity(max_cache):
            rec.rows.append((OP_CAPACITY, int(max_cache), 0, 0, 0, 0.0, len(rec.nodes), -1, 0))
            return rec._orig["set_capacity"](router, max_cache)
        router.path, router.distance, router.set_blocked, router.set_capacity = path, distance, set_blocked, set_capacity

    def tick(self, t: int) -> None:
        self.rows.append((OP_TICK, int(t), 0, 0, 0, 0.0, len(self.nodes), -1, 0))

    def close(self) -> None:
        self._mod.dijkstra = self._real_dij
        for k in self._orig:
            self.r.__dict__.pop(k, None)

    def arrays(self) -> dict:
        r = self.rows
        col = lambda i, dt: np.array([x[i] for x in r], dt)  # noqa: E731
        return {"op": col(0, np.uint8), "a": col(1, np.int32), "b": col(2, np.int32), "drive": col(3, np.uint8),
                "max_nodes": col(4, np.int32), "dist": col(5, np.float32), "path_off": col(6, np.int64),
                "path_len": col(7, np.int32), "searches": col(8, np.int32), "path_nodes": np.array(self.nodes, np.int32)}


def start_recording(router) -> "Recorder":
    """Start recording `router`'s calls with no route trees cached.

    A trace starts mid-run (after `--record-from` steps, or a checkpoint), and replays start
    with an empty cache. So recording drops the trees cached so far, keeping the closures, the
    graph version and the cache capacity: every replay then starts in the recorded state and
    can match its per-call search counts. Dropping trees changes no answer (a route depends
    only on the roads, the closures and the request), so the run being recorded tells the same
    story; it only searches again for trees it would have reused."""
    router._cache.clear()
    return Recorder(router)


def _header(router, extra: dict) -> dict:
    w = router.w
    return {"schema": "routing", "schema_version": 1, **provenance(), "units": {"length": "m", "drive_cost": "s", "walk_cost": "m"},
            "nulls": {"path_len": -1, "distance_unreachable": "inf", "pred": -9999},
            "ordering": "call order; a tick marker (op 4) precedes the calls made in that tick",
            "n_nodes": int(w.n_nodes), "n_edges": int(w.n_edges), "blocked_cost": float(router.BLOCKED_COST),
            "cache_capacity": int(router.max_cache), "graph_version": int(router.version), **extra}


# ------------------------------------------------------------ a county stretch
def cmd_trace(a):
    from zombiesim import checkpoint
    from zombiesim.config import load_config
    from zombiesim.sim import Sim
    if a.checkpoint:
        meta, sim = checkpoint.load(a.checkpoint)
        checkpoint.attach(sim, None, meta)
        source = {"checkpoint": str(a.checkpoint)}
    else:
        ov = (a.set or []) + [f"run.seed={a.seed}", "run.snapshot_every_ticks=0", "run.live_every_ticks=0", "run.progress_every_ticks=0"]
        sim = Sim(load_config(a.config, ov), out_dir=None, verbose=False)
        source = {"config": a.config, "overrides": ov}
    if a.cache is not None:
        sim.router.set_capacity(a.cache)
    while sim.tick < a.record_from:
        sim.step()
    router = sim.router
    head = _header(router, {"tick_from": int(sim.tick) + 1, "tick_to": int(a.to_tick), "seed": int(sim.seed),
                            "map": sim.cfg.county.get("map"), "map_hash": map_hash(sim.cfg.county.get("map")),
                            "config_hash": config_hash(sim.cfg), "source": source,
                            "clock_note": "tick t is t*5 minutes after 20:00 on day 0; midnight is tick 48; elapsed day = t/288"})
    graph = graph_arrays(router)
    rec = start_recording(router)
    tick_ms = []
    try:
        while sim.tick < a.to_tick:
            rec.tick(sim.tick + 1)                   # the calls of the step that ends at this tick
            t = time.perf_counter()
            sim.step()
            tick_ms.append((int(sim.tick), round((time.perf_counter() - t) * 1000, 1)))
    finally:
        rec.close()
    arrs = rec.arrays()
    head["engine_tick_ms"] = tick_ms[-50:]
    head["n_ops"] = len(rec.rows)
    head["day_of_last_tick"] = int(sim.day)
    head["clock_of_last_tick"] = sim.clock_str()
    zsfx.write(a.out, head, {**graph, **arrs})
    k = arrs["op"]
    print(f"{a.out}: {len(k)} ops ({int((k == 0).sum())} paths, {int((k == 1).sum())} distances, {int((k == 2).sum())} closures), "
          f"{int(arrs['searches'].sum())} searches, ticks {head['tick_from']}..{head['tick_to']} ({sim.clock_str()})")


# ------------------------------------------------------------ hand-built edge cases
class GraphWorld:
    """Just what Router reads from a World."""

    def __init__(self, xs, ys, edges):
        self.node_x = np.asarray(xs, np.float32)
        self.node_y = np.asarray(ys, np.float32)
        e = np.asarray(edges, np.float64).reshape(-1, 4)       # u, v, length, speed
        self.e_u = e[:, 0].astype(np.int32)
        self.e_v = e[:, 1].astype(np.int32)
        self.e_len = e[:, 2].astype(np.float32)
        self.e_speed = e[:, 3].astype(np.float32)
        self.n_nodes = len(self.node_x)
        self.n_edges = len(self.e_u)


def _both_ways(edges):
    out = []
    for u, v, L, s in edges:
        out += [(u, v, L, s), (v, u, L, s)]
    return out


def case_graphs():
    """name -> (world, script). A script is a list of ("path"|"dist", src, dest, drive[, max_nodes]),
    ("block", edge, flag) or ("cap", n). Each runs under several cache sizes."""
    cases = {}
    # 1. a 6 x 6 grid, every street 100 m at 10 m/s: equal costs everywhere (ties decide the path)
    n = 6
    xs = [100.0 * (i % n) for i in range(n * n)]
    ys = [100.0 * (i // n) for i in range(n * n)]
    edges = []
    for i in range(n * n):
        if i % n < n - 1:
            edges.append((i, i + 1, 100.0, 10.0))
        if i // n < n - 1:
            edges.append((i, i + n, 100.0, 10.0))
    script = []
    rng = np.random.default_rng(1)
    for _ in range(120):
        s, d = (int(x) for x in rng.integers(0, n * n, 2))
        script.append(("path" if rng.random() < 0.7 else "dist", s, d, bool(rng.random() < 0.5)))
    script += [("path", 0, 35, True), ("path", 35, 0, False), ("path", 7, 7, True), ("dist", 7, 7, False)]
    cases["grid_ties"] = (GraphWorld(xs, ys, _both_ways(edges)), script)

    # 2. duplicates (summed by scipy's CSR), a zero-length street, a self loop, a one-way street,
    #    an island no road reaches, and a node with no streets at all
    xs = [0, 100, 200, 300, 400, 500, 600, 5000]
    ys = [0, 0, 0, 0, 0, 0, 0, 5000]
    edges = [(0, 1, 100, 10), (1, 0, 100, 10), (1, 2, 50, 10), (1, 2, 30, 10), (1, 2, 20, 5), (2, 1, 100, 10),
             (2, 3, 0.0, 10), (3, 2, 0.0, 10), (3, 3, 10, 10), (3, 4, 100, 10),     # 3 -> 4 one way
             (5, 6, 100, 10), (6, 5, 100, 10)]                                     # 5-6 an island; 7 alone
    script = [(k, s, d, dr) for s in range(8) for d in range(8) for dr in (True, False) for k in ("path", "dist")]
    cases["dups_zero_oneway"] = (GraphWorld(xs, ys, edges), script)

    # 3. closures: a ring with a short way and a long way round; close the short way, ask, close the
    #    long way too (only blocked roads left: driving says None, walking doesn't care), reopen
    k = 12
    xs = [1000 * math.cos(2 * math.pi * i / k) for i in range(k)]
    ys = [1000 * math.sin(2 * math.pi * i / k) for i in range(k)]
    edges = _both_ways([(i, (i + 1) % k, 520.0, 15.0) for i in range(k)])
    asks = [(s, d, dr) for s, d in ((0, 1), (1, 0), (0, 6), (3, 9), (0, 11)) for dr in (True, False)]
    script = [("path", *x) for x in asks] + [("dist", *x) for x in asks]
    script += [("block", 0, 1), ("block", 1, 1)] + [("path", *x) for x in asks] + [("dist", *x) for x in asks]
    script += [("block", 2 * 6, 1), ("block", 2 * 6 + 1, 1)] + [("path", *x) for x in asks] + [("dist", *x) for x in asks]
    script += [("block", 0, 1)]                                           # already closed: no change
    script += [("block", 0, 0), ("block", 1, 0)] + [("path", *x) for x in asks] + [("dist", *x) for x in asks]
    script += [("block", 2 * 6, 0), ("block", 2 * 6 + 1, 0)] + [("path", *x) for x in asks]
    cases["closures"] = (GraphWorld(xs, ys, edges), script)

    # 4. walking searches cut short: a winding road whose ends are close as the crow flies (the
    #    3 km / 3 x crow limit misses, the search runs again over the whole map), then a second,
    #    farther walker into a destination whose cut-short tree is cached
    m = 60
    xs = [400.0 * math.cos(math.pi * i / (m - 1)) for i in range(m)]
    ys = [200.0 * math.sin(math.pi * i / (m - 1)) * (1 + (i % 2)) for i in range(m)]
    edges = _both_ways([(i, i + 1, 150.0, 12.0) for i in range(m - 1)])
    xs += [-450.0, 450.0]
    ys += [0.0, 0.0]
    edges += _both_ways([(m, m - 1, 60.0, 12.0), (m + 1, 0, 60.0, 12.0)])
    script = [("dist", 1, 0, False), ("path", 10, 0, False), ("path", m - 1, 0, False), ("dist", m - 1, 0, False),
              ("path", 30, 0, False), ("path", 5, 0, False), ("path", m, m + 1, False), ("dist", m + 1, m, False),
              ("path", 2, 0, False), ("path", m - 2, 0, False), ("dist", m - 1, 0, True), ("path", m, 0, True)]
    cases["walk_reach"] = (GraphWorld(xs, ys, edges), script)

    # 5. a road longer than a path may be (4,000 nodes): None, and the limit passed explicitly
    m = 4100
    xs = [float(i) for i in range(m)]
    ys = [0.0] * m
    # one way along the chain (two ways for the first 60 nodes) keeps the fixture small
    edges = [(i, i + 1, 1.0, 10.0) for i in range(m - 1)] + [(i + 1, i, 1.0, 10.0) for i in range(60)]
    script = [("path", 0, m - 1, True), ("path", 0, 3998, True), ("path", 0, 3999, True), ("path", 0, 4000, False),
              ("path", 0, 50, True, 51), ("path", 0, 50, True, 50), ("path", 10, 0, False, 5), ("dist", 0, m - 1, True)]
    cases["max_nodes"] = (GraphWorld(xs, ys, edges), script)
    return cases


def run_script(world, script, cache: int):
    from zombiesim.world import Router
    router = Router(world, cache)
    graph = graph_arrays(router)
    head = _header(router, {"tick_from": None, "tick_to": None, "seed": None, "map": None, "map_hash": None, "config_hash": None})
    rec = start_recording(router)
    try:
        for step in script:
            kind = step[0]
            if kind == "path":
                router.path(step[1], step[2], step[3], *(step[4:] or ()))
            elif kind == "dist":
                router.distance(step[1], step[2], step[3])
            elif kind == "block":
                router.set_blocked(step[1], bool(step[2]))
            elif kind == "cap":
                router.set_capacity(step[1])
    finally:
        rec.close()
    arrs = rec.arrays()
    head["n_ops"] = len(rec.rows)
    return head, {**graph, **arrs}


def cmd_cases(a):
    out = Path(a.out)
    for name, (world, script) in case_graphs().items():
        for cache in a.caches:
            head, arrs = run_script(world, script, cache)
            head["case"] = name
            p = zsfx.write(out / f"{name}_c{cache}.zsfx", head, arrs)
            print(f"{p}: {head['n_ops']} ops, {int(arrs['searches'].sum())} searches")


VOLATILE = {"created", "source_sha", "source_dirty", "numpy", "scipy", "python", "arrays"}


def cmd_check(a):
    """Regenerate the edge-case fixtures and compare them with the files in --dir: every array
    exactly, and the header apart from provenance (when and by what they were made)."""
    d = Path(a.dir)
    bad, n = 0, 0
    for name, (world, script) in case_graphs().items():
        for cache in a.caches:
            p = d / f"{name}_c{cache}.zsfx"
            head, arrs = run_script(world, script, cache)
            head["case"] = name
            if not p.exists():
                print(f"MISSING {p}")
                bad += 1
                continue
            h0, a0 = zsfx.read(p)
            n += 1
            diffs = [k for k in sorted(set(head) | set(h0)) if k not in VOLATILE and head.get(k) != h0.get(k)]
            for k in sorted(set(arrs) | set(a0)):
                x, y = np.asarray(arrs.get(k)), a0.get(k)
                if y is None or x.dtype.kind == "b" and y.dtype != np.uint8 or x.shape != y.shape or \
                        x.astype(y.dtype).tobytes() != y.tobytes():
                    diffs.append(k)
            if diffs:
                bad += 1
                print(f"DIFFERS {p}: {', '.join(diffs)}")
    print(f"{n} fixtures regenerated, {bad} differ or missing")
    return 1 if bad else 0


def cmd_compare(a):
    """Compare another engine's answers (zsim replay --answers) with the fixture's, call by call."""
    head, fx = zsfx.read(a.fixture)
    h2, an = zsfx.read(a.answers)
    op = fx["op"]
    if len(an["op"]) != len(op) or not np.array_equal(an["op"], op):
        print("the answers are for a different list of calls")
        return 2
    calls = np.flatnonzero(op <= OP_DISTANCE)
    unanswered = calls[an["answered"][calls] == 0]
    first, n_diff = None, 0
    for k in calls:
        if op[k] == OP_PATH:
            want = None if fx["path_len"][k] < 0 else fx["path_nodes"][fx["path_off"][k]:fx["path_off"][k] + fx["path_len"][k]].tolist()
            got = None if an["path_len"][k] < 0 else an["path_nodes"][an["path_off"][k]:an["path_off"][k] + an["path_len"][k]].tolist()
            same = want == got
        else:
            want, got = float(fx["dist"][k]), float(an["dist"][k])
            same = fx["dist"][k].tobytes() == an["dist"][k].tobytes()
        if not same:
            n_diff += 1
            if first is None:
                tick = int(fx["a"][np.flatnonzero(op[:k] == OP_TICK)[-1]]) if (op[:k] == OP_TICK).any() else None
                first = {"op": int(k), "tick": tick, "kind": "path" if op[k] == OP_PATH else "distance", "src": int(fx["a"][k]),
                         "dest": int(fx["b"][k]), "drive": bool(fx["drive"][k]), "want": want, "got": got}
    print(json.dumps({"fixture": str(a.fixture), "answers": str(a.answers), "engine": h2.get("engine"), "calls": len(calls),
                      "unanswered": len(unanswered), "differ": n_diff, "first_mismatch": first}, default=str))
    return 1 if n_diff or len(unanswered) else 0


# ------------------------------------------------------------ replay in Python
def replay(head, arrs, cache: int, from_tick: int | None = None, check=True) -> dict:
    """A fresh Router over the fixture's graph answers the fixture's calls; returns timings and
    whether every answer matched."""
    from zombiesim import world as world_mod
    from zombiesim.world import Router
    w = GraphWorld([], [], [])
    w.node_x, w.node_y = arrs["node_x"], arrs["node_y"]
    w.e_u, w.e_v, w.e_len, w.e_speed = arrs["e_u"], arrs["e_v"], arrs["e_len"], arrs["e_speed"]
    w.n_nodes, w.n_edges = len(w.node_x), len(w.e_u)
    t0 = time.perf_counter()
    r = Router(w, cache)
    if arrs["blocked0"].any():
        r.blocked = arrs["blocked0"].astype(bool).copy()
        r._build()
    build_s = time.perf_counter() - t0
    real = world_mod.dijkstra
    n_search = [0]

    def dij(*x, **k):
        n_search[0] += 1
        return real(*x, **k)
    world_mod.dijkstra = dij
    op, A, B, D, M = arrs["op"], arrs["a"], arrs["b"], arrs["drive"], arrs["max_nodes"]
    dist, off, plen, nodes = arrs["dist"], arrs["path_off"], arrs["path_len"], arrs["path_nodes"]
    start = 0
    if from_tick is not None:
        # a cold start at that tick: the roads as they were then (closures before it applied), no trees
        start = int(np.flatnonzero((op == OP_TICK) & (A == from_tick))[0])
        for k in np.flatnonzero(op[:start] == OP_BLOCK):
            r.set_blocked(int(A[k]), bool(B[k]))
    # per-call search counts are only comparable from the trace's start at its recorded cache size
    check_searches = check and start == 0 and cache == int(head["cache_capacity"])
    rec_searches = arrs["searches"]
    per_tick, cur, t_tick = [], None, time.perf_counter()
    first, first_search, n_calls, searches = None, None, 0, 0
    t_all, c_all = time.perf_counter(), time.process_time()
    try:
        for k in range(start, len(op)):
            o = op[k]
            if o == OP_TICK:
                now = time.perf_counter()
                if cur is not None:
                    per_tick.append((cur, (now - t_tick) * 1000))
                cur, t_tick = int(A[k]), now
                continue
            s0 = n_search[0]
            if o == OP_PATH:
                got = r.path(int(A[k]), int(B[k]), bool(D[k]), int(M[k]))
                n_calls += 1
                if check and first is None:
                    want = None if plen[k] < 0 else nodes[off[k]:off[k] + plen[k]].tolist()
                    if got != want:
                        first = {"op": k, "tick": cur, "kind": "path", "src": int(A[k]), "dest": int(B[k]), "drive": bool(D[k]), "want": want, "got": got}
            elif o == OP_DISTANCE:
                got = r.distance(int(A[k]), int(B[k]), bool(D[k]))
                n_calls += 1
                if check and first is None and not (np.float32(got) == dist[k] or (math.isinf(got) and math.isinf(dist[k]))):
                    first = {"op": k, "tick": cur, "kind": "distance", "src": int(A[k]), "dest": int(B[k]), "want": float(dist[k]), "got": got}
            elif o == OP_BLOCK:
                r.set_blocked(int(A[k]), bool(B[k]))
            elif o == OP_CAPACITY:
                r.set_capacity(int(A[k]))
            ran = n_search[0] - s0
            searches += ran
            if check_searches and first_search is None and o in (OP_PATH, OP_DISTANCE) and ran != rec_searches[k]:
                first_search = {"op": k, "tick": cur, "kind": "path" if o == OP_PATH else "distance", "src": int(A[k]),
                                "dest": int(B[k]), "drive": bool(D[k]), "recorded": int(rec_searches[k]), "replayed": ran}
    finally:
        world_mod.dijkstra = real
    total, cpu = time.perf_counter() - t_all, time.process_time() - c_all
    if cur is not None:
        per_tick.append((cur, (time.perf_counter() - t_tick) * 1000))
    return {"calls": n_calls, "searches": searches, "seconds": round(total, 4), "cpu_s": round(cpu, 4), "build_s": round(build_s, 4),
            "first_mismatch": first, "search_counts_checked": check_searches, "first_search_count_mismatch": first_search,
            "per_tick_ms": per_tick, "searches_recorded": int(arrs["searches"][start:].sum())}


def cmd_replay(a):
    import resource
    t0 = time.perf_counter()
    head, arrs = zsfx.read(a.fixture)
    parse_s = time.perf_counter() - t0
    if a.cache is None:
        a.cache = int(head["cache_capacity"])
    runs = []
    for i in range(a.repeat):
        r = replay(head, arrs, a.cache, a.from_tick, check=(i == 0))
        runs.append(r)
        print(f"run {i + 1}: {r['calls']} calls, {r['searches']} searches (recorded {r['searches_recorded']}), "
              f"{r['seconds']} s" + ("" if i else f"; answers {'all match' if r['first_mismatch'] is None else 'DIFFER'}"))
    r0 = runs[0]
    if r0["first_mismatch"]:
        print("first answer mismatch: " + json.dumps(r0["first_mismatch"], default=str))
    if r0["search_counts_checked"]:
        sm = r0["first_search_count_mismatch"]
        print("search counts per call: " + ("all match" if sm is None else "DIFFER, first: " + json.dumps(sm)))
    else:
        print("search counts per call: not compared (only from the trace's start at its recorded cache size, "
              f"{head['cache_capacity']} trees)")
    out = {"fixture": str(a.fixture), "cache": a.cache, "from_tick": a.from_tick, "engine": "python", **provenance(),
           "seconds": [r["seconds"] for r in runs], "cpu_s": [r["cpu_s"] for r in runs], "calls": runs[0]["calls"],
           "searches": runs[0]["searches"], "searches_recorded": runs[0]["searches_recorded"], "parse_s": round(parse_s, 4),
           "build_s": [r["build_s"] for r in runs], "first_mismatch": r0["first_mismatch"],
           "answers_match": r0["first_mismatch"] is None, "search_counts_checked": r0["search_counts_checked"],
           "search_counts_match": (r0["first_search_count_mismatch"] is None) if r0["search_counts_checked"] else None,
           "first_search_count_mismatch": r0["first_search_count_mismatch"],
           "peak_rss_mib": resource.getrusage(resource.RUSAGE_SELF).ru_maxrss / 1024,
           "per_tick_ms": [(t, round(ms, 2)) for t, ms in runs[-1]["per_tick_ms"]]}
    if a.json:
        Path(a.json).write_text(json.dumps(out, indent=1, default=str))
    return 1 if r0["first_mismatch"] or r0["first_search_count_mismatch"] else 0


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="cmd", required=True)
    t = sub.add_parser("trace")
    t.add_argument("--checkpoint")
    t.add_argument("-c", "--config", default=None)
    t.add_argument("--seed", type=int, default=1)
    t.add_argument("-s", "--set", action="append")
    t.add_argument("--cache", type=int, default=None, help="router cache size while recording (default: the run's)")
    t.add_argument("--record-from", type=int, default=0, help="step without recording up to this tick")
    t.add_argument("--to-tick", type=int, required=True)
    t.add_argument("-o", "--out", required=True)
    c = sub.add_parser("cases")
    c.add_argument("-o", "--out", required=True)
    c.add_argument("--caches", type=int, nargs="+", default=[0, 1, 150, 2500])
    r = sub.add_parser("replay")
    r.add_argument("fixture")
    r.add_argument("--cache", type=int, default=None, help="router cache size (default: the fixture's)")
    r.add_argument("--from-tick", type=int, default=None)
    r.add_argument("--repeat", type=int, default=1)
    r.add_argument("--json", default=None)
    k = sub.add_parser("check", help="regenerate the edge cases and compare with the committed files")
    k.add_argument("--dir", default=str(ROOT / "tests" / "phase3" / "routing"))
    k.add_argument("--caches", type=int, nargs="+", default=[0, 1, 150, 2500])
    m = sub.add_parser("compare", help="compare another engine's answers with a fixture's")
    m.add_argument("fixture")
    m.add_argument("answers")
    a = ap.parse_args(argv)
    cmds = {"trace": cmd_trace, "cases": cmd_cases, "replay": cmd_replay, "check": cmd_check, "compare": cmd_compare}
    return cmds[a.cmd](a) or 0


if __name__ == "__main__":
    sys.exit(main())
