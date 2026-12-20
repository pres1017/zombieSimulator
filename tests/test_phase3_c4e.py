"""Phase 3 C4e.1: the living on foot in Rust (`zsim step --through walk`) as the command line
runs them: the dead in the streets of the small county's biggest town on a Monday morning,
residents walking, arriving and going in, and an exact resume mid-walk. The scenario tests
(the morning walk, food runs, scavenging, the county line, slow followers, an enclave gate)
are Rust tests: rust/sim-core/tests/walk.rs.

C4e.2: cars (`--through traffic`): the morning's drives board, park and go in, and an exact
resume mid-drive; the scenarios (the morning drive, the road out, a wreck, a roadblock, out of
gas, no road, a party riding together) are in rust/sim-core/tests/traffic.rs.

C4e.3: ongoing actions and rescuers (`--through ongoing`, the end of stage 4): the stage runs
after traffic and resumes exactly; the scenarios (window fire, the gun rack, the street from a
window, fortifying, foraging, the harvest, deputies at a roadblock, a decoy, the dead at the
walls through every stage) are in rust/sim-core/tests/ongoing.rs.

Needs the zsim binary (cargo build --release in rust/); skips without it unless ZSIM_REQUIRED=1.
"""
from __future__ import annotations

import json
import shutil
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tests"))
from test_phase3_c4a import go, same, zsim  # noqa: E402,F401  (zsim: the fixture)
from test_phase3_c4d import town  # noqa: E402,F401  (the fixture)


def step(zsim, src, ticks, out, quiet=True, through="walk") -> dict:
    q = ["--quiet"] if quiet else []
    return json.loads(go(zsim, "step", src, "--ticks", ticks, "--through", through, *q, "-o", out))


def changes(out: dict, stage="walk") -> dict:
    tot: dict = {}
    for rep in out["reports"]:
        for c in rep["changes"] if rep["stage"] == stage else []:
            k, _, rest = c.partition(": ")
            if rest.split()[0].isdigit():
                tot[k] = tot.get(k, 0) + int(rest.split()[0])
    return tot


def test_people_walk_and_arrive(zsim, town, tmp_path):
    out = step(zsim, town, 20, tmp_path / "a.zsfx", quiet=False)
    assert "walk" in out["stage_s"]
    ch = changes(out)
    assert ch.get("walk.routed", 0) > 20, ch
    assert ch.get("walk.arrived", 0) + ch.get("walk.commuted_in", 0) > 20, ch


def test_walks_resume_exactly(zsim, town, tmp_path):
    step(zsim, town, 12, tmp_path / "one.zsfx")
    step(zsim, town, 6, tmp_path / "six.zsfx")
    shutil.copy(town.with_name("town.native.zsfx"), tmp_path / "six.native.zsfx")
    step(zsim, tmp_path / "six.zsfx", 6, tmp_path / "two.zsfx")
    assert same(tmp_path / "one.zsfx", tmp_path / "two.zsfx")


def test_cars_drive_and_park(zsim, town, tmp_path):
    out = step(zsim, town, 20, tmp_path / "a.zsfx", quiet=False, through="traffic")
    assert "traffic" in out["stage_s"]
    ch = changes(out, "traffic")
    assert ch.get("traffic.boarded", 0) > 20, ch
    assert ch.get("traffic.parked", 0) > 20, ch


def test_drives_resume_exactly(zsim, town, tmp_path):
    step(zsim, town, 12, tmp_path / "one.zsfx", through="traffic")
    step(zsim, town, 6, tmp_path / "six.zsfx", through="traffic")
    shutil.copy(town.with_name("town.native.zsfx"), tmp_path / "six.native.zsfx")
    step(zsim, tmp_path / "six.zsfx", 6, tmp_path / "two.zsfx", through="traffic")
    assert same(tmp_path / "one.zsfx", tmp_path / "two.zsfx")


def test_ongoing_runs_and_resumes_exactly(zsim, town, tmp_path):
    out = step(zsim, town, 12, tmp_path / "one.zsfx", quiet=False, through="ongoing")
    assert "ongoing" in out["stage_s"]
    step(zsim, town, 6, tmp_path / "six.zsfx", through="ongoing")
    shutil.copy(town.with_name("town.native.zsfx"), tmp_path / "six.native.zsfx")
    step(zsim, tmp_path / "six.zsfx", 6, tmp_path / "two.zsfx", through="ongoing")
    assert same(tmp_path / "one.zsfx", tmp_path / "two.zsfx")
