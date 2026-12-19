"""Phase 3 C4c: routines in Rust (`zsim step --through routine`) as the command line runs them:
finding the run's weekly plans (the companion file `zsim start --native` writes) next to a save,
refusing plans that are missing or belong to another start, keeping legacy snapshots' routines
explicitly unknown, an exact resume across the morning's departures, and the household trace
changing nothing. The scenario tests (school morning, carers, discharge, rollover, tick length,
unreachable places) are Rust tests: rust/sim-core/tests/routine.rs.

Needs the zsim binary (cargo build --release in rust/); skips without it unless ZSIM_REQUIRED=1.
"""
from __future__ import annotations

import json
import shutil
import subprocess
import sys
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools" / "phase3"))
sys.path.insert(0, str(ROOT / "tests"))
from test_phase3_c4a import ENV, go, load, same, zsim  # noqa: E402,F401  (zsim: the fixture)

MONDAY = ["--set", "run.start_day_of_week=0", "--set", "run.start_hour=6.5", "--set", "run.outbreak=false"]


def fails(*cmd) -> str:
    r = subprocess.run(list(map(str, cmd)), cwd=ROOT, env=ENV, capture_output=True, text=True)
    assert r.returncode != 0, "expected a refusal"
    return r.stderr


@pytest.fixture(scope="module")
def start(zsim, tmp_path_factory):
    d = tmp_path_factory.mktemp("c4c")
    go(zsim, "start", "--config", "configs/small.yaml", *MONDAY, "-o", d / "mon.zsfx", "--native", d / "mon.native.zsfx")
    return d / "mon.zsfx", d / "mon.native.zsfx"


def step(zsim, src, ticks, out, *extra) -> dict:
    return json.loads(go(zsim, "step", src, "--ticks", ticks, "--through", "routine", "--quiet", "-o", out, *extra))


def test_the_companion_is_found_next_to_the_start(zsim, start, tmp_path):
    tz, native = start
    out = step(zsim, tz, 8, tmp_path / "a.zsfx")
    assert out["native_plans"]["resolved"] == "found"
    assert Path(out["native_plans"]["file"]).name == native.name


def test_a_save_names_its_plans_and_resumes_exactly(zsim, start, tmp_path):
    tz, native = start
    one = step(zsim, tz, 24, tmp_path / "one.zsfx")
    # saved in another folder: the companion is not next to it until copied there
    d = tmp_path / "saves"
    d.mkdir()
    step(zsim, tz, 10, d / "ten.zsfx")
    err = fails(zsim, "step", d / "ten.zsfx", "--ticks", 1, "--through", "routine", "-o", tmp_path / "x.zsfx")
    assert "weekly plans" in err and "mon.native.zsfx" in err
    shutil.copy(native, d / native.name)
    two = step(zsim, d / "ten.zsfx", 14, tmp_path / "two.zsfx")
    assert two["native_plans"]["resolved"] == "found"
    assert same(tmp_path / "one.zsfx", tmp_path / "two.zsfx")
    assert one["events"][-5:] == two["events"][-5:] or not one["events"]
    h1 = load(tmp_path / "one.zsfx")
    assert int(h1.H.moving.sum()) > 0, "the morning's trips are pending at 08:30"


def test_another_starts_plans_are_refused(zsim, start, tmp_path):
    tz, _ = start
    go(zsim, "start", "--config", "configs/small.yaml", *MONDAY, "--set", "run.seed=2", "-o", tmp_path / "o.zsfx",
       "--native", tmp_path / "other.native.zsfx")
    err = fails(zsim, "step", tz, "--ticks", 1, "--through", "routine", "--native", tmp_path / "other.native.zsfx")
    assert "another start" in err
    # nor are a save's plans swapped for another copy that differs
    step(zsim, tz, 2, tmp_path / "s.zsfx")
    err = fails(zsim, "step", tmp_path / "s.zsfx", "--ticks", 1, "--through", "routine",
                "--native", tmp_path / "other.native.zsfx")
    assert "another start" in err


def test_stages_before_routines_need_no_plans(zsim, start, tmp_path):
    tz, _ = start
    lone = tmp_path / "lone.zsfx"
    shutil.copy(tz, lone)
    out = json.loads(go(zsim, "step", lone, "--ticks", 2, "--through", "refuge", "--quiet"))
    assert "native_plans" not in out
    err = fails(zsim, "step", lone, "--ticks", 1, "--through", "routine")
    assert "weekly plans" in err


def test_a_legacy_snapshot_keeps_routines_unknown(zsim, tmp_path):
    """A Python-made tick zero has no weekly plans: nothing is invented, and the run says so."""
    p = tmp_path / "legacy.zsfx"
    go(sys.executable, "tools/phase3/export_state.py", "export", "--config", "configs/small.yaml",
       "--set", "run.start_hour=6.5", "-o", p)
    out = json.loads(go(zsim, "step", p, "--ticks", 3, "--through", "routine", "--quiet"))
    assert out["deferred_work"]["routine_plans_unknown"] == 3
    assert "native_plans" not in out


