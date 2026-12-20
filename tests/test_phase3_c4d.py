"""Phase 3 C4d.1: resident decisions in Rust (`zsim step --through decide`) as the command line
runs them: the dead in the streets of the small county's biggest town on a Monday morning, the
residents who see them deciding, and an exact resume across those decisions. The scenario tests
(no panic without danger, the dead on their floor, refuges as heard, deferred situations, who
decides, families leaving together) are Rust tests: rust/sim-core/tests/decide.rs.

Needs the zsim binary (cargo build --release in rust/); skips without it unless ZSIM_REQUIRED=1.
"""
from __future__ import annotations

import json
import math
import shutil
import sys
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools" / "phase3"))
sys.path.insert(0, str(ROOT / "tests"))
import c3_scenarios as c3  # noqa: E402
from test_phase3_c4a import go, load, patch, same, zsim  # noqa: E402,F401  (zsim: the fixture)

MONDAY = ["--set", "run.start_day_of_week=0", "--set", "run.start_hour=10", "--set", "run.outbreak=false"]


@pytest.fixture(scope="module")
def town(zsim, tmp_path_factory):
    """The native start with 40 of the dead in the streets of the biggest town."""
    d = tmp_path_factory.mktemp("c4d")
    go(zsim, "start", "--config", "configs/small.yaml", *MONDAY, "-o", d / "mon.zsfx", "--native", d / "mon.native.zsfx")
    s = load(d / "mon.zsfx")
    t = max(s.world.towns, key=lambda t: t["r"])
    xs, ys = [], []
    for k in range(40):
        a, rr = k * 2.399, t["r"] * 0.6 * ((k % 10) + 1) / 10
        xs.append(t["x"] + rr * math.cos(a))
        ys.append(t["y"] + rr * math.sin(a))
    out = patch(d / "mon.zsfx", d / "town.zsfx", c3.zpatch([{"x": xs, "y": ys}]))
    shutil.copy(d / "mon.native.zsfx", d / "town.native.zsfx")
    return out


def step(zsim, src, ticks, out) -> dict:
    return json.loads(go(zsim, "step", src, "--ticks", ticks, "--through", "decide", "--quiet", "-o", out))


def test_people_who_see_the_dead_decide(zsim, town, tmp_path):
    out = step(zsim, town, 20, tmp_path / "a.zsfx")
    kinds = [json.loads(e)["k"] for e in out["events"]]
    assert "decide" in out["stage_s"]
    assert kinds.count("decide") > 50
    assert "group_formed" in kinds
    picks = {json.loads(e)["pick"] for e in out["events"] if json.loads(e)["k"] == "decide"}
    assert picks <= {"stay", "fortify", "reunite", "evacuate", "flee", "fight", "hide", "freeze", "scavenge",
                     "seek_medical", "seek_safe", "go_rural", "join", "forage", "harvest", "approach", "help",
                     "follow", "leave_group"}, picks


def test_decisions_resume_exactly(zsim, town, tmp_path):
    step(zsim, town, 20, tmp_path / "one.zsfx")
    step(zsim, town, 10, tmp_path / "ten.zsfx")
    shutil.copy(town.with_name("town.native.zsfx"), tmp_path / "ten.native.zsfx")
    step(zsim, tmp_path / "ten.zsfx", 10, tmp_path / "two.zsfx")
    assert same(tmp_path / "one.zsfx", tmp_path / "two.zsfx")
