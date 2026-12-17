"""Golden vectors for the Rust port of NumPy's random numbers (Phase 3, Milestone B2).

    OPENBLAS_NUM_THREADS=1 python tools/phase3/rng_golden.py write     # (re)record tests/phase3/rng/golden.zsfx
    OPENBLAS_NUM_THREADS=1 python tools/phase3/rng_golden.py check     # re-record in memory, compare byte for byte
    python tools/phase3/rng_golden.py check --file OTHER.zsfx          # compare another file with a fresh recording
    python tools/phase3/rng_golden.py tails                            # how often the ziggurat tails were hit

The file is a script plus NumPy's answers. Each case makes numbered generators (`new` from
seed material, `spawn`, `clone` = a fresh generator given another's `bit_generator.state`)
and draws from them; every operation records its outputs as raw 64-bit words (a double's
bits, an int64 as two's complement, a generator state as six words) and the state of the
generator it used, after it. Floats in the script are written as bits ("0x3ff0..."), so the
Rust side never parses a decimal. `zsim rng-check` and `cargo test` replay it
(rust/sim-core/src/rng/golden.rs) and name the first draw that differs.

Nothing here samples statistics: every comparison is exact.
"""
from __future__ import annotations

import argparse
import json
import struct
import sys
import tempfile
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
import zsfx  # noqa: E402

ROOT = Path(__file__).resolve().parents[2]
OUT = ROOT / "tests/phase3/rng/golden.zsfx"
M64 = (1 << 64) - 1
PCG_MULT = (2549297995355413924 << 64) | 4865540595714422341

# every seed material the engine builds a generator from (see docs/engine-phase3-b2.md)
ENGINE_KEYS = [7, 11, 22, 33, 44, 55, 56, 41, 77, 89, 91, 31, 4242, 99, 45]   # 45: checkpoint.py, old checkpoints only


def fb(x) -> str:
    return "0x%016x" % struct.unpack("<Q", struct.pack("<d", float(x)))[0]


def unfb(s: str) -> float:
    return struct.unpack("<d", struct.pack("<Q", int(s, 16)))[0]


def words(g: np.random.Generator) -> list[int]:
    st = g.bit_generator.state
    s, inc = st["state"]["state"], st["state"]["inc"]
    return [s >> 64, s & M64, inc >> 64, inc & M64, int(st["has_uint32"]), int(st["uinteger"])]


def as_words(x) -> list[int]:
    a = np.asarray(x).ravel()
    if a.dtype.kind == "f":
        return a.astype(np.float64).view(np.uint64).tolist()
    return [int(v) & M64 for v in a.astype(np.int64).tolist()] if a.dtype.kind in "iub" else [int(v) & M64 for v in a]


