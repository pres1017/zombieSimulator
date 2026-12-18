"""Tick-zero snapshots from the Python engine (Phase 3, Milestone B1).

    python tools/phase3/export_state.py export  --scenario small -o /tmp/small.zsfx [--engine ../ctl]
    python tools/phase3/export_state.py restore /tmp/small.zsfx [--steps 24]   # rebuild a Sim from it and check
    python tools/phase3/export_state.py inventory --check                     # CI: every field is classified
    python tools/phase3/export_state.py inventory --update                    # add newly found fields as '?'

The snapshot is taken where the constructor ends: after `_seed_outbreak()` and `_recount_occupancy()`,
before any `step()`. The run is headless (no output folder, quiet), so the output sinks hold nothing.
The events the constructor logs ("start", and "strain" when a strain is drawn) are captured as the
lines the event log would have written, by letting the log's own `ev` format them into a scratch
buffer. Exporting reads the sim and its generators without changing them (tests/test_phase3_state.py).

`--engine` names the checkout whose zombiesim is exported (the control); the tooling SHA and the
engine SHA and module path are both recorded in the snapshot's provenance.
"""
from __future__ import annotations

import argparse
import copy
import hashlib
import json
import os
import platform
import sys
import time
from contextlib import contextmanager
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
import tickzero as tz  # noqa: E402
import zsfx  # noqa: E402

TOGGLES = ["recovery.enabled", "supplies.enabled", "stealth.enabled", "stealth.evade.enabled", "news.enabled",
           "scout.enabled", "watch.enabled", "watch_turn.enabled", "arms.nerves.enabled", "specials.enabled",
           "specials.body.enabled", "scarcity.enabled", "mood.enabled", "rule.enabled", "know.enabled",
           "refuge.enabled", "interiors.enabled", "shelter.enabled", "mind.enabled"]

# The constructor's branches: the small county as it ships, then with each optional part switched the
# other way, and the two maps. Every field any of them holds is in the inventory.
SCENARIOS = {
    "small": ("configs/small.yaml", []),
    "small-nostrain": ("configs/small.yaml", ["strain.enabled=false"]),
    "small-nooutbreak": ("configs/small.yaml", ["run.outbreak=false", "strain.enabled=false"]),
    "small-off": ("configs/small.yaml", [f"{k}=false" for k in TOGGLES] + ["strain.enabled=false"]),
    "small-restore": ("configs/small.yaml", ["restore.on=true", "county.lake_refuge=false"]),
    "east": ("configs/navarro_east.yaml", []),
    "east-nolake": ("configs/navarro_east.yaml", ["county.lake_refuge=false"]),
    "county": ("configs/navarro.yaml", []),
}
INFER_SCENARIOS = ["small", "small-nostrain", "small-nooutbreak", "small-off", "small-restore", "east", "east-nolake", "county"]


@contextmanager
def _cwd(path):
    old = os.getcwd()
    os.chdir(path)
    try:
        yield
    finally:
        os.chdir(old)


def build(engine=None, scenario="small", config=None, overrides=()):
    """Construct the sim headless and return (sim, capture). The capture holds the config before and
    after the strain is drawn, the constructor's events, and the engine's provenance."""
    prov = tz.use_engine(engine)
    from zombiesim.config import load_config
    from zombiesim.events import EventLog
    from zombiesim.sim import Sim
    if config is None:
        config, base = SCENARIOS[scenario]
        overrides = list(base) + list(overrides)
    root = Path(prov["engine_module"]).parents[1]
    lines: list[str] = []
    orig = EventLog.ev

    def ev(self, _k, **kw):
        # the log's own formatting, into a scratch buffer; everything the call changes is put back
        if self._f is not None:
            return orig(self, _k, **kw)
        keep = (self._buf, self._t0, self._t1, self._ne)
        self._buf, self._f = [], _NoFile
        try:
            orig(self, _k, **kw)
            lines.extend(self._buf)
        finally:
            self._f = None
            self._buf, self._t0, self._t1, self._ne = keep
    with _cwd(root):
        cfg = load_config(config, list(overrides))
        before = tz.cfg_to_json(cfg)
        EventLog.ev = ev
        try:
            t0 = time.time()
            sim = Sim(cfg, out_dir=None, verbose=False)
            secs = time.time() - t0
        finally:
            EventLog.ev = orig
    cap = {"scenario": scenario, "config_path": config, "overrides": list(overrides), "config_before": before,
           "config_after": tz.cfg_to_json(sim.cfg), "events": lines, "construct_s": round(secs, 3), **prov}
    return sim, cap


