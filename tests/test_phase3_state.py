"""Phase 3 B1: tick-zero state snapshots (tools/phase3/tickzero.py, export_state.py, compare_state.py,
rust/sim-core/src/state/).

The Rust round trip needs the zsim binary (cargo build --release in rust/); without it those tests
skip, unless ZSIM_REQUIRED=1 (CI) makes a missing binary a failure.
"""
from __future__ import annotations

import array
import json
import os
import subprocess
import sys
from collections import OrderedDict, deque
from pathlib import Path

import numpy as np
import pytest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools" / "phase3"))
import compare_state  # noqa: E402
import export_state as ex  # noqa: E402
import gen_rust_state  # noqa: E402
import tickzero as tz  # noqa: E402
import zsfx  # noqa: E402

ZSIM = ROOT / "rust" / "target" / "release" / "zsim"


def zsim(*args, ok=True):
    if not ZSIM.exists():
        if os.environ.get("ZSIM_REQUIRED") == "1":
            pytest.fail(f"{ZSIM} missing: cargo build --release in rust/")
        pytest.skip("zsim not built (cargo build --release in rust/)")
    r = subprocess.run([str(ZSIM), *map(str, args)], capture_output=True, text=True)
    if ok:
        assert r.returncode == 0, r.stderr
    return r


@pytest.fixture(scope="module")
def small(tmp_path_factory):
    """The small county as it ships (strain on), exported once."""
    sim, cap = ex.build(None, "small")
    path = tmp_path_factory.mktemp("tz") / "small.zsfx"
    ex.export(sim, cap, path)
    return sim, cap, path


def rewrite(src, dst, change):
    """A copy of a snapshot with change(header, arrays) applied."""
    head, arrays = zsfx.read(src)
    arrays = {k: np.array(v) for k, v in arrays.items()}
    head.pop("arrays")
    change(head, arrays)
    zsfx.write(dst, head, arrays, bool_as_u1=False)
    return dst


# ---------------------------------------------------------------------------- the inventory

def test_inventory_covers_every_field_of_every_branch():
    """Each constructor branch's fields are all classified, typed as the sim holds them, and keep
    their shape and reference rules; nothing stored is left with an unknown type."""
    scen = ["small", "small-nooutbreak", "small-off", "small-restore", "east", "county"]
    assert ex.main(["inventory", "--check", *sum((["--scenario", s] for s in scen), [])]) == 0


def test_an_unclassified_field_fails_the_check(small):
    sim, _, _ = small
    rows, classes = tz.walk(sim)
    inv = {f.path: f for f in tz.load_inventory()}
    del inv["sim.H.home"]
    probs = ex.check_rows(rows, classes, inv)
    assert any(p.startswith("sim.H.home: not in the inventory") for p in probs)
    sim.H.brand_new_field = 3                       # a field the inventory has never seen
    try:
        rows, classes = tz.walk(sim)
        probs = ex.check_rows(rows, classes, {f.path: f for f in tz.load_inventory()})
    finally:
        del sim.H.brand_new_field
    assert probs == ["sim.H.brand_new_field: not in the inventory (found value int)"]


def test_generated_rust_matches_the_inventory():
    assert gen_rust_state.main(["--check"]) == 0


# ---------------------------------------------------------------------------- the codec

@pytest.mark.parametrize("typ,value", [
    ("dict<int,set<int>>", {5: {3, 1}, -2: set()}),
    ("odict<tuple<int,bool>,tuple<nd<f4,1>,nd<i4,1>,float>>",
     OrderedDict([((3, True), (np.array([1.5, np.inf], np.float32), np.array([-9999, 2], np.int32), float("inf")))])),
    ("list<opt<str>>", ["née", None, ""]),
    ("struct<name?:str,x?:float,island_x?:float>", {"name": "Lake", "x": 0.1}),
    ("union<int,np.i8>", np.int64(7)),
    ("deque<tuple<float,float>>", deque([(1.0, -0.0)])),
    ("tuple<arr<i>,arr<d>>", (array.array("i", [3, 9]), array.array("d", [0.5]))),
    ("vtuple<int>", (1, 2, 3)),
    ("nd<b1,2>", np.array([[True, False]])),
    ("list<list<opt<union<int,str>>>>", [[5, "storm", None]]),
])
def test_values_decode_as_the_types_they_were(typ, value):
    t = tz.parse(typ)
    tz.conforms(value, t, "x")
    cols = {}
    tz.encode([value], t, "x", cols)
    back = tz.decode(tz.Columns(cols), t, "x", 1)[0]
    assert tz.infer(back) == tz.infer(value) or typ.startswith("union")
    assert repr(back) == repr(value)


