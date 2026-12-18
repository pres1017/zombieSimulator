"""Phase 3 C1: the world stage (clock and world updates up to field emission) in Rust against the
Python reference, on controlled inputs.

Each scenario in tools/phase3/c1_scenarios.py builds a native start (`zsim start`, small county),
applies its state patches once (the input both engines read), runs only the world stage for its
ticks in both engines (`c1_python.py`, `zsim step`) and requires the two results to be the same
state field for field, events included, with the scenario's events at the expected ticks. A
negative control checks that the comparison notices a different world.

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

ZSIM = ROOT / "rust" / "target" / "release" / "zsim"


@pytest.fixture(scope="module")
def zsim():
    if not ZSIM.exists():
        if os.environ.get("ZSIM_REQUIRED") == "1":
            pytest.fail(f"{ZSIM} missing: cargo build --release in rust/")
        pytest.skip("zsim not built (cargo build --release in rust/)")
    return str(ZSIM)


@pytest.mark.parametrize("name", list(c1.SCENARIOS))
def test_world_stage_matches_python(name, zsim, tmp_path):
    x = c1.run(name, zsim, tmp_path, "small", None)
    assert x["identical"], x["compare"]
    assert x["events_same"], (x["events_py"], x["events_rs"])
    assert not x["misses"], x["misses"]


def test_the_comparison_notices_a_different_world(zsim, tmp_path):
    c1.run("default", zsim, tmp_path, "small", None)
    c1.run("storm", zsim, tmp_path, "small", None)
    r = subprocess.run([sys.executable, "tools/phase3/compare_state.py", str(tmp_path / "small-storm-py.zsfx"),
                        str(tmp_path / "small-default-rs.zsfx")], cwd=ROOT, capture_output=True, text=True)
    assert r.returncode == 1, r.stdout + r.stderr
    assert "sim.util" in r.stdout
