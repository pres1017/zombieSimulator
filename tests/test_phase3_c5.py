"""Phase 3 C5.1 to C5.4: deaths, turning and encounters in Rust (`zsim step --through turning`)
as the command line runs them: patient zero turns in the emergency room at the time the start
set, is logged as dead (turned) and rises there as one of the undead, those in the hospital see
it, and those on its floor fight it from the next tick (the encounters stage); a run resumed
from a save midway is the same. Encounters and the watch: rust/sim-core/tests/encounters.rs. The scenarios (a bite at home, someone ready to put it
down, locked away, the killed get up, death lets go of a car, a partner and a group, a wound,
a turn in a car, bites through whole ticks) are Rust tests: rust/sim-core/tests/turning.rs;
those who got out, hunger, thirst and the 06:00 upkeep: rust/sim-core/tests/needs.rs; enclaves, raids, rations, leadership
and the hourly social stage: rust/sim-core/tests/social.rs; crash deaths and injuries: rust/sim-core/tests/traffic.rs.

Needs the zsim binary (cargo build --release in rust/); skips without it unless ZSIM_REQUIRED=1.
"""
from __future__ import annotations

import json
import shutil
import sys
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tests"))
from test_phase3_c4a import go, load, same, zsim  # noqa: E402,F401  (zsim: the fixture)


@pytest.fixture(scope="module")
def outbreak(zsim, tmp_path_factory):
    """The small county's native start with its patient zero (in the emergency room)."""
    d = tmp_path_factory.mktemp("c5")
    go(zsim, "start", "--config", "configs/small.yaml", "-o", d / "pz.zsfx", "--native", d / "pz.native.zsfx")
    return d / "pz.zsfx"


def step(zsim, src, ticks, out, quiet=True, through="turning") -> dict:
    q = ["--quiet"] if quiet else []
    return json.loads(go(zsim, "step", src, "--ticks", ticks, "--through", through, *q, "-o", out))


def test_patient_zero_turns_and_rises(zsim, outbreak, tmp_path):
    s0 = load(outbreak)
    pz, due, b = int(s0.patient_zero), int(s0.H.turn_tick[s0.patient_zero]), int(s0.H.b[s0.patient_zero])
    out = step(zsim, outbreak, due + 2, tmp_path / "a.zsfx", quiet=False)
    assert "turning" in out["stage_s"]
    evs = [json.loads(e) for e in out["events"]]
    turned = [e for e in evs if e["k"] == "turned"]
    assert [e["a"] for e in turned] == [pz] and turned[0]["t"] == due
    death = [e for e in evs if e["k"] == "death" and e["a"] == pz]
    assert len(death) == 1 and death[0]["cause"] == "turned"
    s = load(tmp_path / "a.zsfx")
    assert not s.H.alive[pz] and int(s.H.death[pz]) == 1
    z = int(turned[0]["z"])
    assert int(s.Z.person[z]) == pz and int(s.Z.b[z]) == b
    assert s.counters["turned"] == 1
    assert s.saw_turn.sum() > 0, "nobody in the hospital saw it"


def test_turning_resumes_exactly(zsim, outbreak, tmp_path):
    step(zsim, outbreak, 8, tmp_path / "one.zsfx")
    step(zsim, outbreak, 2, tmp_path / "two.zsfx")
    shutil.copy(outbreak.with_name("pz.native.zsfx"), tmp_path / "two.native.zsfx")
    step(zsim, tmp_path / "two.zsfx", 6, tmp_path / "three.zsfx")
    assert same(tmp_path / "one.zsfx", tmp_path / "three.zsfx")


def test_the_emergency_room_fights_it(zsim, outbreak, tmp_path):
    s0 = load(outbreak)
    pz, due, b = int(s0.patient_zero), int(s0.H.turn_tick[s0.patient_zero]), int(s0.H.b[s0.patient_zero])
    # (most run at once and meet it on the way out; it gets to those who stay within the hour)
    out = step(zsim, outbreak, due + 12, tmp_path / "a.zsfx", quiet=False)
    assert "encounters" in out["stage_s"] and "turning" in out["stage_s"]
    evs = [json.loads(e) for e in out["events"]]
    fights = [e for e in evs if e["k"] == "combat" and e.get("bld") == b]
    assert fights, "nobody in the emergency room fought it"
    assert all(e["t"] > due for e in fights), "a fight before it rose"
    z = [e["z"] for e in evs if e["k"] == "turned"][0]
    assert any(any(row[0] == z for row in e["z"]) for e in fights)
    s = load(tmp_path / "a.zsfx")
    assert not s.scratch_used.any()


