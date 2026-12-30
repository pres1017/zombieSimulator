"""Phase 3 C2: the sound, light and moan fields in Rust against the Python reference, on controlled
inputs (tools/phase3/c2_scenarios.py), compared exactly; the harness's correctly rounded falloff;
a resume across dusk in both engines.

The comparison with Python runs only with ZSIM_PARITY=1 (tests/parity.py); what each scenario expects is checked always.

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
import parity  # noqa: E402
import tickzero as tz  # noqa: E402

ZSIM = ROOT / "rust" / "target" / "release" / "zsim"


@pytest.fixture(scope="module")
def zsim():
    if not ZSIM.exists():
        if os.environ.get("ZSIM_REQUIRED") == "1":
            pytest.fail(f"{ZSIM} missing: cargo build --release in rust/")
        pytest.skip("zsim not built (cargo build --release in rust/)")
    return str(ZSIM)


@pytest.mark.parametrize("name", list(c2.SCENARIOS))
def test_fields(name, zsim, tmp_path):
    x = c2.run(name, zsim, tmp_path, "small", None, python=parity.ON)
    if parity.ON:
        assert x["fields"]["ok"], x["fields"]
        assert x["events_same"], (x["events_py"], x["events_rs"])
    assert not x["misses"], x["misses"]


def test_the_harness_takes_the_correctly_rounded_falloff_power():
    """numpy's SIMD float32 power is not correctly rounded and varies by CPU (1 ulp off here, 2 on
    CI's runners). The reference harness, like Rust, takes the falloff power in float64 and rounds
    once: one emitter's stamp must be exactly loud * f32(f64(1 - d/r) ** falloff) in every cell."""
    import c1_python
    tz.use_engine(None)
    c1_python.patch_engine()
    from zombiesim.sound import Field
    for falloff in (0.8, 0.5):
        for r in (250.0, 400.0, 900.0):
            f = Field(5000.0, 5000.0, 100.0, falloff)
            f.emit(2550.0, 2550.0, r, 0.6, 3, 7)
            f.build()
            lit = np.flatnonzero(f.level > 0)
            cx, cy = lit % f.nx - 25, lit // f.nx - 25
            dd = (np.hypot(cx, cy) * 100.0).astype(np.float32)
            base = np.clip(1.0 - dd / np.float32(r), 0.0, 1.0).astype(np.float32)
            want = np.float32(0.6) * (base.astype(np.float64) ** falloff).astype(np.float32)
            assert len(lit) > 1 and np.array_equal(f.level[lit], want), (falloff, r)


def test_a_resume_across_dusk_matches_in_both_engines(zsim, tmp_path):
    c2.run("dusk", zsim, tmp_path, "small", None, python=False)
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
    assert both["identical"], both


def test_negative_ticks_are_refused(tmp_path):
    r = subprocess.run([sys.executable, "tools/phase3/c1_python.py", "nothing.zsfx", "--ticks", "-1", "-o",
                        str(tmp_path / "x.zsfx")], cwd=ROOT, capture_output=True, text=True)
    assert r.returncode != 0 and "--ticks must be 0 or more" in r.stderr


# ---------------------------------------------------------------- files written before C2

PRE_C2 = "86218afc31e8430a5beb67ac2b393dc1d7a62de0d0079b59a5044f3900ab923b"


def as_hash(src, dst, h, extra_arrays=None, extra_fields=()):
    """Rewrite a file under another schema hash. With the pre-C2 hash this is exactly what the pre-C2
    writers produced: C2 only added two conditional fields, absent until a dog warns, and the old
    build's `zsim start` output was checked to be this file byte for byte apart from the hash."""
    import zsfx
    head, arrays = zsfx.read(src)
    head = {k: v for k, v in head.items() if k != "arrays"}
    head["schema_hash"] = h
    # fields added since that schema (C4a's ties and evidence) were not in files written under it
    gone = set(tz._C4A_ADDED) if h in tz.PREVIOUS_HASHES else set()
    if gone and not extra_fields:
        head["fields"] = [f for f in head["fields"] if f not in gone]
        arrays = {k: v for k, v in arrays.items() if not any(k == g or k.startswith(g + "#") or k.startswith(g + ".")
                                                             or k.startswith(g + "[") for g in gone)}
    if extra_fields:
        head["fields"] = list(head["fields"]) + list(extra_fields)
        arrays = {**arrays, **(extra_arrays or {})}
    zsfx.write(dst, head, arrays, bool_as_u1=False)
    return dst


