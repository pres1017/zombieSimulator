"""Phase 3 C1: the world stage (clock and world updates up to field emission) in Rust against the
Python reference, on controlled inputs.

Each scenario in tools/phase3/c1_scenarios.py builds a native start (`zsim start`, small county),
applies its state patches once (the input both engines read), runs only the world stage for its
ticks in both engines (`c1_python.py`, `zsim step`) and requires the two results to be the same
state field for field, events included, with the scenario's events at the expected ticks. A
negative control checks that the comparison notices a different world.

The comparison with Python runs only with ZSIM_PARITY=1 (tests/parity.py); what each scenario expects is checked always.

Needs the zsim binary (cargo build --release in rust/); skips without it unless ZSIM_REQUIRED=1.
"""
from __future__ import annotations

import os
import subprocess
import sys
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools" / "phase3"))
import c1_scenarios as c1  # noqa: E402
import parity  # noqa: E402

ZSIM = ROOT / "rust" / "target" / "release" / "zsim"


@pytest.fixture(scope="module")
def zsim():
    if not ZSIM.exists():
        if os.environ.get("ZSIM_REQUIRED") == "1":
            pytest.fail(f"{ZSIM} missing: cargo build --release in rust/")
        pytest.skip("zsim not built (cargo build --release in rust/)")
    return str(ZSIM)


@pytest.mark.parametrize("name", list(c1.SCENARIOS))
def test_world_stage(name, zsim, tmp_path):
    x = c1.run(name, zsim, tmp_path, "small", None, python=parity.ON)
    if parity.ON:
        assert x["identical"], x["compare"]
        assert x["events_same"], (x["events_py"], x["events_rs"])
    assert not x["misses"], x["misses"]


@parity.only
def test_the_comparison_notices_a_different_world(zsim, tmp_path):
    c1.run("default", zsim, tmp_path, "small", None)
    c1.run("storm", zsim, tmp_path, "small", None)
    r = subprocess.run([sys.executable, "tools/phase3/compare_state.py", str(tmp_path / "small-storm-py.zsfx"),
                        str(tmp_path / "small-default-rs.zsfx")], cwd=ROOT, capture_output=True, text=True)
    assert r.returncode == 1, r.stdout + r.stderr
    assert "sim.util" in r.stdout


def test_resumed_runs_keep_the_partial_tick_count(zsim, tmp_path):
    """Both harnesses carry provenance.partial_ticks across a save and resume (and a zero-tick re-save)."""
    import json
    import zsfx

    c1.run("alert", zsim, tmp_path, "small", None, python=False)
    inp = tmp_path / "small-alert-input.zsfx"
    py = [sys.executable, "tools/phase3/c1_python.py"]
    env = dict(os.environ, OPENBLAS_NUM_THREADS="1")

    def go(cmd):
        r = subprocess.run(cmd, cwd=ROOT, env=env, capture_output=True, text=True)
        assert r.returncode == 0, r.stderr
        return r.stdout

    def count(p):
        return zsfx.read(str(p))[0]["provenance"].get("partial_ticks")

    go([zsim, "step", str(inp), "--ticks", "30", "-o", str(tmp_path / "a.zsfx")])
    go([zsim, "step", str(tmp_path / "a.zsfx"), "--ticks", "0", "-o", str(tmp_path / "a0.zsfx")])
    out = json.loads(go([zsim, "step", str(tmp_path / "a0.zsfx"), "--ticks", "18", "-o", str(tmp_path / "rs.zsfx")]))
    assert (out["partial_ticks"], out["partial_ticks_total"]) == (18, 48)
    go(py + [str(tmp_path / "a.zsfx"), "--ticks", "18", "-o", str(tmp_path / "py.zsfx")])
    go([zsim, "step", str(inp), "--ticks", "48", "-o", str(tmp_path / "whole.zsfx")])
    assert count(tmp_path / "a0.zsfx")["count"] == 30
    for p in ("rs.zsfx", "py.zsfx", "whole.zsfx"):
        assert count(tmp_path / p)["count"] == 48, p
        assert count(tmp_path / p)["stages"] == ["world"], p
    assert count(inp) is None
    r = subprocess.run([sys.executable, "tools/phase3/compare_state.py", str(tmp_path / "py.zsfx"),
                        str(tmp_path / "whole.zsfx")], cwd=ROOT, capture_output=True, text=True)
    assert r.returncode == 0, r.stdout
