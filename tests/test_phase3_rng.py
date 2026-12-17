"""Phase 3 B2: NumPy's random numbers, ported to Rust (rust/sim-core/src/rng/).

tests/phase3/rng/golden.zsfx is NumPy 2.5.3's own output for a script of seeds and draws
(tools/phase3/rng_golden.py). These tests check that the file is exactly what NumPy produces
now, and that a changed file is refused with the first differing draw named, by the Python
check and by `zsim rng-check`. The zsim tests need the binary (cargo build --release in rust/);
without it they skip, unless ZSIM_REQUIRED=1 (CI) makes a missing binary a failure.
"""
from __future__ import annotations

import json
import os
import shutil
import subprocess
import sys
from pathlib import Path

import numpy as np
import pytest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools" / "phase3"))
import rng_golden  # noqa: E402
import zsfx  # noqa: E402

GOLDEN = ROOT / "tests" / "phase3" / "rng" / "golden.zsfx"
ZSIM = ROOT / "rust" / "target" / "release" / "zsim"


def zsim(*args):
    if not ZSIM.exists():
        if os.environ.get("ZSIM_REQUIRED") == "1":
            pytest.fail(f"{ZSIM} missing: cargo build --release in rust/")
        pytest.skip("zsim not built (cargo build --release in rust/)")
    return subprocess.run([str(ZSIM), *map(str, args)], capture_output=True, text=True)


def where(header: dict, case_name: str, op_index: int) -> int:
    """Index into `out` of the first output of a case's op."""
    o = 0
    for c in header["cases"]:
        for i, op in enumerate(c["ops"]):
            if c["name"] == case_name and i == op_index:
                return o
            o += op["n"]
    raise KeyError((case_name, op_index))


@pytest.fixture()
def perturbed(tmp_path):
    """A copy of the golden file with one bit of one recorded normal flipped (the ULP)."""
    header, arrays = zsfx.read(GOLDEN)
    case = "doubles"
    i = next(k for k, op in enumerate(next(c for c in header["cases"] if c["name"] == case)["ops"])
             if op["op"] == "normal" and op.get("size") == 40)
    out = arrays["out"].copy()
    out[where(header, case, i) + 5] ^= np.uint64(1)
    header = {k: v for k, v in header.items() if k != "arrays"}
    p = tmp_path / "perturbed.zsfx"
    zsfx.write(p, header, {"out": out, "state": arrays["state"]})
    return p, case, i


def test_golden_file_is_what_numpy_draws_now():
    assert np.__version__ == "2.5.3", "golden vectors are NumPy 2.5.3's; another version may draw differently"
    assert rng_golden.check(GOLDEN) == 0


def test_a_perturbed_golden_file_is_refused_with_the_draw_named(perturbed, capsys):
    p, case, i = perturbed
    assert rng_golden.check(p) == 1
    msg = capsys.readouterr().out
    assert f"case {case!r} op {i} (normal) draw 5" in msg, msg


def test_rust_replays_the_golden_file():
    r = zsim("rng-check", GOLDEN)
    assert r.returncode == 0, r.stderr
    res = json.loads(r.stdout)
    assert res["verdict"] == "MATCH" and res["outputs"] > 100_000, res


def test_rust_names_the_first_divergent_draw(perturbed):
    p, case, i = perturbed
    r = zsim("rng-check", p)
    assert r.returncode == 1, r.stdout + r.stderr
    d = json.loads(r.stdout)["first_divergence"]
    assert (d["case"], d["op_index"], d["method"], d["draw"]) == (case, i, "normal", 5), d
    assert int(d["expected_bits"], 16) ^ int(d["observed_bits"], 16) == 1
    assert d["state_before"].startswith("{state: 0x")