class Case:
    def __init__(self, rec: "Recorder", name: str):
        self.rec, self.name, self.ops, self.g = rec, name, [], {}

    def _push(self, op: dict, out: list[int], g: np.random.Generator):
        assert "n" not in op, "n is the output count"
        op["n"] = len(out)
        self.ops.append(op)
        self.rec.out.extend(out)
        self.rec.states.append(words(g))

    # -- generators --------------------------------------------------------------------
    def new(self, into: int, seed, as_int: bool = False):
        g = np.random.default_rng(seed[0] if as_int else list(seed))
        self.g[into] = g
        self._push({"op": "new", "into": into, "seed": list(seed), **({"as_int": True} if as_int else {})}, words(g), g)

    def spawn(self, g: int, n: int, into: list[int]):
        kids = self.g[g].spawn(n)
        out = []
        for k, slot in zip(kids, into):
            self.g[slot] = k
            out += words(k)
        self._push({"op": "spawn", "g": g, "children": n, "into": into}, out, self.g[g])

    def clone(self, g: int, into: int, note: str | None = None):
        h = np.random.Generator(np.random.PCG64(0))
        h.bit_generator.state = self.g[g].bit_generator.state
        self.g[into] = h
        self._push({"op": "clone", "g": g, "into": into, **({"note": note} if note else {})}, words(h), h)

    # -- draws -----------------------------------------------------------------------------
    def draw(self, g: int, op: str, note: str | None = None, **kw):
        r = self.g[g]
        size = kw.get("size")
        if op == "raw":
            out = r.bit_generator.random_raw(size if size is not None else 1)
        elif op == "u32":
            out = r.integers(0, 2**32 - 1, endpoint=True, dtype=np.uint32, size=size)
        elif op == "random":
            out = r.random(size)
        elif op in ("uniform", "normal", "lognormal"):
            ka, kb = {"uniform": ("low", "high"), "normal": ("loc", "scale"), "lognormal": ("mean", "sigma")}[op]
            a, b = kw[ka], kw[kb]
            a = np.asarray(a, np.float64) if isinstance(a, list) else float(a)
            b = np.asarray(b, np.float64) if isinstance(b, list) else float(b)
            out = getattr(r, op)(a, b, size)
            kw[ka] = [fb(v) for v in kw[ka]] if isinstance(kw[ka], list) else fb(kw[ka])
            kw[kb] = [fb(v) for v in kw[kb]] if isinstance(kw[kb], list) else fb(kw[kb])
        elif op == "exponential":
            out = r.exponential(float(kw["scale"]), size)
            kw["scale"] = fb(kw["scale"])
        elif op == "integers":
            lo, hi = kw["low"], kw["high"]
            lo = np.asarray(lo, np.int64) if isinstance(lo, list) else lo
            hi = np.asarray(hi, np.int64) if isinstance(hi, list) else hi
            out = r.integers(lo, hi, size=size, endpoint=kw.get("endpoint", False))
        elif op == "choice":
            p = kw.get("p")
            out = r.choice(kw["a"], size, replace=kw.get("replace", True), p=p, shuffle=kw.get("shuffle", True))
            if p is not None:
                kw["p"] = [fb(v) for v in p]
        elif op == "shuffle":
            x = np.arange(kw["len"]) if kw.get("kind", "array") == "array" else list(range(kw["len"]))
            r.shuffle(x)
            out = np.asarray(x, np.int64)
        elif op == "permutation":
            out = r.permutation(kw["len"])
        else:
            raise ValueError(op)
        rec = {"op": op, "g": g, **kw}
        rec.setdefault("size", None)
        if note:
            rec["note"] = note
        self._push(rec, as_words(out), r)
        return out


class Recorder:
    def __init__(self):
        self.cases: list[Case] = []
        self.out: list[int] = []
        self.states: list[list[int]] = []

    def case(self, name: str) -> Case:
        c = Case(self, name)
        self.cases.append(c)
        return c


def mixed(c: Case, g: int):
    """A short mixed scalar/vector script of the methods the engine uses."""
    c.draw(g, "raw", size=3)
    c.draw(g, "random")
    c.draw(g, "random", size=5)
    c.draw(g, "normal", loc=0.0, scale=1.0)
    c.draw(g, "normal", loc=2.5, scale=0.7, size=4)
    c.draw(g, "integers", low=0, high=100)
    c.draw(g, "u32", size=3)                      # odd: leaves the upper half buffered
    c.draw(g, "random")                           # 64-bit draw; the buffer stays
    c.draw(g, "integers", low=0, high=10, size=3)  # 32-bit draws: the first uses the buffer
    c.draw(g, "uniform", low=180.0, high=1441.0)
    c.draw(g, "choice", a=6, p=[0.08, 0.22, 0.3, 0.3, 0.05, 0.05])
    c.draw(g, "shuffle", len=10)
    c.draw(g, "permutation", len=7)
    c.draw(g, "exponential", scale=3.0)
    c.draw(g, "lognormal", mean=0.0, sigma=0.35)
    c.draw(g, "choice", a=50, size=4, replace=False)


def search_right(cdf, u):
    return int(np.searchsorted(cdf, u, side="right"))


def seq_cdf(p):
    out, s = [], 0.0
    for x in p:
        s += x
        out.append(s)
    return [v / out[-1] for v in out]


def kahan_cdf(p):
    out, s, c = [], 0.0, 0.0
    for x in p:
        y = x - c
        t = s + y
        c = (t - s) - y
        s = t
        out.append(s)
    return [v / out[-1] for v in out]