class _NoFile:
    """Stands in for the log's open file while its ev formats a line (ev only checks it is there)."""


# ============================================================================ snapshot

def map_hashes(sim, cap) -> dict:
    """SHA-256 of the map files the world was loaded from (empty for a generated world)."""
    c = json.loads(cap["config_after"])
    county = c.get("county", {})
    if county.get("source") != "map":
        return {}
    root = Path(cap["engine_module"]).parents[1]
    d = (root / county["map"]).resolve()
    return {p.name: hashlib.sha256(p.read_bytes()).hexdigest() for p in sorted(d.iterdir()) if p.is_file()}


# Fields that start as the same array as another and get their own at the first full
# Sim._recount_zombies (the undead stage): absent from a snapshot while still the alias.
ALIAS_UNTIL_RECOUNT = {"sim.z_near": "sim.z_cnt3", "sim.z_far": "sim.z_cnt3"}


def snapshot_values(sim, fields) -> tuple[dict, dict]:
    """{path: value} for every stored field, and {path: class} of the objects; raises on anything the
    inventory does not cover, or does not cover the way the sim holds it."""
    rows, classes = tz.walk(sim)
    # z_near and z_far are the very array z_cnt3 until the first full recount: absent from the file
    # while they are, their own field after
    rows = [r for r in rows if not (r[1] == "alias" and ALIAS_UNTIL_RECOUNT.get(r[0]) == r[2])]
    inv = {f.path: f for f in fields}
    problems = check_rows(rows, classes, inv)
    if problems:
        raise tz.SchemaError("the inventory does not match the sim:\n  " + "\n  ".join(problems[:40]))
    vals = {p: v for p, what, v in rows if not _covered(p, inv) and what == "value" and inv[p].kind == "stored"}
    others = [p for p, what, v in rows if not _covered(p, inv) and inv[p].kind != "stored"]
    classes = {p: c for p, c in classes.items() if p == "sim" or p in inv and inv[p].kind == "object"}
    return vals, classes, others


def _covered(p, inv) -> bool:
    """Inside an object the inventory keeps whole (transient or rebuilt): its parts need no rows."""
    while "." in p:
        p = p.rpartition(".")[0]
        f = inv.get(p)
        if f is not None and f.kind in ("transient", "rebuilt"):
            return True
    return False


def check_rows(rows, classes, inv) -> list[str]:
    problems = []
    for p, what, v in rows:
        if _covered(p, inv):
            continue
        f = inv.get(p)
        if f is None:
            problems.append(f"{p}: not in the inventory (found {what} {type(v).__name__})")
            continue
        if what == "object" and f.kind in ("transient", "rebuilt"):
            continue
        if what == "object":
            if f.kind != "object" or f.type != f"obj<{classes[p]}>":
                problems.append(f"{p}: an object of {classes[p]}, inventory says {f.kind} {f.type}")
        elif what == "alias":
            if ALIAS_UNTIL_RECOUNT.get(p) == v and f.kind == "stored":
                continue                    # not yet recounted: absent from a snapshot until it is
            if f.kind != "alias" or f.type != f"alias<{v}>":
                problems.append(f"{p}: the same object as {v}, inventory says {f.kind} {f.type}")
        elif f.kind in ("stored", "rebuilt", "transient", "unsupported"):
            if f.kind == "stored":
                try:
                    tz.conforms(v, f.t, p)
                except tz.SchemaError as e:
                    problems.append(str(e))
        else:
            problems.append(f"{p}: a value, inventory says {f.kind}")
    found = {p for p, _, _ in rows}
    for p, f in inv.items():
        if p not in found and f.presence == "always":
            problems.append(f"{p}: inventory says always present, the sim has no such field")
    return problems


def check_shapes(vals, fields) -> list[str]:
    """Each array's extents against the inventory's shape column ([sim.H.n], [sim.Z.cap,6], ...)."""
    probs = []
    for f in fields:
        if f.kind != "stored" or not f.shape or f.path not in vals:
            continue
        v = vals[f.path]
        if v is None:
            continue
        try:
            want = eval_shape(f.shape, vals)
        except (KeyError, ValueError, TypeError) as e:
            probs.append(f"{f.path}: shape {f.shape} cannot be evaluated ({e!r})")
            continue
        got = list(v.shape) if isinstance(v, np.ndarray) else [len(v)]
        if got != want:
            probs.append(f"{f.path}: shape {got}, inventory says {f.shape} = {want}")
    return probs