def test_owners_with_the_same_seed_material_do_not_share_draws():
    """Zombies and utility timers both start from [seed, 44]: two objects, two streams."""
    zombies, timers, fresh = (np.random.default_rng([3, 44]) for _ in range(3))
    zombies.normal(size=500)
    zombies.random(7)
    assert [timers.uniform(180, 1441) for _ in range(3)] == [fresh.uniform(180, 1441) for _ in range(3)]


def test_restoring_keeps_the_buffered_half():
    g = np.random.default_rng([1, 7])
    g.integers(0, 2**32 - 1, endpoint=True, dtype=np.uint32, size=3)
    st = g.bit_generator.state
    assert st["has_uint32"] == 1
    h = np.random.Generator(np.random.PCG64(0))
    h.bit_generator.state = st
    assert h.integers(0, 10, size=9).tolist() == g.integers(0, 10, size=9).tolist()
    lossy = dict(st, has_uint32=0, uinteger=0)
    h2 = np.random.Generator(np.random.PCG64(0))
    h2.bit_generator.state = st
    h3 = np.random.Generator(np.random.PCG64(0))
    h3.bit_generator.state = lossy
    assert h2.integers(0, 10, size=9).tolist() != h3.integers(0, 10, size=9).tolist()


# ------------------------------------------------------------------ continuing from B1 snapshots

import rng_continue  # noqa: E402

CONTINUE = ROOT / "tests" / "phase3" / "rng" / "continue.zsfx"


@pytest.fixture(scope="module")
def snaps(tmp_path_factory):
    """Tick-zero snapshots of the continuation scenarios, exported by B1's exporter."""
    import export_state as es
    d = tmp_path_factory.mktemp("snaps")
    for name, (scenario, overrides, _) in rng_continue.RUNS.items():
        sim, cap = es.build(None, scenario, None, overrides)
        es.export(sim, cap, d / f"{name}.zsfx")
    return d


def _with_rng_columns(src, dst, edit):
    """A copy of a snapshot with its generator columns changed by edit({path: 6 words})."""
    header, arrays = zsfx.read(src)
    cols = {p: arrays[f"{p}#v"].copy() for p in rng_continue.HELD}
    edit(cols)
    arrays = dict(arrays, **{f"{p}#v": v for p, v in cols.items()})
    zsfx.write(dst, {k: v for k, v in header.items() if k != "arrays"}, arrays, bool_as_u1=False)
    return dst


def test_continuation_file_is_what_the_engine_draws_now(snaps):
    """Re-record from the snapshots: the restored Sim's draws, call for call (and the live Sim's,
    which rng_continue requires to be identical)."""
    assert rng_continue.check(CONTINUE, snaps) == 0


def test_some_snapshot_generator_is_part_way_through_a_32_bit_pair(snaps):
    header, arrays = zsfx.read(snaps / "small.zsfx")
    assert any(int(arrays[f"{p}#v"][4]) == 1 for p in rng_continue.HELD), "no buffered half to carry over"


def _continue(d):
    r = zsim("rng-check", CONTINUE, "--snapshots", d)
    return r, json.loads(r.stdout) if r.stdout.strip() else {}


def test_rust_continues_every_generator_from_the_python_snapshot(snaps):
    r, res = _continue(snaps)
    assert r.returncode == 0, r.stdout + r.stderr
    assert res["verdict"] == "MATCH" and res["ops"] > 5000, res
    assert [s["scenario"] for s in res["snapshots"]] == list(rng_continue.RUNS)


def test_rust_continues_from_the_snapshot_rust_wrote(snaps, tmp_path):
    for scenario in rng_continue.RUNS:
        w = zsim("snapshot", snaps / f"{scenario}.zsfx", "--out", tmp_path / f"{scenario}.zsfx")
        assert w.returncode == 0, w.stderr
    r, res = _continue(tmp_path)
    assert r.returncode == 0 and res["verdict"] == "MATCH", r.stdout + r.stderr