def crafted_p(u: float) -> list[float]:
    """Weights for which the draw `u` lands between the left-to-right running sum (NumPy's
    cumsum) and a Kahan-compensated one: choice's answer then depends on summation order."""
    # Only draws, powers of two and left-to-right Python sums: no NumPy vector maths (np.power,
    # np.sum), whose SIMD kernels give other last bits on other CPUs (AVX-512 or not).
    search = np.random.default_rng([20261217, 1])

    def weights(n, total):
        w = [float(x) * 2.0 ** -int(e) for x, e in zip(search.random(n).tolist(), search.integers(0, 10, n).tolist())]
        s = 0.0
        for x in w:
            s += x
        return [x / s * total for x in w]
    for _ in range(2000):
        a = weights(6, 0.9 * u)
        b = weights(5, 1.0 - u)
        pk = 0.1 * u
        qs, up, down = [pk], pk, pk
        for _ in range(300):
            up, down = float(np.nextafter(up, np.inf)), float(np.nextafter(down, -np.inf))
            qs += [up, down]
        for q in qs:
            p = a + [q] + b
            sc = seq_cdf(p)
            if search_right(sc, u) != search_right(kahan_cdf(p), u):
                assert np.array_equal(np.asarray(sc), np.cumsum(p) / np.cumsum(p)[-1])
                return p
    raise RuntimeError("no p found")