def eval_shape(expr: str, vals) -> list[int]:
    out = []
    for d in expr.strip("[]").split(","):
        prod = 1
        for term in d.split("*"):
            term = term.strip()
            if term.startswith("#"):
                prod *= len(vals[term[1:]])          # the length of another field
            else:
                prod *= int(term) if term.lstrip("-").isdigit() else int(vals[term])
        out.append(prod)
    return out


REF_COUNTS = {"building": "sim.world.n_b", "person": "sim.H.n", "zslot": "sim.Z.cap", "vehicle": "sim.V.n",
              "node": "sim.world.n_nodes", "edge": "sim.world.n_edges",
              "household": "#sim.H.hh_members"}     # '#': the length of that list (one entry per household)


def check_refs(vals, fields) -> list[str]:
    """Values of reference fields (ids of people, buildings, ...) in range, or one of the listed sentinels."""
    probs = []
    for f in fields:
        if f.kind != "stored" or not f.ref or f.path not in vals:
            continue
        target, *sent = f.ref.split(",")
        src = REF_COUNTS[target]
        n = len(vals[src[1:]]) if src.startswith("#") else int(vals[src])
        sent = [int(s) for s in sent]
        a = _ints(vals[f.path])
        bad = ~(((a >= 0) & (a < n)) | np.isin(a, sent))
        if bad.any():
            i = int(np.flatnonzero(bad)[0])
            probs.append(f"{f.path}[{i}] = {a[i]}: not a {target} (0..{n - 1})" + (f" or one of {sent}" if sent else ""))
    return probs


def _ints(v) -> np.ndarray:
    """Every integer in a value (an array, or ints nested in lists, tuples and sets)."""
    if isinstance(v, np.ndarray):
        return v.reshape(-1).astype(np.int64)
    if isinstance(v, (list, tuple, set, frozenset)):
        parts = [_ints(x) for x in v]
        return np.concatenate(parts) if parts else np.zeros(0, np.int64)
    if v is None:
        return np.zeros(0, np.int64)
    return np.array([int(v)], np.int64)


def export(sim, cap, out, fields=None, tooling_sha=None) -> dict:
    fields = fields or tz.load_inventory()
    vals, classes, others = snapshot_values(sim, fields)
    probs = check_shapes(vals, fields) + check_refs(vals, fields)
    if probs:
        raise tz.SchemaError("the sim breaks the inventory's rules:\n  " + "\n  ".join(probs[:40]))
    arrays: dict = {}
    for f in fields:
        if f.path in vals:
            tz.encode([vals[f.path]], f.t, f.path, arrays)
    present = [f.path for f in fields if f.kind == "stored" and f.path in vals]
    header = {
        "schema": tz.SCHEMA, "schema_version": tz.SCHEMA_VERSION, "schema_hash": tz.schema_hash(fields),
        "seed": int(sim.seed), "tick": int(sim.tick),
        "config_before": cap["config_before"], "config_after": cap["config_after"],
        "strain": json.dumps(sim.strain, separators=(",", ":")) if sim.strain is not None else None,
        "events": cap["events"], "map_sha256": map_hashes(sim, cap),
        "fields": present,
        "others": others,                       # the alias, object, rebuilt and transient fields this sim has
        "classes": {p: c for p, c in classes.items()},
        "provenance": {
            "scenario": cap["scenario"], "config_path": cap["config_path"], "overrides": cap["overrides"],
            "engine_module": cap["engine_module"], "engine_sha": cap["engine_sha"], "engine_dirty": cap["engine_dirty"],
            "tooling_sha": tooling_sha or tz.git_sha(tz.ROOT),
            "python": platform.python_version(), "numpy": np.__version__, "scipy": _scipy_version(),
            "machine": platform.machine(), "construct_s": cap["construct_s"],
            **cap.get("provenance_extra", {}),  # e.g. a stage harness's partial_ticks (c1_python.py)
        },
    }
    zsfx.write(out, header, arrays, bool_as_u1=False)
    return header


def _scipy_version():
    import scipy
    return scipy.__version__