def test_the_household_trace_changes_nothing(zsim, start, tmp_path):
    tz, _ = start
    step(zsim, tz, 18, tmp_path / "plain.zsfx")
    out = step(zsim, tz, 18, tmp_path / "traced.zsfx", "--trace-household", 5)
    assert len(out["household_trace"]) == 18
    assert same(tmp_path / "plain.zsfx", tmp_path / "traced.zsfx")


def sha(p) -> str:
    import hashlib
    return hashlib.sha256(Path(p).read_bytes()).hexdigest()


def test_a_save_never_overwrites_the_plans(zsim, start, tmp_path):
    """The plans file is immutable: -o naming it (given, found next to the input, through a
    symlink or a hard link, or a stage that does not read it) is refused and the file stays
    byte for byte; a save made before still resumes with it."""
    tz, native = start
    d = tmp_path / "run"
    d.mkdir()
    shutil.copy(tz, d / "mon.zsfx")
    plans = d / "mon.native.zsfx"
    shutil.copy(native, plans)
    before = sha(plans)
    step(zsim, d / "mon.zsfx", 3, d / "early.zsfx")
    (d / "link.zsfx").symlink_to(plans)
    import os
    os.link(plans, d / "hard.zsfx")
    cases = [
        ("--through", "routine", "--native", plans, "-o", plans),
        ("--through", "routine", "-o", plans),
        ("--through", "routine", "-o", d / "link.zsfx"),
        ("--through", "routine", "-o", d / "hard.zsfx"),
        ("--through", "routine", "-o", d / ".." / "run" / "mon.native.zsfx"),
        ("--through", "refuge", "-o", plans),
    ]
    for extra in cases:
        err = fails(zsim, "step", d / "mon.zsfx", "--ticks", 1, *extra)
        assert "weekly plans file" in err, (extra, err)
        assert sha(plans) == before, extra
    out = step(zsim, d / "early.zsfx", 2, d / "later.zsfx")
    assert out["native_plans"]["sha256"] == before


def test_no_input_writes_over_plans(zsim, start, tmp_path):
    """Whatever the input (a Python-made legacy snapshot, or a native save), -o never names a
    plans file: the one given with --native (directly or through a link), or any file that is a
    start companion under another name. Refused, the file byte for byte, and a native save made
    before still resumes with it."""
    tz, native = start
    legacy = tmp_path / "legacy.zsfx"
    go(sys.executable, "tools/phase3/export_state.py", "export", "--config", "configs/small.yaml",
       "--set", "run.start_hour=6.5", "-o", legacy)
    d = tmp_path / "plans"
    d.mkdir()
    copy = d / "copy.zsfx"
    shutil.copy(native, copy)
    renamed = d / "renamed.zsfx"
    shutil.copy(native, renamed)
    (d / "link.zsfx").symlink_to(copy)
    before = sha(copy)
    early = tmp_path / "early.zsfx"
    step(zsim, tz, 3, early, "--native", copy)
    cases = [
        (legacy, "--native", copy, "-o", copy),
        (legacy, "--native", copy, "-o", d / "link.zsfx"),
        (legacy, "--native", d / "link.zsfx", "-o", copy),
        (legacy, "-o", renamed),
        (tz, "--native", copy, "-o", renamed),
        (early, "--native", copy, "-o", d / "link.zsfx"),
    ]
    for src, *extra in cases:
        err = fails(zsim, "step", src, "--ticks", 1, "--through", "routine", *extra)
        assert "weekly plans file" in err, (src, extra, err)
        assert sha(copy) == before and sha(renamed) == before, (src, extra)
    out = step(zsim, early, 2, tmp_path / "later.zsfx", "--native", copy)
    assert out["native_plans"]["sha256"] == before


def tamper(src: Path, out: Path, minute=None, array=None) -> Path:
    import zsfx
    h, a = zsfx.read(src)
    if minute is not None:
        h["start"]["minute"] = minute
    if array is not None:
        a[array] = a[array].copy()
        a[array][0] += 15
    zsfx.write(out, h, a, bool_as_u1=False)
    return out


def test_altered_plans_are_refused(zsim, start, tmp_path):
    """Plans whose content differs from the start's (the clock, a block), with the start key and
    header kept, are refused before any save and after a save made before routines ran."""
    tz, native = start
    shifted = tamper(native, tmp_path / "minute.native.zsfx", minute=510)
    moved = tamper(native, tmp_path / "block.native.zsfx", array="start.v2.ordinary.schedule.block.start")
    step(zsim, tz, 1, tmp_path / "check.zsfx", "--native", native)     # the untouched file is accepted
    refuge_save = tmp_path / "r.zsfx"
    go(zsim, "step", tz, "--ticks", 2, "--through", "refuge", "--quiet", "-o", refuge_save)
    for bad in (shifted, moved):
        for src in (tz, refuge_save):
            err = fails(zsim, "step", src, "--ticks", 1, "--through", "routine", "--native", bad)
            assert "does not hold the plans this start was built with" in err, err