def _first(snaps, tmp_path, edit):
    for scenario in rng_continue.RUNS:
        src = snaps / f"{scenario}.zsfx"
        dst = tmp_path / f"{scenario}.zsfx"
        if scenario == "small":
            _with_rng_columns(src, dst, edit)
        else:
            shutil.copy(src, dst)
    r, res = _continue(tmp_path)
    assert r.returncode == 1, r.stdout + r.stderr
    return res["first_divergence"]


def test_a_lost_buffered_half_is_named(snaps, tmp_path):
    """Negative control: the snapshot drops util.rng's buffered 32 bits."""
    def drop(cols):
        assert int(cols["sim.util.rng"][4]) == 1
        cols["sim.util.rng"][4:6] = 0
    d = _first(snaps, tmp_path, drop)
    assert (d["method"], d["op_index"], d["args"]["path"]) == ("snapshot", 4, "sim.util.rng"), d


def test_generators_with_the_same_seed_material_cannot_be_swapped(snaps, tmp_path):
    """Negative control: specials.rng and util.rng both start from [seed, 55]; swapping them is caught."""
    def swap(cols):
        a, b = cols["sim.specials.rng"].copy(), cols["sim.util.rng"].copy()
        cols["sim.specials.rng"][:], cols["sim.util.rng"][:] = b, a
    d = _first(snaps, tmp_path, swap)
    assert (d["method"], d["op_index"], d["args"]["path"]) == ("snapshot", 1, "sim.specials.rng"), d


def _digest_op(header, case_prefix="small:"):
    """(case name, op index, offset of its first stored word, op) of the first compressed op."""
    o = 0
    for c in header["cases"]:
        for i, op in enumerate(c["ops"]):
            if "digest" in op and c["name"].startswith(case_prefix):
                return c["name"], i, o, op
            o += op["n"]
    raise LookupError("no compressed op")


def _flip_stored(tmp_path, stored_k):
    """A copy of continue.zsfx with stored word `stored_k` of the first compressed op changed."""
    header, arrays = zsfx.read(CONTINUE)
    name, i, o, op = _digest_op(header)
    out = arrays["out"].copy()
    out[o + stored_k] ^= np.uint64(1 << 40)
    p = tmp_path / "continue.zsfx"
    zsfx.write(p, {k: v for k, v in header.items() if k != "arrays"}, {"out": out, "state": arrays["state"]})
    return p, name, i, op


def test_a_changed_tail_draw_is_named_by_its_index_in_the_whole_draw(snaps, tmp_path, capsys):
    """A compressed op keeps its first and last 8 draws: stored word 8 is draw n-8, not draw 8."""
    keep = rng_continue.KEEP
    p, name, i, op = _flip_stored(tmp_path, keep)
    n = op["digest"]["n"]
    assert n > 2 * keep
    assert rng_golden.first_difference(CONTINUE, p).startswith(f"case {name!r} op {i} ({op['op']}) draw {n - keep}: ")
    r = zsim("rng-check", p, "--snapshots", snaps)
    assert r.returncode == 1, r.stdout + r.stderr
    d = json.loads(r.stdout)["first_divergence"]
    assert (d["case"], d["op_index"], d["draw"], d["digest_differs"]) == (name, i, n - keep, False), d


def test_a_changed_digest_is_reported_without_a_draw_index(snaps, tmp_path):
    """Stored word 16 of a compressed op is the digest: report the op, invent no index."""
    keep = rng_continue.KEEP
    p, name, i, op = _flip_stored(tmp_path, 2 * keep)
    msg = rng_golden.first_difference(CONTINUE, p)
    assert msg.startswith(f"case {name!r} op {i} ({op['op']}): a draw between the stored ends of "
                          f"{op['digest']['n']} differs (digest "), msg
    assert " draw " not in msg.split(":")[0]
    r = zsim("rng-check", p, "--snapshots", snaps)
    assert r.returncode == 1
    d = json.loads(r.stdout)["first_divergence"]
    assert (d["case"], d["op_index"], d["digest_differs"], d["draw"]) == (name, i, True, None), d