# ============================================================================ restore (Python)

def read_snapshot(path, fields=None, cfg_wrap=None) -> tuple[dict, dict]:
    """(header, {path: value}) with every stored field decoded to the exact Python types.
    Refuses another schema or version, a different field table, and any column left unread."""
    head, arrays = zsfx.read(path)
    fields = fields or tz.load_inventory()
    if head.get("schema") != tz.SCHEMA or head.get("schema_version") != tz.SCHEMA_VERSION:
        raise tz.SchemaError(f"{path}: schema {head.get('schema')!r} v{head.get('schema_version')}, "
                             f"this reader knows {tz.SCHEMA!r} v{tz.SCHEMA_VERSION}")
    if not tz.accepts_hash(head.get("schema_hash"), head.get("fields", []), fields):
        raise tz.SchemaError(f"{path}: written for another field table (schema_hash differs)")
    inv = {f.path: f for f in fields}
    cols = tz.Columns(arrays)
    vals = {}
    for p in head["fields"]:
        f = inv.get(p)
        if f is None or f.kind != "stored":
            raise tz.SchemaError(f"{path}: field {p} is not a stored field of this schema")
        vals[p] = tz.decode(cols, f.t, p, 1, cfg_wrap)[0]
    missing = [f.path for f in fields if f.kind == "stored" and f.presence == "always" and f.path not in vals]
    if missing:
        raise tz.SchemaError(f"{path}: missing fields {missing[:5]}")
    if cols.unused():
        raise tz.SchemaError(f"{path}: columns no field reads: {cols.unused()[:5]}")
    probs = check_shapes(vals, fields) + check_refs(vals, fields)   # the rules export holds the sim to
    if probs:
        raise tz.SchemaError(f"{path}: breaks the inventory's rules:\n  " + "\n  ".join(probs[:20]))
    return head, vals


def restore(path, engine=None, fields=None):
    """A live Sim rebuilt from a snapshot alone: stored fields set, aliases tied, derived indexes rebuilt
    by the engine's own rules (World/Router __setstate__, the supply trees as Supplies builds them),
    sinks made headless."""
    tz.use_engine(engine)
    import importlib
    from zombiesim.config import Cfg
    fields = fields or tz.load_inventory()
    head, vals = read_snapshot(path, fields, Cfg.wrap)
    objs = {}
    for p, cls in head["classes"].items():
        mod, _, name = cls.rpartition(".")
        k = getattr(importlib.import_module(mod), name)
        objs[p] = k.__new__(k)
    present = set(head["fields"])
    for f in fields:
        if f.path == "sim" or f.path not in present and f.kind == "stored":
            continue
        parent, _, attr = f.path.rpartition(".")
        if parent not in objs:
            continue
        if f.kind == "object":
            if f.path in objs:
                setattr(objs[parent], attr, objs[f.path])
        elif f.kind == "stored":
            setattr(objs[parent], attr, vals[f.path])
    for p, target in ALIAS_UNTIL_RECOUNT.items():     # not yet recounted: still the same array
        if p not in present:
            parent, _, attr = p.rpartition(".")
            setattr(objs[parent], attr, _resolve(objs, vals, target))
    others = set(head["others"])
    for f in fields:                        # aliases once everything they can point at is there
        if f.kind == "alias" and f.path in others:
            parent, _, attr = f.path.rpartition(".")
            setattr(objs[parent], attr, _resolve(objs, vals, f.type[6:-1]))
    sim = objs["sim"]
    for f in fields:                        # rebuilt and transient fields, in inventory order
        if f.kind in ("rebuilt", "transient") and f.path in others:
            REBUILD[f.init](sim, objs, f)
    return head, sim


def _resolve(objs, vals, target):
    if "[" in target:
        base, rest = target.split("[", 1)
        v = _resolve(objs, vals, base)
        for k in rest.rstrip("]").split("]["):
            v = v[json.loads(k.replace("'", '"'))]
        return v
    if target in objs:
        return objs[target]
    if target in vals:
        return vals[target]
    raise tz.SchemaError(f"alias target {target} not restored")


def _setter(value_fn):
    def go(sim, objs, f):
        parent, _, attr = f.path.rpartition(".")
        setattr(objs[parent], attr, value_fn(sim, objs, f))
    return go


