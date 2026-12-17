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


def test_a_middle_draw_of_a_long_vector_is_caught(snaps, tmp_path):
    """Negative control: a long draw is stored as its ends and a digest; change the digest."""
    header, arrays = zsfx.read(CONTINUE)
    o = 0
    for c in header["cases"]:
        for i, op in enumerate(c["ops"]):
            if "digest" in op:
                hit = (c["name"], i, o + op["n"] - 1)
                break
            o += op["n"]
        else:
            continue
        break
    out = arrays["out"].copy()
    out[hit[2]] ^= np.uint64(1 << 40)
    p = tmp_path / "continue.zsfx"
    zsfx.write(p, {k: v for k, v in header.items() if k != "arrays"}, {"out": out, "state": arrays["state"]})
    r = zsim("rng-check", p, "--snapshots", snaps)
    assert r.returncode == 1
    d = json.loads(r.stdout)["first_divergence"]
    assert (d["case"], d["op_index"], d["digest_differs"], d["draw"]) == (hit[0], hit[1], True, None), d


# ------------------------------------------------------------------ the draw-site inventory

import ast  # noqa: E402
import csv  # noqa: E402

METHODS = {"random", "uniform", "normal", "integers", "choice", "shuffle", "permutation", "permuted",
           "lognormal", "exponential", "spawn", "standard_normal", "standard_exponential", "poisson",
           "binomial", "gamma", "beta", "geometric", "bytes", "triangular", "multinomial"}
NOT_RUNTIME = {"osm_build.py", "crop.py", "replay.py"}       # map building, and the set-scramble audit


def _engine_calls():
    """(file, line, method) of every call `<x>.<method>(...)` in the runtime engine, minus the
    zombie spawner `Z.spawn` (not a generator)."""
    out = set()
    for f in sorted((ROOT / "zombiesim").glob("*.py")):
        if f.name in NOT_RUNTIME:
            continue
        for node in ast.walk(ast.parse(f.read_text())):
            if isinstance(node, ast.Call) and isinstance(node.func, ast.Attribute) and node.func.attr in METHODS:
                recv = ast.unparse(node.func.value)
                if node.func.attr == "spawn" and recv.endswith("Z"):
                    continue
                if recv in ("np", "math") or recv.startswith("np.") and not recv.startswith("np.random.default_rng("):
                    continue
                out.add((f.name, node.lineno, node.func.attr))
    return out


def test_draw_site_inventory_covers_every_engine_draw():
    """tools/phase3/rng_draw_sites.tsv names a stream for every draw call in the engine, and
    nothing else: a new or moved draw fails here until the inventory says which stream owns it."""
    with open(ROOT / "tools/phase3/rng_draw_sites.tsv", newline="") as fh:
        rows = list(csv.DictReader(fh, delimiter="\t"))
    listed = {(r["file"], int(r["line"]), r["method"]) for r in rows}
    found = _engine_calls()
    assert found - listed == set(), f"draws with no inventory row: {sorted(found - listed)[:10]}"
    assert listed - found == set(), f"inventory rows with no draw: {sorted(listed - found)[:10]}"
    streams = {r["stream_id"] for r in csv.DictReader(open(ROOT / "tools/phase3/rng_streams.tsv"), delimiter="\t")}
    assert {r["stream_id"] for r in rows} <= streams