def record() -> Recorder:
    rec = Recorder()

    # 1. every engine seed material, three run seeds, the same mixed script
    for s in (1, 2, 11):
        for k in ENGINE_KEYS:
            c = rec.case(f"engine [{s},{k}]")
            c.new(0, [s, k])
            mixed(c, 0)

    # 2. seed material shapes
    for name, seed, as_int in [("seed 0 (int)", [0], True), ("seed [0]", [0], False),
                               ("seed 12345 (int)", [12345], True), ("seed [2**40+5,55]", [2**40 + 5, 55], False),
                               ("seed [2**64-1,7]", [2**64 - 1, 7], False), ("seed [1,7,0] (= [1,7])", [1, 7, 0], False), ("seed [1,7,9]", [1, 7, 9], False),
                               ("seed [] (empty)", [], False), ("seed 5 words", [3, 1, 4, 1, 5], False)]:
        c = rec.case(name)
        c.new(0, seed, as_int)
        c.draw(0, "raw", size=4)
        c.draw(0, "normal", loc=0.0, scale=1.0, size=3)

    # 3. raw 64- and 32-bit draws and the buffered half
    c = rec.case("raw and buffered u32")
    c.new(0, [1, 7])
    c.draw(0, "raw", size=7)
    c.draw(0, "u32", size=5)
    c.draw(0, "raw", size=1)
    c.draw(0, "u32")
    c.draw(0, "u32")
    c.draw(0, "u32", size=1)
    c.draw(0, "integers", low=0, high=7, size=9)
    c.draw(0, "random", size=3)

    # 4. restore after an odd number of 32-bit draws: both generators continue identically
    c = rec.case("restore after odd u32")
    c.new(0, [2, 44])
    c.draw(0, "u32", size=3)
    c.clone(0, 1, note="odd-u32")
    for g in (1, 0):
        c.draw(g, "u32")
        c.draw(g, "integers", low=0, high=1000, size=7)
        c.draw(g, "random", size=2)
        c.draw(g, "u32", size=1)

    # 5. cloned-state continuation in the middle of a mixed script
    c = rec.case("clone continuation")
    c.new(0, [11, 55])
    mixed(c, 0)
    c.clone(0, 1)
    mixed(c, 1)
    mixed(c, 0)

    # 6. bounded integers: every path of random_bounded_uint64
    c = rec.case("integer ranges")
    c.new(0, [1, 22])
    c.draw(0, "integers", low=0, high=1)                      # rng 0: no draw
    c.draw(0, "integers", low=0, high=1, size=3)
    c.draw(0, "integers", low=0, high=2, size=20)
    c.draw(0, "integers", low=-5, high=6, size=20)
    c.draw(0, "integers", low=0, high=100, size=1000, note="small")
    c.draw(0, "integers", low=0, high=3 * 2**30, size=200)    # 32-bit Lemire, 25% rejection
    c.draw(0, "integers", low=0, high=2**32 - 1, size=20)     # rng 0xFFFFFFFE
    c.draw(0, "integers", low=0, high=2**32, size=20)         # rng 0xFFFFFFFF: plain next_uint32
    c.draw(0, "integers", low=0, high=2**32 + 1, size=20)     # 64-bit Lemire
    c.draw(0, "integers", low=-2**63, high=2**62, size=200)   # 64-bit Lemire, 25% rejection
    c.draw(0, "integers", low=-2**63, high=2**63 - 1, size=10)
    c.draw(0, "integers", low=-2**63, high=2**63 - 1, size=10, endpoint=True)  # rng 2**64-1: next_uint64
    c.draw(0, "integers", low=10**9, high=10**9 + 7)
    c.draw(0, "integers", low=[0, 5, -3, 7], high=[10, 6, 2**40, 2**33])
    c.draw(0, "integers", low=[0], high=[3, 1000, 2**33, 1])
    c.draw(0, "integers", low=0, high=10**9)

    # 7. doubles: uniform / normal / lognormal / exponential, scalar, sized, array arguments
    c = rec.case("doubles")
    c.new(0, [2, 7])
    c.draw(0, "uniform", low=0.0, high=1.0)
    c.draw(0, "uniform", low=-3.5, high=12.25, size=30)
    c.draw(0, "uniform", low=3.0, high=3.0, size=2)
    c.draw(0, "uniform", low=[0.0, 10.0, -1.0], high=[1.0, 20.0, 1e-300])
    c.draw(0, "uniform", low=[5.0], high=[6.0, 7.0, 8.0, 9.0])
    c.draw(0, "normal", loc=0.0, scale=1.0, size=40)
    c.draw(0, "normal", loc=-7.0, scale=0.0, size=3)
    c.draw(0, "normal", loc=[0.0, 100.0, -5.0], scale=[1.0, 15.0, 0.0])
    c.draw(0, "normal", loc=[1.0], scale=[0.5, 2.0])
    c.draw(0, "lognormal", mean=np.log(45.0), sigma=0.6)
    c.draw(0, "lognormal", mean=0.0, sigma=0.35, size=50)
    c.draw(0, "exponential", scale=21.0)
    c.draw(0, "exponential", scale=1.0, size=40)

    # 8. ziggurat tails and wedges: enough draws to hit strip 0 and the rejections
    c = rec.case("ziggurat tails")
    c.new(0, [1, 99])
    c.draw(0, "normal", loc=0.0, scale=1.0, size=60000, note="tail-normal")
    c.draw(0, "exponential", scale=1.0, size=40000, note="tail-exponential")
    c.draw(0, "lognormal", mean=0.0, sigma=1.0, size=2000)

    # 9. choice: every path
    c = rec.case("choice")
    c.new(0, [1, 33])
    c.draw(0, "choice", a=10)
    c.draw(0, "choice", a=10, size=20)
    c.draw(0, "choice", a=[19, 40, 65, 92, 7])
    c.draw(0, "choice", a=[66, 67, 68, 72, 75, 76, 77, 82, 84, 87], size=3)
    c.draw(0, "choice", a=6, p=[0.12, 0.3, 0.2, 0.2, 0.09, 0.09])
    c.draw(0, "choice", a=[1, 2, 3, 4, 5, 6], size=50, p=[0.27, 0.34, 0.16, 0.13, 0.07, 0.03])
    c.draw(0, "choice", a=3, size=20, p=[0.93, 0.035, 0.035])
    c.draw(0, "choice", a=5, size=30, p=[0.0, 0.5, 0.0, 0.5, 0.0])
    w = np.array([3.0, 1.0, 0.25, 7.5, 2.0])
    c.draw(0, "choice", a=5, p=(w / w.sum()).tolist())
    c.draw(0, "choice", a=30, replace=False)
    c.draw(0, "choice", a=100, size=12, replace=False)
    c.draw(0, "choice", a=100, size=12, replace=False, shuffle=False)
    c.draw(0, "choice", a=5, size=5, replace=False)
    c.draw(0, "choice", a=10, size=0, replace=False)
    c.draw(0, "choice", a=1, size=1, replace=False)
    c.draw(0, "choice", a=[11, 22, 33, 44, 55, 66], size=4, replace=False)
    c.draw(0, "choice", a=20000, size=300, replace=False)                  # Floyd, large population
    c.draw(0, "choice", a=20000, size=500, replace=False)                  # tail shuffle (500 > 20000 // 50)
    c.draw(0, "choice", a=15000, size=400, replace=False, shuffle=False)   # Floyd (cutoff 20)
    c.draw(0, "choice", a=15000, size=800, replace=False, shuffle=False)   # tail shuffle, unshuffled
    c.draw(0, "choice", a=20000, size=20000, replace=False)                # whole population
    c.draw(0, "choice", a=8, size=5, replace=False, p=[0.4, 0.3, 0.1, 0.05, 0.05, 0.04, 0.03, 0.03])
    c.draw(0, "choice", a=6, size=6, replace=False, p=[0.9, 0.02, 0.02, 0.02, 0.02, 0.02])
    c.draw(0, "choice", a=40, size=40, replace=False, p=(np.arange(1, 41) / np.arange(1, 41).sum()).tolist())
    # summation order: the drawn double falls between NumPy's running sum and a compensated one
    u = np.random.Generator(np.random.PCG64(0))
    u.bit_generator.state = c.g[0].bit_generator.state
    c.draw(0, "choice", a=12, p=crafted_p(float(u.random())), note="cumsum-order")

    # 10. shuffle and permutation (ndarray and list paths draw alike)
    c = rec.case("shuffle")
    c.new(0, [2, 77])
    for n, kind in [(0, "array"), (1, "array"), (2, "array"), (10, "array"), (10, "list"), (1000, "array"),
                    (37, "list")]:
        c.draw(0, "shuffle", len=n, kind=kind)
    for n in (0, 1, 50, 3000):
        c.draw(0, "permutation", len=n)

    # 11. spawn: twice in a row from one parent, then from a child; parents' draws unaffected
    c = rec.case("spawn")
    c.new(0, [1, 22])
    c.draw(0, "random")
    c.spawn(0, 1, [1])
    c.spawn(0, 1, [2])
    c.spawn(0, 3, [3, 4, 5])
    c.spawn(3, 2, [6, 7])
    for g in range(8):
        c.draw(g, "normal", loc=0.0, scale=1.0, size=3)
        c.draw(g, "integers", low=0, high=1000, size=3)
    c.clone(0, 8)
    c.draw(8, "random", size=2)
    c.draw(0, "random", size=2)

    # 12. owners sharing seed material advance independently
    for s, k, first, second in [(1, 44, "zombies", "utility timers"), (2, 44, "zombies", "utility timers"),
                                (1, 55, "specials", "utilities"), (11, 55, "specials", "utilities")]:
        c = rec.case(f"shared [{s},{k}]: {first} vs {second}")
        c.new(0, [s, k])
        c.new(1, [s, k])
        c.new(2, [s, k])   # a control that only the second owner's draws touch
        c.draw(0, "normal", loc=0.0, scale=1.0, size=200)
        c.draw(0, "random", size=200)
        c.draw(0, "u32")
        a = [c.draw(1, "uniform", low=180.0, high=1441.0) for _ in range(3)]
        b = [c.draw(2, "uniform", low=180.0, high=1441.0) for _ in range(3)]
        assert a == b, "advancing one owner moved the other"
        c.draw(1, "random", size=5)
        c.draw(0, "random", size=5)

    return rec