def test_pre_c2_files_are_read_and_resume_intact(zsim, tmp_path):
    """A pre-C2 start and a C1 file resumed from it (events, generators, partial-tick provenance):
    both engines read them, and runs from them match runs from current files exactly."""
    env = dict(os.environ, OPENBLAS_NUM_THREADS="1")

    def go(*cmd):
        r = subprocess.run(list(map(str, cmd)), cwd=ROOT, env=env, capture_output=True, text=True)
        assert r.returncode == 0, r.stderr
        return r.stdout

    t = tmp_path
    go(zsim, "start", "--config", "configs/small.yaml", "--set", "time.broadcast_after_infected=1",
       "--set", "time.alert_delay_hours=0.5", "-o", t / "start.zsfx")
    as_hash(t / "start.zsfx", t / "old-start.zsfx", PRE_C2)
    # C1 from the old start, saved as the pre-C2 build saved it
    go(zsim, "step", t / "old-start.zsfx", "--ticks", 12, "-o", t / "c1.zsfx")
    as_hash(t / "c1.zsfx", t / "old-c1.zsfx", PRE_C2)
    # the same from current files
    go(zsim, "step", t / "start.zsfx", "--ticks", 12, "-o", t / "new-c1.zsfx")
    import zsfx
    ho, hn = zsfx.read(t / "old-c1.zsfx")[0], zsfx.read(t / "new-c1.zsfx")[0]
    assert ho["events"] == hn["events"] and any('"k":"alert"' in e for e in ho["events"])
    assert ho["provenance"]["partial_ticks"]["count"] == 12
    # resumed through the fields in Rust and in the Python harness
    out = json.loads(go(zsim, "step", t / "old-c1.zsfx", "--ticks", 6, "--through", "fields", "-o", t / "rs.zsfx"))
    assert (out["partial_ticks"], out["partial_ticks_total"]) == (6, 18)
    go(zsim, "step", t / "new-c1.zsfx", "--ticks", 6, "--through", "fields", "-o", t / "rs-new.zsfx")
    assert c2.field_check(t / "rs-new.zsfx", t / "rs.zsfx")["identical"]
    h = zsfx.read(t / "rs.zsfx")[0]
    assert h["events"][:len(ho["events"])] == ho["events"]
    assert h["provenance"]["partial_ticks"]["count"] == 18
    go(sys.executable, "tools/phase3/c1_python.py", t / "old-c1.zsfx", "--ticks", 6, "--through", "fields",
       "-o", t / "py.zsfx")
    res = c2.field_check(t / "py.zsfx", t / "rs.zsfx")
    assert not res["other_diffs"] and not res["levels"], res
    # written back with the current hash
    assert h["schema_hash"] != PRE_C2


def test_unknown_and_inconsistent_schema_hashes_are_refused(zsim, tmp_path):
    import export_state as ex
    import numpy as np
    t = tmp_path
    subprocess.run([zsim, "start", "--config", "configs/small.yaml", "-o", str(t / "start.zsfx")], cwd=ROOT,
                   check=True, capture_output=True)
    bad = [as_hash(t / "start.zsfx", t / "unknown.zsfx", "0" * 64),
           # the pre-C2 hash on a file holding a field added since
           as_hash(t / "start.zsfx", t / "liar.zsfx", PRE_C2, {"sim.b_dog_logged.keys": np.zeros(0, np.int64),
                                                              "sim.b_dog_logged.values": np.zeros(0, np.int64)},
                   ("sim.b_dog_logged",))]
    for f in bad:
        r = subprocess.run([zsim, "step", str(f), "--ticks", "0", "-o", str(t / "x.zsfx")], cwd=ROOT,
                           capture_output=True, text=True)
        assert r.returncode != 0 and "schema_hash" in r.stderr, (f, r.stderr)
        with pytest.raises(Exception, match="schema_hash"):
            ex.read_snapshot(f)