def _world_derived(sim, objs, f):
    w = objs[f.path.rpartition(".")[0]]
    if "edge_of" not in w.__dict__:           # once for all of World.DERIVED
        state = dict(w.__dict__)
        w.__dict__.clear()
        type(w).__setstate__(w, state)


def _router_graphs(sim, objs, f):
    r = objs[f.path.rpartition(".")[0]]
    if "g_drive_rev" not in r.__dict__:
        state = dict(r.__dict__)
        r.__dict__.clear()
        type(r).__setstate__(r, state)


def _supply_tree(sim, objs, f):
    from scipy.spatial import cKDTree
    s = objs[f.path.rpartition(".")[0]]
    wb = sim.world.b
    ids = s.shops if f.path.endswith("shop_tree") else s.pharm
    return cKDTree(np.column_stack([wb["x"][ids], wb["y"][ids]])) if len(ids) else None


def _walls_tree(sim, objs, f):
    from scipy.spatial import cKDTree
    w = objs[f.path.rpartition(".")[0]]
    return cKDTree(np.column_stack([w.cx, w.cy]))


def _snapshots(sim, objs, f):
    from zombiesim.events import Snapshots
    return Snapshots(sim.out_dir, int(sim.cfg.run.snapshot_every_ticks), sim.live_every)


def _log_sinks(sim, objs, f):
    from zombiesim.events import EventLog
    log = objs[f.path.rpartition(".")[0]]
    attr = f.path.rpartition(".")[2]
    fresh = EventLog(None, lambda: sim.tick)
    return getattr(fresh, attr)


REBUILD = {
    "World.__setstate__": _world_derived,
    "Router.__setstate__": _router_graphs,
    "Supplies: cKDTree over the buildings": _setter(_supply_tree),
    "Walls: cKDTree over the building centres": _setter(_walls_tree),
    "Snapshots(out_dir, every, live_every)": _setter(_snapshots),
    "EventLog(None, clock)": _setter(_log_sinks),
    "lambda: sim.tick": _setter(lambda sim, o, f: (lambda: sim.tick)),
    "None": _setter(lambda sim, o, f: None),
    "False": _setter(lambda sim, o, f: False),
    "time.time()": _setter(lambda sim, o, f: time.time()),
}


# ============================================================================ inventory upkeep

def scan(engine, scenarios) -> tuple[dict, dict, dict]:
    """{path: inferred type, unified over the scenarios}, {path: 'object'/'alias' rows}, {path: set of scenarios}."""
    types, special, where = {}, {}, {}
    order = []
    for sc in scenarios:
        sim, cap = build(engine, sc)
        rows, classes = tz.walk(sim)
        shared = tz.shared_memory(rows)
        if shared:
            raise tz.SchemaError(f"{sc}: arrays that share memory: {shared[:5]}")
        for p, what, v in rows:
            if p not in where:
                order.append(p)
            where.setdefault(p, set()).add(sc)
            if what == "object":
                special[p] = ("object", f"obj<{classes[p]}>")
            elif what == "alias":
                special[p] = ("alias", f"alias<{v}>")
            else:
                try:
                    t = tz.infer(v)
                except tz.SchemaError as e:
                    t = tz.T(f"!{e}")
                types[p] = t if p not in types else _try_unify(types[p], t)
    return {p: types.get(p) for p in order}, special, where


def _try_unify(a, b):
    try:
        return tz.unify(a, b)
    except tz.SchemaError:
        return tz.T(f"!{a}|{b}")