def payload(rec: Recorder) -> tuple[dict, dict]:
    header = {"schema": "rng-golden", "version": 1, "numpy": np.__version__, "bit_generator": "PCG64",
              "cases": [{"name": c.name, "ops": c.ops} for c in rec.cases]}
    arrays = {"out": np.asarray(rec.out, np.uint64), "state": np.asarray(rec.states, np.uint64).reshape(-1, 6)}
    return header, arrays


def write(path: Path) -> Path:
    header, arrays = payload(record())
    return zsfx.write(path, header, arrays)


def whole_index(op: dict, k: int) -> int | None:
    """The draw index within the whole operation of stored output k. An op stored compressed
    (`digest: {n, keep}`, tools/phase3/rng_continue.py) keeps its first and last `keep` draws and
    then a digest: k past the head maps to the tail, and the digest itself is None (some draw
    between the ends). Mirrors whole_index in rust/sim-core/src/rng/golden.rs."""
    d = op.get("digest")
    if not d:
        return k
    n, keep = d["n"], d["keep"]
    if k < keep:
        return k
    if k < 2 * keep:
        return n - 2 * keep + k
    return None


def first_difference(a: Path, b: Path) -> str:
    ha, aa = zsfx.read(a)
    hb, ab = zsfx.read(b)
    for k in ("numpy", "schema", "version"):
        if ha.get(k) != hb.get(k):
            return f"header {k}: {ha.get(k)!r} vs {hb.get(k)!r}"
    o = s = 0
    for ca, cb in zip(ha["cases"], hb["cases"]):
        for i, (pa, pb) in enumerate(zip(ca["ops"], cb["ops"])):
            if pa != pb:
                return f"case {ca['name']!r} op {i}: script differs: {pa} vs {pb}"
            n = pa["n"]
            x, y = aa["out"][o:o + n], ab["out"][o:o + n]
            bad = np.nonzero(x != y)[0]
            if bad.size:
                k = int(bad[0])
                d = whole_index(pa, k)
                if d is None:
                    return (f"case {ca['name']!r} op {i} ({pa['op']}): a draw between the stored ends of "
                            f"{pa['digest']['n']} differs (digest 0x{int(x[k]):016x} vs 0x{int(y[k]):016x})")
                return (f"case {ca['name']!r} op {i} ({pa['op']}) draw {d}: "
                        f"0x{int(x[k]):016x} vs 0x{int(y[k]):016x}")
            if not np.array_equal(aa["state"][s], ab["state"][s]):
                return f"case {ca['name']!r} op {i} ({pa['op']}): state after differs"
            o += n
            s += 1
    if len(ha["cases"]) != len(hb["cases"]):
        return f"{len(ha['cases'])} cases vs {len(hb['cases'])}"
    return "layout differs (same script and values)"


