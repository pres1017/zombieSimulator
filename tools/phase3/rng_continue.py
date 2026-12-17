"""Continue the engine's random streams from a B1 tick-zero snapshot (Phase 3, Milestone B2).

    OPENBLAS_NUM_THREADS=1 python tools/phase3/rng_continue.py write [--snapshots DIR]
    OPENBLAS_NUM_THREADS=1 python tools/phase3/rng_continue.py check [--snapshots DIR]
    rust/target/release/zsim rng-check tests/phase3/rng/continue.zsfx --snapshots DIR

For each run (a scenario, optionally with another seed) this exports a tick-zero snapshot (export_state.py), rebuilds a Sim from
that file alone (export_state.restore), and runs the engine for a few ticks with every
generator the Sim holds wrapped in a tap. Each draw the engine makes is also made on a
shadow generator through the rng-golden vocabulary (tools/phase3/rng_golden.py), and the
two must agree on the output and on the generator state after it. The result is an
rng-golden file whose cases start from `snapshot` operations instead of seeds: `zsim
rng-check --snapshots DIR` reads each generator's state out of DIR/<run>.zsfx with the
Rust snapshot reader, then replays the engine's exact call sequence, interleaved across
streams as the engine made it, and must give NumPy's bits.

The same run is repeated on a Sim built live (no snapshot): its call sequence and outputs
must be identical, so the snapshot loses nothing a generator needs to continue.

After the engine's calls, each generator also runs rng_golden's short mixed script (every
method the engine uses), so streams the first ticks never touch are continued too.

Long vector draws are stored as their first 8 and last 8 outputs plus a 64-bit FNV-1a
digest of all of them (op field `digest`); everything else is stored whole. Each operation
carries a note `t<tick> <file>:<line>` naming the engine call that made it.
"""
from __future__ import annotations

import argparse
import sys
import tempfile
import traceback
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
import export_state as es  # noqa: E402
import rng_golden as rg  # noqa: E402
import zsfx  # noqa: E402

ROOT = Path(__file__).resolve().parents[2]
OUT = ROOT / "tests/phase3/rng/continue.zsfx"
# every generator a running Sim holds (the `rng` rows of state_inventory.tsv), in a fixed order
HELD = ["sim.rng", "sim.specials.rng", "sim.specials._u", "sim.evacuation.rng", "sim.util.rng",
        "sim.supplies.rng", "sim.recovery.rng", "sim.restore.rng"]
# run name (also the snapshot's file name) -> (export_state scenario, overrides, ticks after the snapshot)
RUNS = {
    "small": ("small", [], 36),
    "small-seed7": ("small", ["run.seed=7"], 12),
    "small-off-seed3": ("small-off", ["run.seed=3"], 12),
    "east": ("east", [], 12),
}
KEEP = 8          # outputs kept at each end of a long draw
WHOLE = 2 * KEEP  # draws up to this long are stored whole
FNV_OFFSET, FNV_PRIME, M64 = 0xCBF29CE484222325, 0x100000001B3, (1 << 64) - 1


def fnv(words) -> int:
    """FNV-1a over 64-bit words (one xor and multiply per word, not per byte)."""
    h = FNV_OFFSET
    for w in words:
        h = ((h ^ int(w)) * FNV_PRIME) & M64
    return h


def _owner(sim, path):
    *head, last = path.split(".")[1:]
    o = sim
    for a in head:
        o = getattr(o, a)
    return o, last


def _site() -> str:
    for fr in reversed(traceback.extract_stack(limit=12)[:-2]):
        if "/zombiesim/" in fr.filename:
            return f"{Path(fr.filename).name}:{fr.lineno}"
    return "?"


class Tap:
    """Stands in for one engine generator: makes the engine's call, then the same draw on the
    shadow generator in `case`, and checks both agree."""

    def __init__(self, real, slot, case, sim):
        self._real, self._slot, self._case, self._sim = real, slot, case, sim

    def __getattr__(self, name):
        real = getattr(self._real, name)
        if not callable(real) or name == "bit_generator":
            return real
        return lambda *a, **k: self._call(name, real, a, k)

    def _call(self, name, real, a, k):
        before = np.array(a[0], copy=True) if name == "shuffle" else None
        result = real(*a, **k)
        op, kw, check = normalise(name, a, k, before, result)
        note = f"t{self._sim.tick} {_site()}"
        shadow = self._case.draw(self._slot, op, note=note, **kw)
        if self._case.g[self._slot].bit_generator.state != self._real.bit_generator.state:
            raise AssertionError(f"{note}: {name}{a}{k} left the shadow generator elsewhere")
        check(shadow)
        return result


