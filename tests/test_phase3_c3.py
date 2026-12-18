"""Phase 3 C3: the undead stage in Rust against the Python reference, on controlled inputs
(tools/phase3/c3_scenarios.py), compared exactly; the z_near alias giving way to counts of its own
at the first full recount, read right by the next tick's dogs and roadblocks, across a save; files
written before C3 still read.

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
sys.path.insert(0, str(ROOT / "tests"))
import c3_scenarios as c3  # noqa: E402
import export_state as ex  # noqa: E402

ZSIM = ROOT / "rust" / "target" / "release" / "zsim"
ENV = dict(os.environ, OPENBLAS_NUM_THREADS="1")
C2_HASH = "0777d585f7159c9ead5fe2a4393a20572f09222b82759f07f2e094a165223b58"


@pytest.fixture(scope="module")
def zsim():
    if not ZSIM.exists():
        if os.environ.get("ZSIM_REQUIRED") == "1":
            pytest.fail(f"{ZSIM} missing: cargo build --release in rust/")
        pytest.skip("zsim not built (cargo build --release in rust/)")
    return str(ZSIM)


def go(*cmd) -> str:
    r = subprocess.run(list(map(str, cmd)), cwd=ROOT, env=ENV, capture_output=True, text=True)
    assert r.returncode == 0, r.stderr[-3000:]
    return r.stdout


def same(a, b) -> bool:
    return "IDENTICAL" in go(sys.executable, "tools/phase3/compare_state.py", a, b)


SMALL = [k for k, v in c3.SCENARIOS.items() if v[4] is None and k not in ("sparse", "crowded")]


@pytest.mark.parametrize("name", SMALL)
def test_the_undead_match_python(name, zsim, tmp_path):
    x = c3.run(name, zsim, tmp_path, "small", None)
    assert x["identical"], x["compare"]
    assert x["events_same"], (x["events_py"], x["events_rs"])
    assert not x["misses"], x["misses"]


@pytest.mark.parametrize("name", ["walls8", "walls9"])
def test_the_wall_sweep_on_east(name, zsim, tmp_path):
    x = c3.run(name, zsim, tmp_path, "east", None)
    assert x["identical"] and x["events_same"] and not x["misses"], (x["compare"], x["misses"])


def kinds_at(events, kind) -> list[int]:
    return [json.loads(e)["t"] for e in events if f'"k":"{kind}"' in e]


def test_z_near_alias_gives_way_at_the_first_recount_and_survives_a_save(zsim, tmp_path):
    """A zombie two cells from a dog's house (outside the 3x3, inside the 7x7). Tick 0's dogs read
    z_near = z_cnt3 (nothing counted yet): no bark. The undead stage recounts: z_near is an array of
    its own, saved as such. Resumed from the save, in either engine, tick 1's dogs read it and warn,
    exactly as in one run; a file saved before any recount keeps the alias."""
    c3.run("znear", zsim, tmp_path, "small", None)
    inp = tmp_path / "small-znear-input.zsfx"
    _, s0 = ex.restore(str(inp))
    assert s0.z_near is s0.z_cnt3 and s0.z_far is s0.z_cnt3
    # one tick, saved: the recount has run
    go(zsim, "step", inp, "--ticks", 1, "--through", "undead", "-o", tmp_path / "t1.zsfx")
    _, s1 = ex.restore(str(tmp_path / "t1.zsfx"))
    assert s1.z_near is not s1.z_cnt3 and s1.z_far is not s1.z_cnt3
    b = c3.dog_building(s0)
    c = s1.sound.cells(np.array([s1.world.b["x"][b]]), np.array([s1.world.b["y"][b]]))[0]
    assert s1.z_cnt3[c] == 0 and s1.z_near[c] >= 1 and s1.z_far[c] >= 1
    # the distinct counts: 3x3 within 7x7 within 17x17, everywhere
    assert (s1.z_cnt3 <= s1.z_near).all() and (s1.z_near <= s1.z_far).all()
    # resumed in Rust and in Python vs one run
    whole = json.loads(go(zsim, "step", inp, "--ticks", 3, "--through", "undead", "-o", tmp_path / "whole.zsfx"))
    rs = json.loads(go(zsim, "step", tmp_path / "t1.zsfx", "--ticks", 2, "--through", "undead", "-o", tmp_path / "rs.zsfx"))
    go(sys.executable, "tools/phase3/c1_python.py", tmp_path / "t1.zsfx", "--ticks", 2, "--through", "undead",
       "-o", tmp_path / "py.zsfx")
    assert same(tmp_path / "whole.zsfx", tmp_path / "rs.zsfx") and same(tmp_path / "py.zsfx", tmp_path / "rs.zsfx")
    assert 0 not in kinds_at(whole["events"], "dog_warning") and 1 in kinds_at(whole["events"], "dog_warning")
    assert 1 in kinds_at(rs["events"], "dog_warning")
    # saved before the first recount (world and fields only): still the alias, in both readers
    go(zsim, "step", inp, "--ticks", 1, "--through", "fields", "-o", tmp_path / "f1.zsfx")
    _, sf = ex.restore(str(tmp_path / "f1.zsfx"))
    assert sf.z_near is sf.z_cnt3
    import zsfx
    assert "sim.z_near" not in zsfx.read(tmp_path / "f1.zsfx")[0]["fields"]


def test_the_roadblock_reads_z_near_after_the_recount(zsim, tmp_path):
    """Thirteen of the dead two cells from a roadblock (outside its 3x3, inside its 7x7), placed
    once the posts are up. The undead stage of that tick recounts; the next tick's world stage
    reads z_near > 12 and the roadblock is overrun, in both engines, across a save. (C1 read
    z_cnt3 there, right only while the two were one array: it would never fire here.)"""
    t = tmp_path
    go(zsim, "start", "--config", "configs/small.yaml", "--set", "time.broadcast_after_infected=1",
       "--set", "time.alert_delay_hours=0.5", "-o", t / "start.zsfx")
    go(zsim, "step", t / "start.zsfx", "--ticks", 7, "--through", "undead", "-o", t / "t7.zsfx")
    _, s = ex.restore(str(t / "t7.zsfx"))
    assert s.posts, "no roadblocks after the alert"
    p = s.posts[0]
    x, y = c3.around(float(p["x"]) + 200.0, float(p["y"]), 13, 30, 31)
    patch = {"sim.world.b.dogs": 0, "sim.H.asleep": True,
             **c3.zpatch([{"x": x, "y": y, "interest": [50.0] * 13}])}
    (t / "patch.json").write_text(json.dumps(patch))
    go(sys.executable, "tools/phase3/c1_python.py", t / "t7.zsfx", "--ticks", 0, "--patch", f"@{t / 'patch.json'}",
       "-o", t / "in.zsfx")
    rs = json.loads(go(zsim, "step", t / "in.zsfx", "--ticks", 1, "--through", "undead", "-o", t / "t8.zsfx"))
    assert not kinds_at(rs["events"], "roadblock_overrun")       # tick 7 read the old counts
    _, s8 = ex.restore(str(t / "t8.zsfx"))
    c = s8.sound.cells(np.array([p["x"]]), np.array([p["y"]]))[0]
    assert s8.z_cnt3[c] <= 12 < s8.z_near[c]
    rs2 = json.loads(go(zsim, "step", t / "t8.zsfx", "--ticks", 2, "--through", "undead", "-o", t / "rs.zsfx"))
    assert kinds_at(rs2["events"], "roadblock_overrun") == [8]
    go(sys.executable, "tools/phase3/c1_python.py", t / "t8.zsfx", "--ticks", 2, "--through", "undead", "-o", t / "py.zsfx")
    assert same(t / "py.zsfx", t / "rs.zsfx")


def test_a_save_mid_horde_resumes_exactly(zsim, tmp_path):
    """A save between the horde's first count (tick 0) and its announcement (tick 36): resumed in
    Rust and in Python it is the same as one run (ids, the siege record, the generator)."""
    c3.run("hordes", zsim, tmp_path, "small", None)
    inp = tmp_path / "small-hordes-input.zsfx"
    go(zsim, "step", inp, "--ticks", 20, "--through", "undead", "-o", tmp_path / "a.zsfx")
    go(zsim, "step", tmp_path / "a.zsfx", "--ticks", 20, "--through", "undead", "-o", tmp_path / "rs.zsfx")
    go(zsim, "step", inp, "--ticks", 40, "--through", "undead", "-o", tmp_path / "whole.zsfx")
    go(sys.executable, "tools/phase3/c1_python.py", tmp_path / "a.zsfx", "--ticks", 20, "--through", "undead",
       "-o", tmp_path / "py.zsfx")
    assert same(tmp_path / "whole.zsfx", tmp_path / "rs.zsfx") and same(tmp_path / "py.zsfx", tmp_path / "rs.zsfx")
    _, s = ex.restore(str(tmp_path / "rs.zsfx"))
    assert any(v["ok"] for v in s.hordes.h.values()) and s.hordes.sieges


def test_two_runs_are_the_same(zsim, tmp_path):
    """Native determinism: the crowded case twice, byte for byte."""
    c3.run("crowded", zsim, tmp_path, "small", None)
    inp = tmp_path / "small-crowded-input.zsfx"
    a = json.loads(go(zsim, "step", inp, "--ticks", 12, "--through", "undead", "--quiet", "-o", tmp_path / "a.zsfx"))
    b = json.loads(go(zsim, "step", inp, "--ticks", 12, "--through", "undead", "--quiet", "-o", tmp_path / "b.zsfx"))
    assert a["sha256"] == b["sha256"]


# ---------------------------------------------------------------- files written before C3

def test_c2_files_are_read_and_resume_intact(zsim, tmp_path):
    """A file from C2 (saved after fields, z_near still the alias, no scent or sweep records) under
    the C2 schema hash: both engines read it and run the undead stage on from it exactly as from
    the current file; written back under the current hash."""
    from test_phase3_c2 import as_hash
    import zsfx
    c3.run("znear", zsim, tmp_path, "small", None)
    t = tmp_path
    go(zsim, "step", t / "small-znear-input.zsfx", "--ticks", 2, "--through", "fields", "-o", t / "c2.zsfx")
    as_hash(t / "c2.zsfx", t / "old.zsfx", C2_HASH)
    go(zsim, "step", t / "old.zsfx", "--ticks", 3, "--through", "undead", "-o", t / "rs-old.zsfx")
    go(zsim, "step", t / "c2.zsfx", "--ticks", 3, "--through", "undead", "-o", t / "rs-new.zsfx")
    go(sys.executable, "tools/phase3/c1_python.py", t / "old.zsfx", "--ticks", 3, "--through", "undead",
       "-o", t / "py.zsfx")
    assert same(t / "rs-new.zsfx", t / "rs-old.zsfx") and same(t / "py.zsfx", t / "rs-old.zsfx")
    assert zsfx.read(t / "rs-old.zsfx")[0]["schema_hash"] != C2_HASH
    # the C2 hash on a file holding a field C2 never stored is refused
    liar = as_hash(t / "rs-new.zsfx", t / "liar.zsfx", C2_HASH)
    head = zsfx.read(liar)[0]
    assert "sim.z_near" in head["fields"]
    r = subprocess.run([zsim, "step", str(liar), "--ticks", "0", "-o", str(t / "x.zsfx")], cwd=ROOT,
                       capture_output=True, text=True)
    assert r.returncode != 0 and "schema_hash" in r.stderr
