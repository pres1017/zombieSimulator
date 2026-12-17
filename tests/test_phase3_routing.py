"""Phase 3 routing fixtures: they regenerate exactly, Python replays them, and changed answers are caught.

The fixtures in tests/phase3/routing/ are what the Python router answered for hand-built edge cases
(tools/phase3/export_routing.py). The Rust port is checked against the same files
(rust/sim-core/tests/reference_fixtures.rs).
"""
from __future__ import annotations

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