def test_a_value_of_another_type_is_refused():
    with pytest.raises(tz.SchemaError, match=r"x\[1\]: expected int, found int64"):
        tz.conforms([1, np.int64(2)], tz.parse("list<int>"), "x")
    with pytest.raises(tz.SchemaError, match="keys"):
        tz.conforms({"b": 1, "a": 2}, tz.parse("struct<a:int,b:int>"), "x")


def test_config_json_keeps_bool_keys_tuples_and_float_bits():
    from zombiesim.config import Cfg
    c = Cfg.wrap({"restore": {True: False, "min_skill": 4.0}, "t": (1, 2), "x": 0.1 + 0.2, "big": float("inf")})
    s = tz.cfg_to_json(c)
    back = tz.cfg_from_json(s, Cfg.wrap)
    assert back == c and list(back["restore"]) == [True, "min_skill"] and type(back["t"]) is tuple
    assert tz.cfg_to_json(back) == s


# ---------------------------------------------------------------------------- export and restore

def test_exporting_changes_nothing(small, tmp_path):
    """The snapshot reads the sim and its generators without moving them: a sim exported (twice)
    steps exactly as one that never was."""
    from zombiesim.replay import rng_states, state_digest
    sim, cap, _ = small
    other, _ = ex.build(None, "small")
    before = (state_digest(sim), rng_states(sim))
    ex.export(sim, cap, tmp_path / "again.zsfx")
    assert (state_digest(sim), rng_states(sim)) == before == (state_digest(other), rng_states(other))
    for s in (sim, other):
        for _ in range(3):
            s.step()
    assert state_digest(sim) == state_digest(other)


def test_capturing_the_start_events_changes_nothing():
    """The constructor's events are captured through the log's own formatting; the sim is the same."""
    from zombiesim.config import load_config
    from zombiesim.replay import rng_states, state_digest
    from zombiesim.sim import Sim
    sim, cap = ex.build(None, "small")
    os.chdir(ROOT)
    plain = Sim(load_config("configs/small.yaml"), out_dir=None, verbose=False)
    assert state_digest(sim) == state_digest(plain) and rng_states(sim) == rng_states(plain)
    assert [json.loads(e)["k"] for e in cap["events"]] == ["start", "strain"]


def test_restore_matches_live(small):
    """A Sim rebuilt from the file alone has the live one's state digest (zombiesim.replay, which
    knows nothing of the format), its generators' positions, and logs the same events after."""
    r = ex.restore_check(small[2], steps=12)
    assert r["state_diff"] == [] and r["digest_live"] == r["digest_restored"]
    assert r["rng_live"] == r["rng_restored"] and len(r["rng_live"]) == 8
    assert r["events_live"] == r["events_restored"] and len(r["events_live"]) > 100
    assert r["log_before"] is None and r["log_after"] is None
    assert r["ok"]


def test_rebuilt_indexes_answer_alike(small):
    """What a load rebuilds (KD-trees, road graphs, edge index) answers every query as the original."""
    sim, _, path = small
    _, back = ex.restore(path)
    w0, w1 = sim.world, back.world
    assert w0.edge_of == w1.edge_of and list(w0.edge_of) == list(w1.edge_of)
    assert np.array_equal(w0.out_edges_sorted, w1.out_edges_sorted) and np.array_equal(w0.out_ptr, w1.out_ptr)
    pts = np.random.default_rng(0).uniform(0, w0.width, (500, 2))
    for t0, t1 in ((w0.node_tree, w1.node_tree), (w0.b_tree, w1.b_tree),
                   (sim.supplies.shop_tree, back.supplies.shop_tree), (sim.supplies.pharm_tree, back.supplies.pharm_tree)):
        for k in (1, 4):
            assert all(np.array_equal(a, b) for a, b in zip(t0.query(pts, k=k), t1.query(pts, k=k)))
    for g in ("g_drive_rev", "g_walk_rev"):
        a, b = getattr(sim.router, g), getattr(back.router, g)
        assert (a != b).nnz == 0 and np.array_equal(a.indptr, b.indptr) and np.array_equal(a.indices, b.indices)
    assert len(back.router._cache) == 0 and back.router.max_cache == sim.router.max_cache
    assert np.array_equal(back.router.blocked, sim.router.blocked) and back.router.version == sim.router.version
    for dest in (0, 7, w0.n_nodes - 1):
        for drive in (True, False):
            assert np.array_equal(sim.router._tree(dest, drive)[0], back.router._tree(dest, drive)[0])


