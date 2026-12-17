"""Phase 3 routing fixtures: they regenerate exactly, Python replays them, and changed answers are caught.

The fixtures in tests/phase3/routing/ are what the Python router answered for hand-built edge cases
(tools/phase3/export_routing.py). The Rust port is checked against the same files
(rust/sim-core/tests/reference_fixtures.rs).
"""
from __future__ import annotations

import math
import sys
from pathlib import Path

import numpy as np
import pytest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools" / "phase3"))

import export_routing as er  # noqa: E402
import zsfx  # noqa: E402

FIXTURES = sorted((ROOT / "tests" / "phase3" / "routing").glob("*.zsfx"))


def test_the_edge_cases_regenerate_exactly(tmp_path):
    class A:
        dir = str(ROOT / "tests" / "phase3" / "routing")
        caches = [0, 1, 150, 2500]
    assert er.cmd_check(A) == 0


@pytest.mark.parametrize("path", FIXTURES, ids=lambda p: p.stem)
def test_python_replays_its_fixtures(path):
    head, arrs = zsfx.read(path)
    r = er.replay(head, arrs, int(head["cache_capacity"]))
    assert r["first_mismatch"] is None
    assert r["searches"] == r["searches_recorded"]
    assert r["search_counts_checked"] and r["first_search_count_mismatch"] is None


def _copy(arrs):
    return {k: np.array(v) for k, v in arrs.items()}


def test_negative_control_a_changed_route_or_distance_is_reported():
    head, arrs = zsfx.read(ROOT / "tests" / "phase3" / "routing" / "grid_ties_c150.zsfx")
    op = arrs["op"]
    k = int(np.flatnonzero((op == er.OP_PATH) & (arrs["path_len"] > 2))[3])
    bad = _copy(arrs)
    bad["path_nodes"][bad["path_off"][k] + 1] += 1
    m = er.replay(head, bad, 150)["first_mismatch"]
    assert m is not None and m["op"] == k and m["kind"] == "path"

    k = int(np.flatnonzero((op == er.OP_DISTANCE) & np.isfinite(arrs["dist"]))[0])
    bad = _copy(arrs)
    bad["dist"][k] = np.nextafter(bad["dist"][k], np.float32(np.inf))
    m = er.replay(head, bad, 150)["first_mismatch"]
    assert m is not None and m["op"] == k and m["kind"] == "distance"


def test_compare_reads_another_engines_answers(tmp_path, capsys):
    """`compare` (for Rust's `zsim replay --answers`): the fixture's own answers agree; one changed node doesn't."""
    fx_path = ROOT / "tests" / "phase3" / "routing" / "closures_c150.zsfx"
    head, arrs = zsfx.read(fx_path)
    op = arrs["op"]
    answers = {"op": op, "answered": (op <= er.OP_DISTANCE).astype(np.uint8), "dist": arrs["dist"],
               "path_off": arrs["path_off"], "path_len": arrs["path_len"], "path_nodes": np.array(arrs["path_nodes"])}
    good = zsfx.write(tmp_path / "good.zsfx", {"schema": "routing-answers", "schema_version": 1, "engine": "test"}, answers)

    class A:
        fixture, answers = str(fx_path), str(good)
    assert er.cmd_compare(A) == 0
    k = int(np.flatnonzero((op == er.OP_PATH) & (arrs["path_len"] > 1))[0])
    answers["path_nodes"][arrs["path_off"][k]] += 1
    A.answers = str(zsfx.write(tmp_path / "bad.zsfx", {"schema": "routing-answers", "schema_version": 1}, answers))
    assert er.cmd_compare(A) == 1
    assert f'"op": {k}' in capsys.readouterr().out


MIDRUN = ROOT / "tests" / "phase3" / "routing" / "midrun_small_s1_130_150.zsfx"
MIDRUN_ARGS = ["trace", "--set", "county.population=6000", "--set", "strain.enabled=false", "--seed", "1",
               "--record-from", "130", "--to-tick", "150"]