def cmd_inventory(a) -> int:
    fields = tz.load_inventory() if tz.INVENTORY.exists() else []
    inv = {f.path: f for f in fields}
    if a.check:
        probs = []
        for sc in a.scenario or ["small"]:
            sim, cap = build(a.engine, sc)
            rows, classes = tz.walk(sim)
            probs += [f"[{sc}] {p}" for p in check_rows(rows, classes, inv)]
            vals = {p: v for p, w, v in rows if w == "value" and p in inv and inv[p].kind == "stored"}
            probs += [f"[{sc}] {p}" for p in check_shapes(vals, fields) + check_refs(vals, fields)]
        last = {}
        for i, f in enumerate(fields):        # an object's fields follow it (the order Rust writes them in)
            parent = f.path.rpartition(".")[0]
            if parent != "sim" and parent in last and last[parent] != i - 1 and not fields[i - 1].path.startswith(parent + "."):
                probs.append(f"{f.path}: not with the other fields of {parent} (the inventory must list an object's fields after it)")
            last[parent] = i
            last[f.path] = i
        for f in fields:
            if f.kind == "stored" and not f.t.known:
                probs.append(f"{f.path}: type {f.type} still has an unknown ('?') part")
            if f.kind in ("rebuilt", "transient") and f.init not in REBUILD:
                probs.append(f"{f.path}: {f.kind} with no rebuild rule ({f.init!r} is not one of REBUILD)")
            if f.kind != "stored" and f.kind not in ("object", "alias") and not f.notes:
                probs.append(f"{f.path}: {f.kind} needs a reason in notes")
        for p in probs:
            print(p)
        print(f"{len(fields)} fields, {len(probs)} problems")
        return 1 if probs else 0
    types, special, where = scan(a.engine, a.scenario or INFER_SCENARIOS)
    n_all = len(a.scenario or INFER_SCENARIOS)
    out, added = [], 0
    for p, t in types.items():
        f = inv.pop(p, None)
        if f is None:
            kind, typ = special.get(p, ("stored", str(t)))
            f = tz.Field({"path": p, "kind": kind, "type": typ, "presence": "always" if len(where[p]) == n_all
                          else "cond:" + ",".join(sorted(where[p])), "test": "roundtrip" if kind == "stored" else ""})
            added += 1
        elif f.kind == "stored" and t is not None and not t.name.startswith("!"):
            try:                              # fill what a new scenario shows about a '?'
                merged = tz.unify(tz.parse(f.type), t)
                f.type = str(merged)
            except tz.SchemaError as e:
                print(f"{p}: inventory type {f.type} does not fit {t}: {e}")
        out.append(f)
    out.extend(inv.values())                  # fields no scenario holds stay (presence says when)
    tz.write_inventory(out, preamble=tz.inventory_preamble() if tz.INVENTORY.exists() else PREAMBLE)
    print(f"{len(out)} fields, {added} added")
    return 0


PREAMBLE = """# Tick-zero state inventory (Phase 3 B1). One row per attribute reachable from Sim after __init__.
# kind: stored (in the snapshot) | rebuilt (derived; rebuilt by `init` on load) | transient (sinks, clocks:
#   set to `init` on load) | alias (the same object as the path in `type`) | object (an engine object;
#   its fields follow) | unsupported (cannot be stored yet; the reason is in notes).
# presence: always, or cond:<scenarios that hold it> (export_state.SCENARIOS).
# type: the grammar in tools/phase3/tickzero.py. shape: extents by other fields ([sim.H.n,6]).
# ref: what the values index (building|person|zslot|vehicle|node|edge) and the sentinels allowed (,-1).
# units / sentinel / init / notes: what the value means, where it comes from, and why it is kept so."""


def cmd_export(a) -> int:
    sim, cap = build(a.engine, a.scenario, a.config, a.set)
    head = export(sim, cap, a.out)
    n = os.path.getsize(a.out)
    print(f"{a.out}: {len(head['fields'])} fields, {n / 1e6:.1f} MB, engine {cap['engine_sha'][:9] if cap['engine_sha'] else '?'}"
          f" ({cap['engine_module']}), {len(cap['events'])} start events")
    return 0


@contextmanager
def capture_events():
    """Every event any log formats while this is open, as the line it would write: [(log id, line)]."""
    from zombiesim.events import EventLog
    got: list = []
    orig = EventLog.ev

    def ev(self, _k, **kw):
        if self._f is not None:
            return orig(self, _k, **kw)
        keep = (self._buf, self._t0, self._t1, self._ne)
        self._buf, self._f = [], _NoFile
        try:
            orig(self, _k, **kw)
            got.extend(self._buf)
        finally:
            self._f = None
            self._buf, self._t0, self._t1, self._ne = keep
    EventLog.ev = ev
    try:
        yield got
    finally:
        EventLog.ev = orig