def test_aliases_come_back_as_one_object(small):
    _, back = ex.restore(small[2])
    assert back.z_near is back.z_cnt3 and back.z_far is back.z_cnt3
    assert back.router.w is back.world and back.traffic.V is back.V and back.wounds.arms is back.arms
    assert all(getattr(back, k).sim is back for k in ("social", "ai", "util", "supplies", "restore"))


def test_a_changed_value_changes_the_restored_state(small, tmp_path):
    """Negative control for the restore check: one person's home moved, the digests part."""
    def change(head, arrays):
        arrays["sim.H.home#v"][17] = 5
    bad = rewrite(small[2], tmp_path / "bad.zsfx", change)
    r = ex.restore_check(bad, steps=0)
    assert not r["ok"] and r["state_diff"] == ["H.home"]


# ---------------------------------------------------------------------------- Rust and the comparator

def test_python_rust_python_round_trip(small, tmp_path):
    out = tmp_path / "rust.zsfx"
    info = json.loads(zsim("snapshot", small[2], "--out", out).stdout)
    assert info["people"] == small[0].H.n and info["start_events"] == 2
    r = compare_state.compare(small[2], out)
    assert r["identical"] and r["digest_a"] == r["digest_b"]
    ha, a = zsfx.read(small[2])
    hb, b = zsfx.read(out)
    assert set(a) == set(b) and all(a[k].dtype == b[k].dtype and a[k].tobytes() == b[k].tobytes() for k in a)
    assert {k for k in ha if ha[k] != hb.get(k)} == {"arrays", "provenance"}
    assert ex.restore_check(out, steps=6)["ok"]


def test_a_home_changed_in_rust_is_named(small, tmp_path):
    """Negative control: Rust moves person 17 to building 5; the comparator names the person and field."""
    out = tmp_path / "damaged.zsfx"
    zsim("snapshot", small[2], "--out", out, "--damage-home", "17:5")
    r = compare_state.compare(small[2], out)
    assert not r["identical"] and len(r["field_diffs"]) == 1
    d = r["field_diffs"][0]
    assert d["path"] == "sim.H.home" and d["where"].startswith("sim.H.home[17]") and d["n_diff"] == 1
    assert "person 17" in d["entity"] and small[0].H.name(17).split()[0] in d["entity"]
    assert compare_state.main([str(small[2]), str(out)]) == 1


@pytest.mark.parametrize("what,change,expect", [
    ("schema version", lambda h, a: h.update(schema_version=2), "version"),
    ("inventory", lambda h, a: h.update(schema_hash="0" * 64), "schema_hash"),
    ("shape", lambda h, a: a.update({"sim.H.home#s": np.array([9999], np.int64)}), "sim.H.home"),
    ("entity count", lambda h, a: a.update({"sim.H.home#s": np.array([9999], np.int64),
                                            "sim.H.home#v": a["sim.H.home#v"][:9999].copy()}),
     "sim.H.home: shape [9999], the inventory says [10000]"),
    ("household", lambda h, a: a["sim.H.hh#v"].__setitem__(17, 4006),
     "sim.H.hh[17] = 4006: not a household (0..4005)"),
    ("vehicle household", lambda h, a: a["sim.V.hh#v"].__setitem__(0, -1), "sim.V.hh[0] = -1: not a household"),
    ("reference", lambda h, a: a["sim.H.home#v"].__setitem__(3, 10**6), "sim.H.home[3] = 1000000"),
    ("extra column", lambda h, a: a.update({"sim.extra#v": np.zeros(1, np.int64)}), "no field reads"),
    ("missing column", lambda h, a: a.pop("sim.H.age#v"), "sim.H.age#v"),
    ("boolean", lambda h, a: a.update({"sim.H.male#v": a["sim.H.male#v"].view(np.uint8).copy()}), "sim.H.male#v"),
    ("offsets", lambda h, a: a["sim.H.first[]#o"].__setitem__(2, -1), "never decrease"),
])
def test_rust_refuses_a_broken_snapshot(small, tmp_path, what, change, expect):
    bad = rewrite(small[2], tmp_path / "bad.zsfx", change)
    r = zsim("snapshot", bad, ok=False)
    assert r.returncode == 2 and expect in r.stderr, (what, r.stderr)