def _ring_world():
    m = 30
    xs = [100.0 * math.cos(2 * math.pi * i / m) for i in range(m)]
    ys = [100.0 * math.sin(2 * math.pi * i / m) for i in range(m)]
    return er.GraphWorld(xs, ys, er._both_ways([(i, (i + 1) % m, 21.0, 10.0) for i in range(m)]))


def _record(router, start, calls):
    rec = start(router)
    try:
        for src, dest in calls:
            router.path(src, dest, True)
    finally:
        rec.close()
    head = er._header(router, {"tick_from": None, "tick_to": None, "seed": None, "map": None, "map_hash": None,
                               "config_hash": None})
    return head, {**er.graph_arrays(router), **rec.arrays()}


def test_recording_mid_run_starts_with_no_trees():
    """Trees cached before recording would make the recorded search counts unreplayable."""
    from zombiesim.world import Router
    calls = [(5, 0), (9, 0), (3, 7), (12, 7)]
    stale = Router(_ring_world(), 150)
    for src, dest in calls:                  # the unrecorded steps: trees for 0 and 7 cached
        stale.path(src, dest, True)
    head, arrs = _record(stale, er.Recorder, calls)
    assert int(arrs["searches"].sum()) == 0  # the old way: everything answered from the stale trees
    assert er.replay(head, arrs, 150)["first_search_count_mismatch"] is not None

    warm = Router(_ring_world(), 150)
    for src, dest in calls:
        warm.path(src, dest, True)
    head, arrs = _record(warm, er.start_recording, calls)
    assert int(arrs["searches"].sum()) == 2   # the two destinations searched again
    r = er.replay(head, arrs, 150)
    assert r["first_mismatch"] is None and r["first_search_count_mismatch"] is None


def test_midrun_trace_regenerates_and_replays_call_by_call(tmp_path):
    """The reviewer's case: a small county recorded from tick 130. It regenerates exactly and Python
    replays it with the recorded search count on every call (Rust: rust/sim-core/tests)."""
    out = tmp_path / "mid.zsfx"
    assert er.main(MIDRUN_ARGS + ["-o", str(out)]) == 0
    h1, a1 = zsfx.read(out)
    h0, a0 = zsfx.read(MIDRUN)
    assert {k: v for k, v in h1.items() if k not in er.VOLATILE | {"engine_tick_ms"}} == \
        {k: v for k, v in h0.items() if k not in er.VOLATILE | {"engine_tick_ms"}}
    assert sorted(a1) == sorted(a0) and all(a1[k].tobytes() == a0[k].tobytes() for k in a0)
    r = er.replay(h0, a0, int(h0["cache_capacity"]))
    assert r["search_counts_checked"] and r["first_search_count_mismatch"] is None and r["first_mismatch"] is None
    assert r["searches"] < r["calls"]        # some calls are answered from trees cached during the trace


def test_negative_control_search_counts_moved_between_calls_are_reported(tmp_path, capsys):
    """Moving one search from call 0 to call 15 keeps the total (57) but must fail per call."""
    path = ROOT / "tests" / "phase3" / "routing" / "grid_ties_c150.zsfx"
    head, arrs = zsfx.read(path)
    bad = _copy(arrs)
    bad["searches"][0] -= 1
    bad["searches"][15] += 1
    assert int(bad["searches"].sum()) == int(arrs["searches"].sum()) == 57
    r = er.replay(head, bad, 150)
    assert r["first_mismatch"] is None
    m = r["first_search_count_mismatch"]
    assert m is not None and m["op"] == 0 and m["recorded"] == int(arrs["searches"][0]) - 1
    p = zsfx.write(tmp_path / "bad.zsfx", head, bad)
    assert er.main(["replay", str(p)]) == 1
    assert "DIFFER" in capsys.readouterr().out
    # answers can still be compared at another cache size, without the per-call counts
    assert er.main(["replay", str(p), "--cache", "0"]) == 0
    assert "not compared" in capsys.readouterr().out