def restore_check(path, engine=None, steps=24) -> dict:
    """Rebuild a Sim from the snapshot, build the same Sim live, and compare: the whole-state digest
    (zombiesim.replay, which knows nothing of this format), every generator's position, then the
    events and digests after `steps` ticks of both."""
    head, back = restore(path, engine)
    pv = head["provenance"]
    live, cap = build(engine, pv["scenario"], pv["config_path"], pv["overrides"])
    from zombiesim.replay import diff_state, flat_state, rng_states, state_digest
    out = {"digest_live": state_digest(live), "digest_restored": state_digest(back),
           "rng_live": rng_states(live), "rng_restored": rng_states(back),
           "events_match": cap["events"] == head["events"]}
    out["state_diff"] = diff_state(flat_state(live), flat_state(back))
    out["log_before"] = log_difference(live.log, back.log)     # the digest leaves the log out
    for name, sim in (("live", live), ("restored", back)):
        with capture_events() as ev:
            for _ in range(steps):
                sim.step()
        out[f"events_{name}"] = ev
        out[f"after_{name}"] = state_digest(sim)
    out["log_after"] = log_difference(live.log, back.log)
    out["ok"] = (out["digest_live"] == out["digest_restored"] and out["rng_live"] == out["rng_restored"]
                 and out["events_match"] and out["events_live"] == out["events_restored"]
                 and out["after_live"] == out["after_restored"] and not out["state_diff"]
                 and out["log_before"] is None and out["log_after"] is None)
    return out


def log_difference(a, b) -> str | None:
    """The first difference between two event logs' stored state (how many events, and the count of
    each kind in the order the kinds first came), or None. Counts are behaviour: the run summary
    reports them and social.py reads the succession count."""
    if a.n != b.n:
        return f"log.n: live {a.n}, restored {b.n}"
    ka, kb = list(a.counts.items()), list(b.counts.items())
    for i, (x, y) in enumerate(zip(ka, kb)):
        if x[0] != y[0]:
            return f"log.counts position {i}: live key {x[0]!r}, restored key {y[0]!r}"
        if x[1] != y[1] or type(x[1]) is not type(y[1]):
            return f"log.counts[{x[0]!r}]: live {x[1]!r}, restored {y[1]!r}"
    if len(ka) != len(kb):
        extra = (ka if len(ka) > len(kb) else kb)[min(len(ka), len(kb))][0]
        return f"log.counts: {len(ka)} kinds live, {len(kb)} restored (first extra: {extra!r})"
    return None


def cmd_restore(a) -> int:
    try:
        r = restore_check(a.snapshot, a.engine, a.steps)
    except tz.SchemaError as e:
        print(f"REFUSED: {e}")
        return 2
    print(f"state digest   live {r['digest_live'][:16]}  restored {r['digest_restored'][:16]}")
    print(f"generators     {len(r['rng_live'])} live, {sum(r['rng_live'].get(k) == v for k, v in r['rng_restored'].items())} at the same position")
    print(f"start events   {'same' if r['events_match'] else 'DIFFERENT'}")
    print(f"after {a.steps} ticks: {len(r['events_live'])} events live, {len(r['events_restored'])} restored, "
          f"{'same' if r['events_live'] == r['events_restored'] else 'DIFFERENT'}; "
          f"digest {'same' if r['after_live'] == r['after_restored'] else 'DIFFERENT'}")
    for when in ("before", "after"):
        print(f"event log {when:6} {r['log_' + when] or 'same n and counts'}")
    if r["state_diff"]:
        print("fields that differ:", ", ".join(r["state_diff"][:20]))
    print("OK" if r["ok"] else "MISMATCH")
    return 0 if r["ok"] else 1


def main(argv=None) -> int:
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = p.add_subparsers(dest="cmd", required=True)
    e = sub.add_parser("export")
    e.add_argument("--scenario", default="small", choices=sorted(SCENARIOS))
    e.add_argument("--config", default=None, help="a config file instead of a scenario's")
    e.add_argument("--set", action="append", default=[], help="config override key=value (repeatable)")
    e.add_argument("--engine", default=None, help="checkout to import zombiesim from (default: this repository)")
    e.add_argument("-o", "--out", required=True)
    r = sub.add_parser("restore")
    r.add_argument("snapshot")
    r.add_argument("--steps", type=int, default=24)
    r.add_argument("--engine", default=None)
    i = sub.add_parser("inventory")
    i.add_argument("--check", action="store_true")
    i.add_argument("--update", action="store_true")
    i.add_argument("--scenario", action="append")
    i.add_argument("--engine", default=None)
    a = p.parse_args(argv)
    if a.cmd == "export":
        return cmd_export(a)
    if a.cmd == "inventory":
        return cmd_inventory(a)
    if a.cmd == "restore":
        return cmd_restore(a)
    return 2


if __name__ == "__main__":
    sys.exit(main())