def check(path: Path) -> int:
    with tempfile.TemporaryDirectory() as d:
        fresh = write(Path(d) / "fresh.zsfx")
        if fresh.read_bytes() == path.read_bytes():
            h, a = zsfx.read(path)
            print(f"OK {path}: {len(h['cases'])} cases, {sum(len(c['ops']) for c in h['cases'])} ops, "
                  f"{a['out'].size} outputs, numpy {h['numpy']}")
            return 0
        print(f"DIFFERS {path}: {first_difference(fresh, path)}")
        return 1


def lcg_steps(before: list[int], after: list[int], limit: int = 10**6) -> int:
    s, inc = (before[0] << 64) | before[1], (before[2] << 64) | before[3]
    t = (after[0] << 64) | after[1]
    for n in range(limit):
        if s == t:
            return n
        s = (s * PCG_MULT + inc) & ((1 << 128) - 1)
    raise RuntimeError("too many steps")


def tails() -> dict:
    """Raw 64-bit draws consumed beyond one per value, and values from the tail strip."""
    rec = record()
    res = {}
    o = si = 0
    for c in rec.cases:
        prev = {}
        for op in c.ops:
            n = op["n"]
            vals = np.asarray(rec.out[o:o + n], np.uint64).view(np.float64)
            g = op["into"] if op["op"] in ("new", "clone") else op["g"]
            if op.get("note", "").startswith("tail-"):
                extra = lcg_steps(prev[g], rec.states[si]) - n
                r = 3.6541528853610087963519472518 if op["op"] == "normal" else 7.6971174701310497140446280481
                res[op["note"]] = {"values": n, "extra_raw_draws": extra,
                                   "tail_values": int(np.sum(np.abs(vals) >= r))}
            prev[g] = rec.states[si]
            o += n
            si += 1
    return res


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("cmd", choices=["write", "check", "tails"])
    ap.add_argument("--file", type=Path, default=OUT)
    a = ap.parse_args()
    if a.cmd == "write":
        p = write(a.file)
        print(f"wrote {p} ({p.stat().st_size} bytes)")
        return 0
    if a.cmd == "tails":
        print(json.dumps(tails(), indent=1))
        return 0
    return check(a.file)


if __name__ == "__main__":
    sys.exit(main())
