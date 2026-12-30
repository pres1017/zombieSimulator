"""Phase 3 D3: the desktop tools (viewer, story miner, director) on a run the Rust engine made.

`zsim run --export` leaves the folder `python -m zombiesim run` would. Here the small county is
played and the tools are let loose on it: they have words for every kind of line in its log, its
frames show whom the log says they show, and the viewer's own answers come out of it. That the
folder is the same made beside the run or afterwards: rust/sim-cli/tests/export.rs.

Needs the zsim binary (cargo build --release in rust/); skips without it unless ZSIM_REQUIRED=1.
"""
from __future__ import annotations

import json
import sys
from pathlib import Path

import numpy as np
import pytest

ROOT = Path(__file__).resolve().parents[1]
sys.path[:0] = [str(ROOT), str(ROOT / "tests")]
from test_phase3_c4a import go, zsim  # noqa: E402,F401  (zsim: the fixture)
from zombiesim import director, miner  # noqa: E402
from zombiesim.events import load_frames  # noqa: E402
from zombiesim.viewer.server import Run  # noqa: E402

TICKS = 420


@pytest.fixture(scope="module")
def folders(zsim, tmp_path_factory):
    """The same run twice: as it was seen in play, and as its record has it."""
    d = tmp_path_factory.mktemp("d3")
    go(zsim, "run", d / "run", "--new", "--config", "configs/small.yaml", "--set", "run.seed=3",
       "--severity", "severe",  # (a hundred or more are dead by then, whatever the seed)
       "--ticks", TICKS, "--export", d / "live")
    go(zsim, "export", d / "run", d / "record")
    return d


@pytest.fixture(scope="module", params=["live", "record"])
def run(request, folders):
    return Run(folders / request.param, follow=False)


def lines(run) -> list:
    return [json.loads(j) for (j,) in run.db().execute("select j from ev order by id")]


def test_there_are_words_for_everything(run):
    seen = {}
    for e in lines(run):
        seen.setdefault(e["k"], []).append(e)
    assert {"death", "bitten", "turned", "decide", "led_out"} <= set(seen)
    for k, evs in seen.items():
        for e in evs[:100]:
            try:
                run.headline(e), run.caption(e, ""), miner._sentence(e, e.get("a", -1), run.gz, run.names)
            except Exception as x:
                pytest.fail(f"{k}: {x!r}: {e}")


def drawn(run):
    """What the viewer draws, frame by frame: a day's first has everyone, the others what is new."""
    people, dead = {}, {}
    f = load_frames([p for ps in run.frames.values() for p in ps])
    for t in range(TICKS):
        if t == 0 or t % 288 == 48:  # midnight: 20:00 and four hours
            people, dead = {}, {}
        for shown, rows, up in ((people, f[f"h_{t}"], 5), (dead, f[f"z_{t}"], 4)):
            for r in rows:
                shown[int(r[0])] = r
                if not r[up]:
                    del shown[int(r[0])]
        yield t, people, dead


def test_the_frames_show_what_the_log_tells(run):
    died, rose, away = {}, {}, {}
    for e in lines(run):
        if e["k"] == "death":
            died[e["a"]] = e["t"]
        elif e["k"] == "escaped":
            away.setdefault(e["a"], []).append([e["t"], TICKS])
        elif e["k"] == "returned":
            away[e["a"]][-1][1] = e["t"]
        elif e["k"] == "turned":
            rose[e["z"]] = e
    assert len(died) > 20 and len(rose) > 10
    for t, people, dead in drawn(run):
        # (who has left the county is not there to be drawn until they come back)
        gone = {p for p, all_ in away.items() for a, b in all_ if a <= t < b}
        assert not [p for p, at in died.items() if (p in people) != (t < at and p not in gone)], t
        for z, e in rose.items():
            # (some are put down as they turn, and never get up)
            assert z not in dead or t >= e["t"] and "put_down_by" not in e, (t, e)
            if t == e["t"] and "put_down_by" not in e:
                assert np.hypot(dead[z][1] - e["x"], dead[z][2] - e["y"]) < 200, (dead[z], e)


def test_the_viewer_opens_it(run):
    meta = run.meta_json()
    assert meta["name"] and len(run.day_bin(0)) > 1000 and len(run.day_bin(1)) > 1000
    for answer in (run.history_json, run.roads_bin, run.buildings_bin, run.bflags_bin, run.looks_bin, run.power_json,
                   run.water_bin, run.polys_bin, run.specials):
        answer()
    bitten = next(e for e in lines(run) if e["k"] == "bitten")
    who = run.person(bitten["a"])
    assert who["name"] == run.nm(bitten["a"])
    assert any(e["k"] == "bitten" and e["t"] == bitten["t"] for e in who["timeline"])
    run.next_json(bitten["a"])
    assert run.building(next(e["bld"] for e in lines(run) if e["k"] == "death" and e.get("bld", -1) >= 0))
    assert run.events(0, TICKS)
    assert all(run.stories_json(s) for s in ("people", "groups", "places", "county"))


def test_a_story_comes_out_of_it(folders, run):
    out = director.direct(run.dir)
    assert out