def _size(s):
    if s is None:
        return None
    return int(np.prod(s)) if isinstance(s, tuple) else int(s)


def _eq(expect):
    def go(shadow):
        if not np.array_equal(np.asarray(shadow).ravel().view(np.uint8),
                              np.asarray(expect, dtype=np.asarray(shadow).dtype).ravel().view(np.uint8)):
            raise AssertionError("shadow draw differs from the engine's")
    return go


def normalise(name, a, k, before, result):
    """The engine's call as an rng-golden op: (op, kwargs, check(shadow outputs))."""
    def arg(i, key, default=None):
        return a[i] if len(a) > i else k.get(key, default)

    if name == "random":
        return "random", {"size": _size(arg(0, "size"))}, _eq(result)
    if name in ("uniform", "normal", "lognormal"):
        ka, kb, da, db = {"uniform": ("low", "high", 0.0, 1.0), "normal": ("loc", "scale", 0.0, 1.0),
                          "lognormal": ("mean", "sigma", 0.0, 1.0)}[name]
        x, y = arg(0, ka, da), arg(1, kb, db)
        if np.ndim(x) or np.ndim(y):
            raise NotImplementedError(f"{name} with array arguments during a run")
        return name, {ka: float(x), kb: float(y), "size": _size(arg(2, "size"))}, _eq(np.ravel(result))
    if name == "exponential":
        return name, {"scale": float(arg(0, "scale", 1.0)), "size": _size(arg(1, "size"))}, _eq(np.ravel(result))
    if name == "integers":
        lo, hi = arg(0, "low"), arg(1, "high")
        if hi is None:
            lo, hi = 0, lo
        if np.ndim(lo) or np.ndim(hi) or k.get("dtype") or k.get("endpoint"):
            raise NotImplementedError("integers form not seen in the inventory")
        return name, {"low": int(lo), "high": int(hi), "size": _size(arg(2, "size"))}, _eq(np.ravel(result))
    if name == "choice":
        pop = arg(0, "a")
        n = int(pop) if np.ndim(pop) == 0 and isinstance(pop, (int, np.integer)) else len(pop)
        p = arg(3, "p")
        kw = {"a": n, "size": _size(arg(1, "size")), "replace": bool(arg(2, "replace", True))}
        if p is not None:
            kw["p"] = [float(v) for v in np.asarray(p, np.float64)]
        if not arg(4, "shuffle", True):
            kw["shuffle"] = False

        def check(idx):
            got = np.asarray(pop)[np.asarray(idx)] if np.ndim(pop) else np.asarray(idx)
            if not np.array_equal(np.ravel(got), np.ravel(result)):
                raise AssertionError("choice: shadow picked other items")
        return name, kw, check
    if name == "shuffle":
        kind = "array" if isinstance(before, np.ndarray) and isinstance(a[0], np.ndarray) else "list"

        def check(perm):
            if not np.array_equal(np.asarray(before)[np.asarray(perm)], np.asarray(a[0])):
                raise AssertionError("shuffle: shadow permutation differs")
        return name, {"len": len(a[0]), "kind": kind}, check
    if name == "permutation":
        x = arg(0, "x")
        if np.ndim(x):
            raise NotImplementedError("permutation of an array during a run")
        return name, {"len": int(x)}, _eq(result)
    raise NotImplementedError(f"engine called {name} during a run")


class ContCase(rg.Case):
    def snapshot(self, into: int, path: str, g):
        self.g[into] = g
        self._push({"op": "snapshot", "path": path, "into": into}, rg.words(g), g)