def test_a_real_middle_draw_changed_before_compression_is_caught(tmp_path):
    """Change one draw strictly between the kept ends, then compress: only the digest can see it.
    Python names the op as a digest mismatch; Rust, drawing the real values, does the same."""
    import copy
    rec = rng_golden.Recorder()
    c = rec.case("middle")
    c.new(0, [5, 7])
    c.draw(0, "random", size=40)
    c.draw(0, "normal", loc=0.0, scale=1.0, size=40)
    header, arrays = rng_golden.payload(rec)
    out = arrays["out"].copy()
    first = header["cases"][0]["ops"][0]["n"]               # the `new` op's six state words
    out[first + 20] ^= np.uint64(1)                          # draw 20 of 40 of the random op: 1 ULP
    good = zsfx.write(tmp_path / "good.zsfx", *rng_continue.compress(copy.deepcopy(header), dict(arrays)))
    bad = zsfx.write(tmp_path / "bad.zsfx", *rng_continue.compress(copy.deepcopy(header), dict(arrays, out=out)))
    _, ga = zsfx.read(good)
    _, ba = zsfx.read(bad)
    assert np.array_equal(ga["out"][first:first + 16], ba["out"][first:first + 16])    # the ends match
    msg = rng_golden.first_difference(good, bad)
    assert msg.startswith("case 'middle' op 1 (random): a draw between the stored ends of 40 differs"), msg
    ok = zsim("rng-check", good)
    assert ok.returncode == 0, ok.stdout + ok.stderr
    r = zsim("rng-check", bad)
    assert r.returncode == 1, r.stdout + r.stderr
    d = json.loads(r.stdout)["first_divergence"]
    assert (d["case"], d["op_index"], d["method"], d["digest_differs"], d["draw"]) == ("middle", 1, "random", True, None), d


# ------------------------------------------------------------------ the draw-site inventory

import ast  # noqa: E402
import csv  # noqa: E402
from collections import Counter  # noqa: E402

METHODS = {"random", "uniform", "normal", "integers", "choice", "shuffle", "permutation", "permuted",
           "lognormal", "exponential", "spawn", "standard_normal", "standard_exponential", "poisson",
           "binomial", "gamma", "beta", "geometric", "bytes", "triangular", "multinomial"}
# module-level (unowned) randomness: NumPy's legacy global generator and Python's `random`
GLOBAL_RECEIVERS = {"np.random", "numpy.random", "random"}
GLOBAL_EXTRA = {"seed", "rand", "randn", "randint", "random_sample", "sample", "ranf", "getrandbits", "randrange"}
CONSTRUCTORS = {"default_rng", "Generator", "PCG64", "SeedSequence", "BitGenerator"}
NOT_RUNTIME = {"osm_build.py", "crop.py", "replay.py"}       # map building, and the set-scramble audit


def engine_sources() -> dict:
    return {f.name: f.read_text() for f in sorted((ROOT / "zombiesim").glob("*.py")) if f.name not in NOT_RUNTIME}


def scan_draws(sources: dict) -> tuple[Counter, list]:
    """(every generator draw call as a multiset of (file, line, method), every global draw).

    A draw is a call `<x>.<method>(...)` with a generator method name, counted once per call, so
    three `integers` on one line count three times. Excluded: the zombie spawner `Z.spawn`, and
    NumPy functions that share a name (`np.power`, `np.random.default_rng` itself...). A call on
    NumPy's or Python's module-level generator (`np.random.random()`, `random.shuffle(x)`) is a
    global draw: it belongs to no owned stream. Constructing a generator is not a draw."""
    draws, glob = Counter(), []
    for name, text in sources.items():
        for node in ast.walk(ast.parse(text)):
            if not (isinstance(node, ast.Call) and isinstance(node.func, ast.Attribute)):
                continue
            attr, recv = node.func.attr, ast.unparse(node.func.value)
            if recv in GLOBAL_RECEIVERS:
                if attr not in CONSTRUCTORS and (attr in METHODS or attr in GLOBAL_EXTRA or recv != "random"):
                    glob.append((name, node.lineno, f"{recv}.{attr}"))
                continue
            if attr not in METHODS:
                continue
            if attr == "spawn" and recv.endswith("Z"):
                continue
            if recv in ("np", "numpy", "math") or recv.startswith(("np.", "numpy.")) and not recv.startswith(
                    ("np.random.default_rng(", "numpy.random.default_rng(")):
                continue
            draws[(name, node.lineno, attr)] += 1
    return draws, glob