BROKEN_RULES = [
    ("home out of range", lambda h, a: a["sim.H.home#v"].__setitem__(0, 10**6), "sim.H.home[0] = 1000000"),
    ("entity count", lambda h, a: a.update({"sim.H.home#s": np.array([9999], np.int64),
                                            "sim.H.home#v": a["sim.H.home#v"][:9999].copy()}),
     "sim.H.home: shape [9999], inventory says [sim.H.n] = [10000]"),
    ("household past the last", lambda h, a: a["sim.H.hh#v"].__setitem__(17, 4006), "sim.H.hh[17] = 4006: not a household"),
    ("vehicle household", lambda h, a: a["sim.V.hh#v"].__setitem__(0, -1), "sim.V.hh[0] = -1: not a household"),
]


@pytest.mark.parametrize("what,change,expect", BROKEN_RULES)
def test_python_reader_refuses_broken_rules_before_building_a_sim(small, tmp_path, what, change, expect):
    """read_snapshot (and so restore) holds the file to the rules export holds the sim to."""
    assert len(small[0].H.hh_members) == 4006
    bad = rewrite(small[2], tmp_path / "bad.zsfx", change)
    with pytest.raises(tz.SchemaError, match=__import__("re").escape(expect)):
        ex.read_snapshot(bad)
    with pytest.raises(tz.SchemaError, match=__import__("re").escape(expect)):
        ex.restore(bad)
    r = compare_state.compare(small[2], bad)
    field = expect.split("[")[0].split(":")[0]           # the comparator flags the same field
    assert not r["identical"] and any(field in w for w in r["warnings"]), r["warnings"]


def test_the_last_household_is_a_household(small, tmp_path):
    """The bound is exact: household 4005 (the last) is accepted by both readers, 4006 is not."""
    sim, cap, path = small
    last = len(sim.H.hh_members) - 1
    ok = rewrite(path, tmp_path / "last.zsfx", lambda h, a: (a["sim.H.hh#v"].__setitem__(17, last),
                                                             a["sim.V.hh#v"].__setitem__(0, last)))
    _, vals = ex.read_snapshot(ok)
    assert vals["sim.H.hh"][17] == last
    zsim("snapshot", ok)
    r = compare_state.compare(path, ok)
    assert not [w for w in r["warnings"] if "household" in w]
    fresh, cap = ex.build(None, "small")   # and export refuses a sim holding one past the last
    fresh.H.hh[17] = last + 1
    with pytest.raises(tz.SchemaError, match="sim.H.hh\\[17\\] = 4006"):
        ex.export(fresh, cap, tmp_path / "x.zsfx")


def test_restore_check_compares_the_event_log(small, tmp_path):
    """Negative control for the log: one count changed, the emitted lines all the same, and still
    the restore check fails and names the count."""
    def change(head, arrays):
        o = arrays["sim.log.counts<k>#o"]
        b = arrays["sim.log.counts<k>#b"].tobytes()
        keys = [b[o[i]:o[i + 1]].decode() for i in range(len(o) - 1)]
        arrays["sim.log.counts<v>#v"][keys.index("start")] = 1_000_000
    bad = rewrite(small[2], tmp_path / "counts.zsfx", change)
    r = ex.restore_check(bad, steps=12)
    assert r["events_live"] == r["events_restored"] and len(r["events_live"]) > 100
    assert r["state_diff"] == [] and r["digest_live"] == r["digest_restored"]
    assert r["log_before"] == "log.counts['start']: live 1, restored 1000000"
    assert r["log_after"] == "log.counts['start']: live 1, restored 1000000"
    assert not r["ok"]
    assert ex.main(["restore", str(bad), "--steps", "2"]) == 1
    assert ex.restore_check(small[2], steps=2)["log_after"] is None


def test_python_refuses_what_rust_refuses(small, tmp_path):
    bad = rewrite(small[2], tmp_path / "v2.zsfx", lambda h, a: h.update(schema_version=2))
    with pytest.raises(tz.SchemaError, match="tickzero. v2"):
        ex.read_snapshot(bad)
    assert compare_state.main([str(small[2]), str(bad)]) == 2
    extra = rewrite(small[2], tmp_path / "x.zsfx", lambda h, a: a.update({"sim.extra#v": np.zeros(1, np.int64)}))
    with pytest.raises(tz.SchemaError, match="columns no field reads"):
        ex.read_snapshot(extra)