def run(sim, scenario: str, ticks: int, rec: rg.Recorder, name: str) -> ContCase:
    c = ContCase(rec, name)
    rec.cases.append(c)
    for slot, path in enumerate(HELD):
        owner, attr = _owner(sim, path)
        real = getattr(owner, attr)
        shadow = np.random.Generator(np.random.PCG64(0))
        shadow.bit_generator.state = real.bit_generator.state
        c.snapshot(slot, path, shadow)
        setattr(owner, attr, Tap(real, slot, c, sim))
    for _ in range(ticks):
        sim.step()
    for path in HELD:
        owner, attr = _owner(sim, path)
        setattr(owner, attr, getattr(owner, attr)._real)
    # then every generator, including those the engine had no call for yet, through every method
    for slot in range(len(HELD)):
        rg.mixed(c, slot)
    return c


def compress(header: dict, arrays: dict) -> tuple[dict, dict]:
    """Long draws -> first KEEP, last KEEP, FNV digest."""
    out, o = [], 0
    for c in header["cases"]:
        for op in c["ops"]:
            n = op["n"]
            w = arrays["out"][o:o + n]
            if op["op"] != "snapshot" and n > WHOLE:
                op["digest"] = {"n": n, "keep": KEEP}
                w = np.concatenate([w[:KEEP], w[-KEEP:], np.asarray([fnv(w)], np.uint64)])
                op["n"] = len(w)
            out.append(np.asarray(w, np.uint64))
            o += n
    arrays = dict(arrays, out=np.concatenate(out) if out else np.zeros(0, np.uint64))
    return header, arrays


def record(snap_dir: Path) -> tuple[dict, dict]:
    rec = rg.Recorder()
    for name, (scenario, overrides, ticks) in RUNS.items():
        path = snap_dir / f"{name}.zsfx"
        if not path.exists():
            live, cap = es.build(None, scenario, None, overrides)
            es.export(live, cap, path)
        _, back = es.restore(path)
        c = run(back, scenario, ticks, rec, f"{name}: {ticks} ticks from its tick-zero snapshot")
        c.ops[0]["snapshot"] = name              # where zsim finds the states: DIR/<name>.zsfx
        live, _ = es.build(None, scenario, None, overrides)
        probe = rg.Recorder()
        d = run(live, scenario, ticks, probe, "live")
        mine = [{k: v for k, v in op.items() if k != "snapshot"} for op in c.ops]
        if mine != d.ops or probe.out != rec.out[-len(probe.out):]:
            raise AssertionError(f"{name}: the live Sim drew differently from the restored one")
    header, arrays = rg.payload(rec)
    header["schema_note"] = "continuation from tick-zero snapshots (tools/phase3/rng_continue.py)"
    header["runs"] = {k: {"scenario": a, "overrides": o, "ticks": t} for k, (a, o, t) in RUNS.items()}
    header["held"] = HELD
    return compress(header, arrays)


def write(path: Path, snap_dir: Path) -> Path:
    header, arrays = record(snap_dir)
    return zsfx.write(path, header, arrays)


def check(path: Path, snap_dir: Path) -> int:
    with tempfile.TemporaryDirectory() as d:
        fresh = write(Path(d) / "fresh.zsfx", snap_dir)
        if fresh.read_bytes() == path.read_bytes():
            h, a = zsfx.read(path)
            print(f"OK {path}: {len(h['cases'])} cases, {sum(len(c['ops']) for c in h['cases'])} ops, "
                  f"{a['out'].size} stored outputs, numpy {h['numpy']}")
            return 0
        print(f"DIFFERS {path}: {rg.first_difference(fresh, path)}")
        return 1


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("cmd", choices=["write", "check"])
    ap.add_argument("--file", type=Path, default=OUT)
    ap.add_argument("--snapshots", type=Path, help="directory for <scenario>.zsfx (exported if missing)")
    a = ap.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        snaps = a.snapshots or Path(tmp)
        snaps.mkdir(parents=True, exist_ok=True)
        if a.cmd == "write":
            p = write(a.file, snaps)
            h, arr = zsfx.read(p)
            print(f"wrote {p}: {sum(len(c['ops']) for c in h['cases'])} ops, {arr['out'].size} stored outputs, "
                  f"{p.stat().st_size / 1e6:.2f} MB")
            return 0
        return check(a.file, snaps)


if __name__ == "__main__":
    sys.exit(main())