def inventory_rows() -> list:
    with open(ROOT / "tools/phase3/rng_draw_sites.tsv", newline="") as fh:
        return list(csv.DictReader(fh, delimiter="\t"))


def inventory_problems(rows, draws: Counter) -> list:
    """Every (file, line, method) whose number of inventory rows differs from its number of calls."""
    listed = Counter((r["file"], int(r["line"]), r["method"]) for r in rows)
    out = []
    for k in sorted(set(listed) | set(draws)):
        if listed[k] != draws[k]:
            out.append(f"{k[0]}:{k[1]} {k[2]}: {draws[k]} call(s), {listed[k]} inventory row(s)")
    return out


def test_draw_site_inventory_covers_every_engine_draw():
    """tools/phase3/rng_draw_sites.tsv has one row per draw call in the engine (same-line calls
    counted one by one), each naming a known stream: a new, moved or removed draw fails here
    until the inventory says which stream owns it."""
    rows = inventory_rows()
    draws, glob = scan_draws(engine_sources())
    assert inventory_problems(rows, draws) == []
    assert sum(draws.values()) == len(rows) == 449
    assert glob == [], f"draws on a global generator, outside every owned stream: {glob}"
    streams = {r["stream_id"] for r in csv.DictReader(open(ROOT / "tools/phase3/rng_streams.tsv"), delimiter="\t")}
    assert {r["stream_id"] for r in rows} <= streams


def test_removing_one_of_several_same_line_rows_is_caught():
    """Negative control: population.py:128 draws `integers` three times on one line; drop one row."""
    rows = inventory_rows()
    key = ("population.py", "128", "integers")
    same = [i for i, r in enumerate(rows) if (r["file"], r["line"], r["method"]) == key]
    assert len(same) == 3
    rows = rows[:same[1]] + rows[same[1] + 1:]
    draws, _ = scan_draws(engine_sources())
    assert inventory_problems(rows, draws) == ["population.py:128 integers: 3 call(s), 2 inventory row(s)"]


def test_global_draws_are_flagged_and_construction_is_not():
    """Negative control: NumPy's legacy global generator and Python's `random` are flagged;
    building generators, and drawing from a freshly built one, are not."""
    src = "\n".join([
        "import random",
        "import numpy as np",
        "a = np.random.random(3)",                         # 3: global NumPy draw
        "np.random.seed(1)",                               # 4: global seeding
        "random.shuffle(xs)",                              # 5: Python's global generator
        "b = numpy.random.normal()",                       # 6
        "g = np.random.default_rng([1, 7])",               # construction
        "h = np.random.Generator(np.random.PCG64(0))",     # construction
        "u = np.random.default_rng([1, 45]).random(4)",    # 9: a draw on an owned (fresh) stream
        "v = g.integers(0, 3) + g.integers(0, 3)",         # 10: two draws on one line
    ])
    draws, glob = scan_draws({"x.py": src})
    assert glob == [("x.py", 3, "np.random.random"), ("x.py", 4, "np.random.seed"),
                    ("x.py", 5, "random.shuffle"), ("x.py", 6, "numpy.random.normal")]
    assert draws == Counter({("x.py", 9, "random"): 1, ("x.py", 10, "integers"): 2})
