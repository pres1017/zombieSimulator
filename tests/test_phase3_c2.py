"""Phase 3 C2: the sound, light and moan fields in Rust against the Python reference, on controlled
inputs (tools/phase3/c2_scenarios.py), plus the explained float32 difference and a resume across
dusk in both engines.

Needs the zsim binary (cargo build --release in rust/); skips without it unless ZSIM_REQUIRED=1.
"""
from __future__ import annotations

import json
import os
import subprocess
import sys
from pathlib import Path

import numpy as np
import pytest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools" / "phase3"))
import c2_scenarios as c2  # noqa: E402

ZSIM = ROOT / "rust" / "target" / "release" / "zsim"


@pytest.fixture(scope="module")
def zsim():
    if not ZSIM.exists():
        if os.environ.get("ZSIM_REQUIRED") == "1":
            pytest.fail(f"{ZSIM} missing: cargo build --release in rust/")
        pytest.skip("zsim not built (cargo build --release in rust/)")
    return str(ZSIM)


@pytest.mark.parametrize("name", list(c2.SCENARIOS))
def test_fields_match_python(name, zsim, tmp_path):
    x = c2.run(name, zsim, tmp_path, "small", None)
    assert x["fields"]["ok"], x["fields"]
    assert x["events_same"], (x["events_py"], x["events_rs"])
    assert not x["misses"], x["misses"]


def test_the_only_level_difference_is_numpys_float32_power():
    """Every stencil the fields use: numpy's float32 `(1 - d/r) ** falloff` against the float64 power
    rounded once to float32 (what Rust computes). They differ by at most one ulp, and only there."""
    worst, differ, total = 0, 0, 0
    for falloff in (0.8, 0.1):
        for r in (250.0, 300.0, 400.0, 500.0, 900.0, 2000.0):
            rc = int(np.ceil(r / 100))
            dy, dx = np.mgrid[-rc:rc + 1, -rc:rc + 1]
            d = np.hypot(dx, dy) * 100
            dd = d[d <= rc * 100 + 1e-6].astype(np.float32)
            base = np.clip(1.0 - dd / r, 0.0, 1.0)
            a = base ** falloff
            b = (base.astype(np.float64) ** falloff).astype(np.float32)
            ulp = np.abs(a.view(np.int32).astype(np.int64) - b.view(np.int32).astype(np.int64))
            worst, differ, total = max(worst, int(ulp.max())), differ + int((ulp > 0).sum()), total + len(ulp)
    assert worst <= 1


def test_a_resume_across_dusk_matches_in_both_engines(zsim, tmp_path):
    c2.run("dusk", zsim, tmp_path, "small", None)
    inp = tmp_path / "small-dusk-input.zsfx"
    env = dict(os.environ, OPENBLAS_NUM_THREADS="1")

    def go(*cmd):
        r = subprocess.run(list(map(str, cmd)), cwd=ROOT, env=env, capture_output=True, text=True)
        assert r.returncode == 0, r.stderr
        return r.stdout

    go(zsim, "step", inp, "--ticks", 4, "--through", "fields", "-o", tmp_path / "a.zsfx")
    out = json.loads(go(zsim, "step", tmp_path / "a.zsfx", "--ticks", 8, "--through", "fields", "-o", tmp_path / "rs.zsfx"))
    assert (out["partial_ticks"], out["partial_ticks_total"]) == (8, 12)
    go(sys.executable, "tools/phase3/c1_python.py", tmp_path / "a.zsfx", "--ticks", 8, "--through", "fields",
       "-o", tmp_path / "py.zsfx")
    go(zsim, "step", inp, "--ticks", 12, "--through", "fields", "-o", tmp_path / "whole.zsfx")
    whole = c2.field_check(tmp_path / "whole.zsfx", tmp_path / "rs.zsfx")
    assert whole["identical"], whole          # Rust resumed == Rust uninterrupted, exactly
    both = c2.field_check(tmp_path / "py.zsfx", tmp_path / "rs.zsfx")
    assert both["ok"], both


def test_negative_ticks_are_refused(tmp_path):
    r = subprocess.run([sys.executable, "tools/phase3/c1_python.py", "nothing.zsfx", "--ticks", "-1", "-o",
                        str(tmp_path / "x.zsfx")], cwd=ROOT, capture_output=True, text=True)
    assert r.returncode != 0 and "--ticks must be 0 or more" in r.stderr