def test_a_morning_of_needs(zsim, tmp_path):
    """05:00 to 06:15 through every ported stage: breakfast and the 06:00 upkeep happen once, and
    a run resumed from a save just before 06:00 is the same."""
    go(zsim, "start", "--config", "configs/small.yaml", "--set", "run.start_hour=5",
       "-o", tmp_path / "s.zsfx", "--native", tmp_path / "s.native.zsfx")
    out = step(zsim, tmp_path / "s.zsfx", 15, tmp_path / "one.zsfx", quiet=False, through="needs")
    assert {"evacuation", "needs"} <= set(out["stage_s"])
    sup = [e for e in map(json.loads, out["events"]) if e["k"] == "supply"]
    assert [e["t"] for e in sup] == [12]
    s = load(tmp_path / "one.zsfx")
    assert (s.H.hunger[s.H.alive] >= 0).all() and s.H.hunger[s.H.alive].max() < 1.0
    step(zsim, tmp_path / "s.zsfx", 11, tmp_path / "two.zsfx", through="needs")
    shutil.copy(tmp_path / "s.native.zsfx", tmp_path / "two.native.zsfx")
    step(zsim, tmp_path / "two.zsfx", 4, tmp_path / "three.zsfx", through="needs")
    assert same(tmp_path / "one.zsfx", tmp_path / "three.zsfx")


def test_an_ordinary_evening_in_company(zsim, tmp_path):
    """19:30 to 20:30 in whole ticks on a day with nothing wrong: every stage runs, the
    hour of the broadcasts passes with no enclave on the air and no group formed, and a run
    resumed from a save just before 20:00 is the same."""
    go(zsim, "start", "--config", "configs/small.yaml", "--set", "run.outbreak=false", "--set", "run.start_hour=19.5",
       "-o", tmp_path / "s.zsfx", "--native", tmp_path / "s.native.zsfx")
    out = step(zsim, tmp_path / "s.zsfx", 12, tmp_path / "one.zsfx", quiet=False, through="day")
    assert {"social", "interiors", "day"} <= set(out["stage_s"])
    assert out["partial_ticks_total"] == 0 and out["deferred_work"] == {}
    kinds = {e["k"] for e in map(json.loads, out["events"])}
    assert not kinds & {"enclave", "broadcast", "radio_help", "radio_silent", "took_in", "raid_planned"}
    s = load(tmp_path / "one.zsfx")
    assert not s.social.groups and not s.social.safe_places
    step(zsim, tmp_path / "s.zsfx", 5, tmp_path / "two.zsfx", through="day")
    shutil.copy(tmp_path / "s.native.zsfx", tmp_path / "two.native.zsfx")
    step(zsim, tmp_path / "two.zsfx", 7, tmp_path / "three.zsfx", through="day")
    assert same(tmp_path / "one.zsfx", tmp_path / "three.zsfx")


def test_midnight_in_the_curve(zsim, tmp_path):
    """The first day, in whole ticks: the day's line is counted once, is in the
    log and the curve alike, and everybody is in it."""
    go(zsim, "start", "--config", "configs/small.yaml", "--set", "run.start_hour=0",
       "-o", tmp_path / "s.zsfx", "--native", tmp_path / "s.native.zsfx")
    s = load(tmp_path / "s.zsfx")
    per_day = s.ticks_per_day
    out = step(zsim, tmp_path / "s.zsfx", per_day, tmp_path / "one.zsfx", quiet=False, through="day")
    day = [e for e in map(json.loads, out["events"]) if e["k"] == "day"]
    assert [e["t"] for e in day] == [per_day]
    s = load(tmp_path / "one.zsfx")
    assert len(s.curve) == 1
    c = s.curve[0]
    assert all(day[0][k] == v for k, v in c.items())
    assert c["living"] + c["infected"] + c["dead"] + c["escaped"] == s.H.n
