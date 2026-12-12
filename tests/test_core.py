"""Checks that follow the plan's phase "done when" lines, on a small county."""
from __future__ import annotations

import gzip
import hashlib
from collections import Counter

import numpy as np
import pytest

from zombiesim.config import load_config
from zombiesim.constants import *  # noqa: F403
from zombiesim.sim import Sim

# the mechanics tests use the typical dead; the strain draw has tests of its own
SMALL = ["county.population=6000", "run.snapshot_every_ticks=0", "run.progress_every_ticks=0", "strain.enabled=false"]


def small_sim(tmp_path=None, extra=()):
    cfg = load_config(None, SMALL + list(extra))
    return Sim(cfg, out_dir=tmp_path, verbose=False)


@pytest.fixture(scope="module")
def sim():
    return small_sim()


def test_world_is_connected_and_routable(sim):
    w = sim.world
    hosp = w.b["node"][w.pois["hospital"]]
    for e in w.exits[:6]:
        assert sim.router.path(int(hosp), int(e["node"])) is not None
    # every home can reach the hospital
    rng = np.random.default_rng(0)
    for b in rng.choice(w.residences, 40):
        assert sim.router.path(int(w.b["node"][b]), int(hosp), drive=False) is not None


def test_island_is_offshore(sim):
    w = sim.world
    isl = w.pois["island_cabin"]
    x, y = float(w.b["x"][isl]), float(w.b["y"][isl])
    ang = np.linspace(0, 2 * np.pi, 36)
    assert w.water_at(x + 350 * np.cos(ang), y + 350 * np.sin(ang)).all()


def test_same_seed_same_log(tmp_path):
    digests = []
    for k in range(2):
        s = small_sim(tmp_path / f"r{k}", ["run.days=1"])
        for _ in range(160):
            s.step()
        s.log.close()
        with gzip.open(tmp_path / f"r{k}" / "events.jsonl.gz", "rb") as f:
            digests.append(hashlib.sha256(f.read()).hexdigest())
    assert digests[0] == digests[1]


def test_full_pipeline_run_and_mine(tmp_path, capsys):
    from zombiesim.miner import mine_run, print_life, print_report
    s = small_sim(tmp_path, ["run.days=1", "run.snapshot_every_ticks=12"])
    summary = s.run()
    assert summary["ticks"] == s.ticks_per_day
    m = mine_run(tmp_path, top=5)
    assert m["top"]
    print_report(m)
    print_life(tmp_path, m["top"][0]["id"])
    out = capsys.readouterr().out
    assert "Lives worth watching" in out and "END:" in out
    from zombiesim.render import render_map
    assert render_map(tmp_path, day=0.5).exists()
    # the viewer's API reads the same run
    from zombiesim.viewer.server import Run
    run = Run(tmp_path)
    p = run.person(m["top"][0]["id"])
    assert p["name"] and p["timeline"]
    assert len(run.day_bin(0)) > 100
    assert run.meta_json()["population"] == 6000


def test_a_run_can_be_read_while_it_goes(tmp_path):
    """Live output: progress.json, the log in pieces (events.idx) and hourly frames, all readable
    mid-run; the viewer follows it, and ends with the same index a finished run would get."""
    import json
    import sqlite3
    from zombiesim.events import frame_files, load_frames, read_index, read_members
    from zombiesim.viewer.server import Run
    s = small_sim(tmp_path, ["run.snapshot_every_ticks=1"])
    s.n_ticks = 60
    for _ in range(30):                       # 20:00 to 22:30: two hours closed off
        s.step()
    prog = json.loads((tmp_path / "progress.json").read_text(encoding="utf-8"))
    assert prog["running"] and prog["tick"] == 23 and prog["population"] == 6000
    idx = read_index(tmp_path)
    assert [r["t1"] for r in idx][-1] <= 23 and all(a["t1"] <= b["t0"] for a, b in zip(idx, idx[1:]))
    with open(tmp_path / "events.jsonl.gz", "rb") as f:
        for r in idx:                         # each piece reads on its own
            lines = read_members(f, r["o"], r["n"]).decode("utf-8").splitlines()
            assert len(lines) == r["e"] and json.loads(lines[0])["t"] == r["t0"]
    days = frame_files(tmp_path / "frames")
    assert list(days) == [0] and len(days[0]) == 2
    fr = load_frames(days[0])
    assert {int(k[2:]) for k in fr if k.startswith("h_")} == set(range(24))

    run = Run(tmp_path, follow=False)         # opened mid-run
    m = run.meta_json()
    assert run.live and m["live"] and m["ticks"] == 24 and m["planned_ticks"] == 60
    assert len(run.day_bin(0)) > 100 and run.top() == []
    assert run.person(int(s.patient_zero))["life"] is None and run.person(int(s.patient_zero))["timeline"]

    s.run()                                   # on to the end
    c = sqlite3.connect(run.db_path)
    assert run.refresh(c) and not run.live
    c.close()
    assert run.person(int(s.patient_zero))["life"] is not None
    live_rows = run.db().execute("SELECT id, t, k, j FROM ev ORDER BY id").fetchall()
    live_evp = run.db().execute("SELECT count(*) FROM evp").fetchone()[0]
    run.db().close()
    # the whole log, piece by piece, is the log; and indexing it all at once gives the same rows
    with gzip.open(tmp_path / "events.jsonl.gz", "rb") as f:
        whole = f.read()
    with open(tmp_path / "events.jsonl.gz", "rb") as f:
        assert b"".join(read_members(f, r["o"], r["n"]) for r in read_index(tmp_path)) == whole
    again = Run(tmp_path, rebuild=True)
    assert again.db().execute("SELECT id, t, k, j FROM ev ORDER BY id").fetchall() == live_rows
    assert again.db().execute("SELECT count(*) FROM evp").fetchone()[0] == live_evp
    assert not json.loads((tmp_path / "progress.json").read_text(encoding="utf-8"))["running"]


def test_sound_gathers_a_crowd():
    s = small_sim()
    Z = s.Z
    rng = np.random.default_rng(3)
    cx, cy = s.world.width * 0.8, s.world.height * 0.85
    for _ in range(300):
        a, r = rng.uniform(0, 2 * np.pi), rng.uniform(300, 1400)
        x, y = cx + r * np.cos(a), cy + r * np.sin(a)
        if not s.world.deep_at(x, y):
            Z.spawn(x, y, -1, 0, -1, 0)
    d0 = np.hypot(Z.x[:Z.n] - cx, Z.y[:Z.n] - cy)
    for _ in range(36):                       # three hours of a generator
        s.sound.emit(cx, cy, 1500, 1.0, s.SND["generator"])
        s.sound.build()
        from zombiesim import zombies
        zombies.step(s)
    a = Z.alive[:Z.n]
    d1 = np.hypot(Z.x[:Z.n] - cx, Z.y[:Z.n] - cy)
    assert np.median(d1[a]) < np.median(d0) * 0.35


def test_crowd_moan_pulls_stragglers_but_real_sound_wins():
    from zombiesim import zombies
    s = small_sim()
    Z = s.Z
    rng = np.random.default_rng(5)
    w = s.world
    cx, cy = w.width * 0.2, w.height * 0.85          # a quiet corner of the county
    ok = lambda x, y: not w.deep_at(x, y)            # noqa: E731
    for _ in range(300):                             # the crowd
        x, y = cx + rng.normal(0, 60), cy + rng.normal(0, 60)
        if ok(x, y):
            Z.spawn(x, y, -1, 0, -1, 0)
    crowd_n = Z.n
    for _ in range(40):                              # stragglers 350-600 m out, on the east side
        a, r = rng.uniform(-0.6, 0.6), rng.uniform(350, 600)
        x, y = cx + r * np.cos(a), cy + r * np.sin(a)
        if ok(x, y):
            Z.spawn(x, y, -1, 0, -1, 0)
    strag = np.arange(crowd_n, Z.n)
    d0 = np.hypot(Z.x[strag] - cx, Z.y[strag] - cy)
    for t in range(48):
        s.tick = t * 3                               # moans rebuild every 3 ticks
        s.sound.build()
        zombies.build_moans(s)
        zombies.step(s)
    d1 = np.hypot(Z.x[strag] - cx, Z.y[strag] - cy)
    assert np.median(d1) < np.median(d0) * 0.6, (np.median(d0), np.median(d1))
    # the crowd itself does not chase its own moan around
    assert (Z.state[:crowd_n] == Z_SEEK).mean() < 0.1
    # a real sound beats the moan: a generator west of the crowd draws them off
    gx, gy = cx - 700, cy
    for t in range(36):
        s.tick = 200 + t * 3
        s.sound.emit(gx, gy, 1200, 0.8, s.SND["generator"])
        s.sound.build()
        zombies.build_moans(s)
        zombies.step(s)
    dg = np.hypot(Z.x[:Z.n] - gx, Z.y[:Z.n] - gy)
    assert np.median(dg) < 300


def test_the_dead_walk_the_lake_bottom_slowly_and_never_drown():
    s = small_sim()
    lk = s.world.lake
    from zombiesim import zombies
    # one walks into the lake toward the island, one walks the same distance on dry land
    z = s.Z.spawn(lk["island_x"] + 900, lk["island_y"], -1, 0, -1, 0)
    s.Z.state[z] = Z_SEEK
    s.Z.tx[z], s.Z.ty[z] = lk["island_x"], lk["island_y"]
    x0 = float(s.Z.x[z])
    for _ in range(20):
        s.sound.build()
        zombies.step(s)
    assert s.Z.alive[z]
    waded = x0 - float(s.Z.x[z])
    assert 0 < waded < 20 * s.cfg.zombies.shamble_mps * s.dt_s * 0.6


def test_a_crippled_one_crawls_behind():
    s = small_sim()
    from zombiesim import zombies
    a = s.Z.spawn(2000.0, 2000.0, -1, 0, -1, 0)
    b = s.Z.spawn(2000.0, 2100.0, -1, 0, -1, 0)
    s.Z.crawl[b] = True
    pa, pb = zombies.pace(s, np.array([a])), zombies.pace(s, np.array([b]))
    assert float(np.atleast_1d(pb)[0]) == pytest.approx(s.cfg.zombies.crawl_pace * float(np.atleast_1d(pa)[0]))


def test_the_newly_dead_are_fastest_and_slow_as_they_rot_to_a_floor_or_a_crawl():
    from zombiesim import zombies
    s = small_sim(extra=["zombies.fresh_boost=0.5", "zombies.legs_fail=0.5", "specials.legs_fail.runner=1.0"])
    Z = s.Z
    ids = np.array([Z.spawn(2000.0, 2000.0 + 5 * k, -1, 0, -1, 0) for k in range(400)])
    Z.kind[ids[:100]] = 1                               # brutes
    Z.kind[ids[100:200]] = 4                            # runners
    Z.now, Z.fresh_cfg = 0, (0.5, 3.0 * s.ticks_per_day)
    g0 = zombies.gait(s, ids[200:])
    assert np.allclose(g0, 1.5)                         # the newly dead: the fresh burst on a whole body
    s.tick = Z.now = 300 * s.ticks_per_day              # long dead: nearly rotted through
    Z.frail[ids] = 300.0 / (s.cfg.zombies.decay_halflife_days * np.log2(1 / 0.15))
    zombies.decay(s)
    assert Z.alive[ids].all()
    g1 = zombies.gait(s, ids)
    floor = s.cfg.zombies.speed_floor
    assert (g1[200:] < floor + 0.05).all() and (g1[200:] >= floor - 1e-6).all()
    assert np.allclose(g1[:100], s.cfg.specials.floor.brute, atol=0.05)
    assert not Z.crawl[ids[:100]].any()                 # a brute's frame holds
    assert Z.crawl[ids[100:200]].all()                  # a runner's legs are gone
    share = Z.crawl[ids[200:]].mean()
    assert 0.35 < share < 0.65                          # the ordinary dead: about legs_fail of them crawl


def test_nerve_changes_the_choice():
    """Two people in the same spot under siege, nerve 2 vs nerve 9, choose differently."""
    s = small_sim()
    H = s.H
    b = s.world.pois["gunshop"]
    picks = {2: Counter(), 9: Counter()}
    for nerve in (2, 9):
        for trial in range(60):
            i = 100 + trial
            s.move_inside(i, b, 0)
            H.aware[i] = True
            H.nerve[i] = nerve
            H.fear[i] = 6.0
            H.gun[i] = 2
            H.ammo[i] = 500
            H.firearm[i] = 8
            H.group[i] = -1
            s.b_pressure[b] = 80
            c = s.ai.context(i)
            opts = s.ai.options(i, c)
            avail = [o for o in opts if o[2] <= c.ne]
            best = max(avail, key=lambda o: o[1])[0]
            picks[nerve][A_NAMES[best]] += 1
    low, high = picks[2].most_common(1)[0][0], picks[9].most_common(1)[0][0]
    assert low != high
    assert "fight" in picks[9]
    assert picks[2]["fight"] == 0


def _bitten_pair(s):
    """Two members of one family group in the same house; the first is bitten and knows what it means."""
    H = s.H
    b = int(s.world.residences[0])
    i, L = 200, 201
    for p in (i, L):
        s.move_inside(p, b, 0)
        H.aware[p] = True
        H.group[p] = -1
    g = s.social.new_group("family", L, [i], base_b=b)
    H.compassion[L] = 8.0                 # a leader who locks the door rather than sends them away
    H.infected[i] = True
    H.knows_bitten[i] = True
    H.turn_tick[i] = s.tick + 10_000
    s.saw_turn[i] = True
    s.know.level[i] = 2                   # ...knows what a bite means
    return i, L, b, g


def test_a_bite_is_confessed_once_and_locked_away_once():
    s = small_sim()
    H = s.H
    i, L, b, g = _bitten_pair(s)
    assert A_CONFESS in [o[0] for o in s.ai.options(i, s.ai.context(i))]
    s.actions.start(i, A_CONFESS)
    assert s.log.counts.get("confess") == 1 and s.log.counts.get("locked_away") == 1
    assert s.actions.isolated[i] and H.action[i] == A_ISOLATE
    # the secret is out: it is not on the list again, and locked in a room there is nothing to decide
    assert A_CONFESS not in [o[0] for o in s.ai.options(i, s.ai.context(i))]
    for _ in range(20):
        H.decide_now[i] = True
        s.ai.decide(i)
    assert s.log.counts.get("confess") == 1 and s.log.counts.get("locked_away") == 1


def test_a_bite_confessed_on_the_road_is_locked_away_at_the_next_building():
    s = small_sim()
    H = s.H
    i, L, b, g = _bitten_pair(s)
    H.mode[i] = M_WALK                     # out in the open: no door to lock
    H.b[i] = -1
    s.actions.start(i, A_CONFESS)
    assert s.log.counts.get("confess") == 1 and not s.log.counts.get("locked_away")
    assert not s.actions.isolated[i] and s.actions.lock_on_arrival[i]
    s.move_inside(i, b, 0)
    s.arrive_at_building(i, b)
    assert s.log.counts.get("locked_away") == 1 and s.actions.isolated[i]


def test_after_fleeing_going_back_out_is_less_appealing():
    s = small_sim()
    H = s.H
    i = 300
    b = int(s.world.residences[5])
    s.move_inside(i, b, 0)
    H.aware[i] = True
    H.nerve[i] = 9
    H.fear[i] = 0.0
    H.food[i] = 0.0                        # hungry: going out for supplies is on the list
    s.tick = 3 * s.ticks_per_day
    out = lambda: {o[0]: o[1] for o in s.ai.options(i, s.ai.context(i)) if o[0] in OUTDOOR_MOVES}  # noqa: E731
    from zombiesim.ai import OUTDOOR_MOVES
    calm = out()
    assert calm
    s.actions.fled_tick[i] = s.tick - 2
    shaken = out()
    assert all(shaken[a] < calm[a] for a in calm)
    s.actions.fled_tick[i] = s.tick - s.ai.SHAKEN_TICKS - 1
    assert out() == calm


def test_miner_does_not_reward_repeating_a_moment():
    from zombiesim.miner import repeat_weight
    once = repeat_weight(0)
    ten = sum(repeat_weight(n) for n in range(10))
    assert once == 1.0 and ten < 1.65 * once


def _enclave_ready_to_raid(s, compassion=3.0):
    """An enclave of 10 at one building who know of a well-stocked farm nearby."""
    H = s.H
    wb = s.world.b
    base = int(s.world.residences[10])
    members = list(range(400, 410))
    for m in members:
        s.move_inside(m, base, 0)
        H.aware[m] = True
        H.group[m] = -1
        H.fitness[m] = 7
        H.nerve[m] = 7
        H.compassion[m] = compassion
    g = s.social.new_group("enclave", members[0], members[1:], base_b=base)
    d = np.hypot(wb["x"] - wb["x"][base], wb["y"] - wb["y"][base])
    target = int(np.flatnonzero((d > 1500) & (d < 4000))[0])
    wb["food"][target] = 800.0
    H.known[members[0]] = {target}
    for m in members[1:]:
        s.social.set(m, members[0], 7.0, "test")
    return g, members, base, target


class _Rolls:
    """The sim's generator, except that single rng.random() rolls return a fixed value."""
    def __init__(self, rng, value):
        self._rng, self._v = rng, value

    def random(self, *a, **k):
        return self._v if not a and not k else self._rng.random(*a, **k)

    def __getattr__(self, name):
        return getattr(self._rng, name)


def _raid_events(s, kind):
    return s.log.counts.get(kind, 0)


def test_a_raid_can_be_called_off_and_is_not_replanned_every_day():
    s = small_sim()
    g, members, base, target = _enclave_ready_to_raid(s, compassion=9.0)   # a kind-hearted party
    s.H.compassion[members[0]] = 3.0
    s.rng = _Rolls(s.rng, 0.0)                  # every yes/no roll comes up 0: the objections carry
    s.social._plan_raid(g, members, food_days=10.0)
    assert _raid_events(s, "raid_planned") == 1 and _raid_events(s, "raid_end") == 1
    assert not [x for x in s.social.groups.values() if x.kind == "raid"]
    assert g.next_raid_tick > s.tick


def _launch(s, g, members):
    s.H.compassion[members[0]] = 3.0
    real = s.rng
    s.rng = _Rolls(real, 0.0)                   # the leader decides to go
    s.social._plan_raid(g, members, food_days=2.0)  # starving: nobody argues
    s.rng = real
    raids = [x for x in s.social.groups.values() if x.kind == "raid"]
    assert len(raids) == 1 and _raid_events(s, "raid_end") == 0
    return raids[0]


def test_a_raid_party_that_dies_on_the_road_gets_an_ending():
    s = small_sim()
    g, members, base, target = _enclave_ready_to_raid(s)
    raid = _launch(s, g, members)
    for m in list(raid.party0):
        s.kill(m, D_KILLED)
    assert _raid_events(s, "raid_end") == 1 and raid.raid_state == "done"


def test_a_raid_that_takes_too_long_turns_back_then_scatters():
    s = small_sim()
    g, members, base, target = _enclave_ready_to_raid(s)
    raid = _launch(s, g, members)
    raid.created -= 2 * s.ticks_per_day
    s.social.raid_watch()
    assert _raid_events(s, "raid_turn_back") == 1 and raid.raid_state == "returning"
    raid.turn_tick -= 2 * s.ticks_per_day
    s.social.raid_watch()
    assert _raid_events(s, "raid_end") == 1 and raid.gid not in s.social.groups


def test_a_raid_whose_leader_dies_turns_back():
    s = small_sim()
    g, members, base, target = _enclave_ready_to_raid(s)
    raid = _launch(s, g, members)
    s.kill(raid.leader0, D_KILLED)
    s.social.raid_watch()
    assert _raid_events(s, "raid_turn_back") == 1
    assert raid.why_back == "lost_leader"
    assert s.H.action[raid.leader] == A_RAID and s.H.target_b[raid.leader] == base


def test_a_raid_that_gets_there_and_back_ends_once_with_its_haul():
    s = small_sim()
    g, members, base, target = _enclave_ready_to_raid(s)
    raid = _launch(s, g, members)
    s.social.resolve_raid(raid, target)
    assert raid.raided and raid.raid_state == "returning"
    s.social.raid_returned(raid)
    assert _raid_events(s, "raid_end") == 1 and _raid_events(s, "raid") == 1
    s.social.dissolve(raid)                      # nothing more to say about it
    assert _raid_events(s, "raid_end") == 1


def test_a_built_map_round_trips_and_runs(tmp_path):
    """A map saved once (as `build-map` does) loads back identically and a run can start from it."""
    from zombiesim.world import World
    src = small_sim()
    w = src.world
    w.foot = {"fw": np.full(w.n_b, 10, np.float32), "poly_ptr": np.arange(w.n_b + 1, dtype=np.int32) * 4}
    w.evac_exit = 0
    w.save_map(tmp_path / "map")
    back = World.load(tmp_path / "map")
    assert back.n_b == w.n_b and back.evac_exit == 0
    assert np.array_equal(back.residences, np.asarray(w.residences))
    assert np.array_equal(back.b["type"], w.b["type"]) and np.array_equal(back.water, w.water)
    assert np.array_equal(back.foot["poly_ptr"], w.foot["poly_ptr"])
    sim = small_sim(extra=["county.source=map", f"county.map={(tmp_path / 'map').as_posix()}", "run.days=1"])
    assert sim.world.n_b == w.n_b
    sim.run()


def _parent_and_child(s):
    """A parent walking with a young child in tow, both outdoors."""
    H = s.H
    kids = np.flatnonzero(H.dependent)
    c = int(kids[0])
    p = int([m for m in H.hh_members[H.hh[c]] if not H.dependent[m] and H.age[m] >= 18][0])
    for q in (p, c):
        H.mode[q] = M_WALK
        H.b[q] = -1
        H.aware[q] = True
        H.x[q], H.y[q] = 1000.0, 1000.0
    s.actions.tow[c] = p
    return p, c


def test_a_child_comes_inside_with_the_parent():
    s = small_sim()
    H = s.H
    p, c = _parent_and_child(s)
    b = int(np.flatnonzero(s.world.b["type"] == B_STORE)[0])
    s.arrive_at_building(p, b)
    assert H.b[p] == b and H.b[c] == b and H.mode[c] == M_INSIDE


def test_a_family_turned_away_stays_together_outside():
    s = small_sim()
    H = s.H
    p, c = _parent_and_child(s)
    b = int(np.flatnonzero(s.world.b["type"] == B_STORE)[0])
    s._left_outside(p, b)
    assert H.b[c] == -1 and s.actions.tow[c] == p


def test_family_sheltering_inside_means_nobody_asks_at_the_door():
    s = small_sim()
    H = s.H
    p, c = _parent_and_child(s)
    s.actions.tow[c] = -1
    host_b = int(H.home[int(np.flatnonzero((H.home != H.home[p]) & ~H.dependent & (H.age > 30))[0])])
    s.move_inside(c, host_b, 0)
    assert s._host(host_b, p) is None


def test_the_cordon_turns_back_a_family_together():
    s = small_sim()
    H = s.H
    p, c = _parent_and_child(s)
    s.traffic.cordon = True
    H.survival[p] = 0.0                      # no talking their way through
    s.reach_county_line(p, 0)
    assert H.mode[p] != M_ESCAPED and H.mode[c] != M_ESCAPED and s.actions.tow[c] == p
    s.traffic.cordon = False
    s.reach_county_line(p, 0)
    assert H.mode[p] == M_ESCAPED and H.mode[c] == M_ESCAPED


def test_a_child_left_alone_is_found_or_heads_for_shelter():
    s = small_sim()
    H = s.H
    p, c = _parent_and_child(s)
    s.actions.tow[c] = -1
    H.moving[c] = False
    H.moving[p] = False
    s._strays()
    assert s.actions.tow[c] == p and s.log.counts.get("found_child") == 1
    # nobody near: the child walks to the nearest shelter
    s.actions.tow[c] = -1
    H.moving[c] = False
    H.x[p], H.y[p] = H.x[c] + 5000, H.y[c] + 5000
    s._strays()
    assert H.moving[c] and H.target_b[c] >= 0


def test_a_wound_is_not_dressed_every_half_hour():
    s = small_sim()
    H = s.H
    medic, p = 500, 501
    H.injury[p] = 6.0
    s._treat(medic, p)
    s._treat(medic, p)
    assert s.log.counts.get("treated") == 1
    s.tick += s.ticks_per_day
    s._treat(medic, p)
    assert s.log.counts.get("treated") == 2


def test_a_gate_does_not_reroll_for_the_same_person_the_same_day():
    s = small_sim()
    H = s.H
    g, members, base, target = _enclave_ready_to_raid(s)
    g.gate_skill = 11.0
    H.compassion[g.leader] = 0.0
    stranger = 900
    for st in ("farming", "medical", "mechanic", "firearm", "fitness", "driving"):
        getattr(H, st)[stranger] = 1.0
    H.age[stranger] = 40
    H.food[stranger] = H.ammo[stranger] = H.meds[stranger] = 0
    assert not s.social.gate(stranger, g)
    for _ in range(5):
        assert not s.social.gate(stranger, g)
    assert s.log.counts.get("gate") == 1


def test_a_branch_with_no_change_replays_the_run(tmp_path):
    from zombiesim.checkpoint import resume
    a = small_sim(tmp_path / "a")
    a.n_ticks = 48 + 36                      # 20:00 to midnight, then three more hours
    a.run(checkpoint_days=1)
    ck = tmp_path / "a" / "checkpoints" / "day_001.pkl.gz"
    assert ck.exists()
    b = resume(ck, tmp_path / "b", verbose=False)
    b.run()

    def lines(d):
        with gzip.open(d / "events.jsonl.gz", "rt", encoding="utf-8") as f:
            return [x for x in f if '"k":"branch"' not in x]
    assert lines(tmp_path / "a") == lines(tmp_path / "b")
    # the branch's log index covers the parent's story too
    from zombiesim.events import read_index, read_members
    with open(tmp_path / "b" / "events.jsonl.gz", "rb") as f:
        pieces = b"".join(read_members(f, r["o"], r["n"]) for r in read_index(tmp_path / "b"))
    with gzip.open(tmp_path / "b" / "events.jsonl.gz", "rb") as f:
        assert pieces == f.read()


def test_a_branch_logs_its_change(tmp_path):
    from zombiesim.checkpoint import resume
    a = small_sim(tmp_path / "a")
    a.n_ticks = 60
    a.run(checkpoint_days=1)
    p = int(np.flatnonzero(a.H.alive)[0])
    b = resume(tmp_path / "a" / "checkpoints" / "day_001.pkl.gz", tmp_path / "b", do=[f"kill:{p}"], verbose=False)
    assert not b.H.alive[p]
    b.run()
    with gzip.open(tmp_path / "b" / "events.jsonl.gz", "rt", encoding="utf-8") as f:
        assert any('"k":"branch"' in x and "dies" in x for x in f)


def test_an_errand_goes_out_collects_comes_back_and_hands_over():
    s = small_sim()
    H, wb = s.H, s.world.b
    p = next(int(i) for i in np.flatnonzero(~H.dependent & (H.age >= 25))
             if len(H.hh_members[H.hh[i]]) >= 2)
    q = next(int(m) for m in H.hh_members[H.hh[p]] if m != p)
    base, src = int(H.home[p]), int(H.home[p]) + 1
    for i in (p, q):
        s.move_inside(i, base, 0)
    wb["food"][src] = 100.0
    food0 = float(wb["food"][base])
    s.intents.open(p, "food", base, src, [q], left=1.0)
    assert H.action[p] == A_ERRAND and s.intents.on_errand(p)
    assert s.intents.arrived(p, src)                  # takes food, turns for home
    assert H.food[p] > 0 and wb["food"][src] < 100.0
    assert s.intents.arrived(p, base)                 # hands it over, errand over
    assert not s.intents.on_errand(p)
    assert wb["food"][base] > food0
    assert s.log.counts.get("errand_end", 0) == 1 and s.intents.counts["back"] == 1


def test_a_crowd_becomes_a_horde_after_two_counts_and_disperses_when_gone():
    s = small_sim()
    Z, hz = s.Z, s.hordes
    rng = np.random.default_rng(5)
    cx, cy = s.world.width * 0.5, s.world.height * 0.5
    ids = []
    while len(ids) < 150:
        x, y = cx + rng.uniform(-300, 300), cy + rng.uniform(-300, 300)
        if not s.world.deep_at(x, y):
            ids.append(Z.spawn(x, y, -1, 0, -1, 0))
    ids = np.array(ids)
    s.tick = 0
    hz.step()
    assert s.log.counts.get("horde_formed", 0) == 0      # one count is not enough
    s.tick = hz.EVERY
    hz.step()
    assert s.log.counts.get("horde_formed", 0) == 1
    h = int(Z.horde[ids[0]])
    assert h > 0 and (Z.horde[ids] == h).mean() > 0.9
    Z.alive[ids] = False
    for k in (2, 3):
        s.tick = k * hz.EVERY
        hz.step()
    assert s.log.counts.get("horde_dispersed", 0) == 1 and h not in hz.h


def _street_fight(s, n_people, n_dead, armed=True, seed=0):
    """n_people who know how to fight, together on a street, and n_dead on them. Returns (zombies down, people hurt)."""
    from zombiesim import combat
    H, Z = s.H, s.Z
    s.rng = np.random.default_rng(seed)
    s.alert_tick = 0
    s.tick = 2 * s.ticks_per_day
    ppl = [int(i) for i in np.flatnonzero(~H.dependent & (H.age >= 25) & (H.age <= 50))[:n_people]]
    x, y = s.world.width * 0.5, s.world.height * 0.5
    for p in ppl:
        H.alive[p] = True
        H.infected[p] = False
        H.injury[p] = 0.0
        H.threats_survived[p] = 3
        H.mode[p] = M_WALK
        H.b[p] = -1
        H.x[p], H.y[p] = x, y
        H.aware[p] = True
        H.asleep[p] = False
        H.action[p] = A_FIGHT
        H.nerve[p] = 7.0
        H.fear[p] = 3.0
        H.firearm[p] = 6.0
        H.melee[p] = 6.0
        H.gun[p] = 2 if armed else 0
        H.ammo[p] = 60 if armed else 0
    zs = np.array([Z.spawn(x + 5, y + 5, -1, 0, -1, s.tick) for _ in range(n_dead)], dtype=np.int64)
    combat.fight(s, ppl, zs, indoors=False)
    hurt = sum(1 for p in ppl if not H.alive[p] or H.infected[p])
    return int((~Z.alive[zs]).sum()), hurt


def test_a_team_does_better_against_the_dead_than_one_person():
    s = small_sim()
    alone = [_street_fight(s, 1, 6, armed=False, seed=k) for k in range(30)]
    team = [_street_fight(s, 5, 6, armed=False, seed=100 + k) for k in range(30)]
    # five together put down more of the six, and lose fewer of their number per head
    assert sum(d for d, _ in team) > sum(d for d, _ in alone)
    assert sum(h for _, h in team) / 5 < sum(h for _, h in alone) / 1


def test_every_fight_is_logged_with_who_did_what_and_a_fight_merges_over_its_ticks():
    from zombiesim.viewer.server import _merge_fights
    s = small_sim()
    seen = []
    ev0 = s.log.ev
    s.log.ev = lambda k, **kw: (seen.append(dict(kw, k=k, t=s.tick)) if k == "combat" else None, ev0(k, **kw))
    kills0 = s.H.kills.copy()
    down, _ = _street_fight(s, 3, 6, armed=True, seed=4)
    fights = [e for e in seen if e["ph"] == "close"]
    assert len(fights) == 1
    e = fights[0]
    ppl = [r[0] for r in e["p"]]
    assert e["people"] == ppl and len(ppl) == 3
    assert len(e["z"]) == 6 and sum(1 for r in e["z"] if r[2] == "down") == down
    # what each one put down adds up to what the sim credited them with
    for r in e["p"]:
        assert (r[4] or 0) == int(s.H.kills[r[0]] - kills0[r[0]])
        assert r[1] == "handgun" or r[1] is not None
    # whoever is named as getting through to one of the dead was in the fight
    assert all(b in ppl for r in e["z"] for b in (r[3] or ()))
    # two ticks of one engagement: kills add up, the worst outcome stands, the dead keep what happened to them
    a = {"ph": "close", "p": [[1, "knife", None, 2, 1, None, None]], "z": [[9, None, None, [1], None, None]]}
    b = {"ph": "shoot", "p": [[1, "knife", None, 1, 1, "bitten", 4]], "z": [[9, None, "down", [1], 1, None]]}
    m = _merge_fights([a, b])
    assert m["ph"] == "close" and m["p"][1]["kills"] == 2 and m["p"][1]["hits"] == 3 and m["p"][1]["how"] == "bitten"
    assert m["z"][9]["end"] == "down" and m["z"][9]["by"] == [1] and m["z"][9]["got"] == 1


def test_the_strain_changes_how_hard_the_dead_are_to_put_down():
    se = small_sim(extra=["encounter.zombie_toughness=0.5", "strain.enabled=false"])
    sh = small_sim(extra=["encounter.zombie_toughness=2.5", "strain.enabled=false"])
    easy = [_street_fight(se, 3, 8, seed=k)[0] for k in range(10)]
    hard = [_street_fight(sh, 3, 8, seed=k)[0] for k in range(10)]
    assert sum(easy) > sum(hard)


def test_a_strain_is_drawn_from_the_seed_and_can_be_pinned():
    from zombiesim import strain
    from zombiesim.config import load_config
    a, b = load_config(None, ["run.seed=5"]), load_config(None, ["run.seed=5"])
    assert strain.draw(a, 5) == strain.draw(b, 5)
    c = load_config(None, ["strain.virulence=2.0", "strain.fix={speed: 1.0}"])
    st = strain.draw(c, 9)
    assert st["virulence"] == 2.0 and st["z"]["speed"] == 1.0
    assert c.zombies.shamble_mps > load_config(None).zombies.shamble_mps
    off = load_config(None, ["strain.enabled=false"])
    assert strain.draw(off, 9) is None


def test_a_strain_trait_can_be_given_a_wider_spread():
    import math
    from zombiesim import strain
    from zombiesim.config import load_config
    base = load_config(None).encounter.zombie_toughness
    a = load_config(None, ["strain.fix={toughness: 1.0}"])
    b = load_config(None, ["strain.fix={toughness: 1.0}", "strain.units={toughness: 0.9}"])
    strain.draw(a, 9), strain.draw(b, 9)
    assert math.isclose(a.encounter.zombie_toughness, base * math.exp(0.55))
    assert math.isclose(b.encounter.zombie_toughness, base * math.exp(0.9))


def test_a_sweep_reports_the_share_of_the_undead_still_standing():
    from zombiesim.cli import sweep_stats
    runs = [{"living": 10, "population": 1000, "outcome": "ongoing", "escaped": 0, "zombies": z, "risen": r}
            for z, r in ((60, 100), (80, 100), (0, 20))]
    st = sweep_stats(runs)
    assert st["undead_runs"] == 2 and st["undead_fizzled"] == 1
    assert st["undead_standing_mean_pct"] == 70.0 and st["undead_standing_sd_pct"] == 14.1


def _brute(s, x, y):
    from zombiesim.specials import BRUTE
    H, Z = s.H, s.Z
    p = int(np.flatnonzero(~H.dependent & (H.age >= 25) & (H.age <= 50) & (H.fitness >= 5) & (H.strength >= 6) & H.mobile)[-1])
    z = Z.spawn(x + 5, y + 5, -1, 0, p, s.tick)
    s.specials.on_rise(z, p)
    assert Z.kind[z] == BRUTE
    return z


def test_a_brute_takes_a_team_to_bring_down():
    from zombiesim import combat
    s = small_sim(extra=["specials.brute=1.0", "specials.howler=0", "specials.lurker=0", "specials.runner=0",
                         "strain.enabled=false"])
    H, Z = s.H, s.Z
    x, y = s.world.width * 0.5, s.world.height * 0.5
    alone_down = team_down = alone_dead = 0
    for k in range(20):
        for n, tally in ((1, "alone"), (5, "team")):
            _street_fight(s, n, 0, armed=True, seed=k)          # resets the fighters
            ppl = [int(i) for i in np.flatnonzero(~H.dependent & (H.age >= 25) & (H.age <= 50))[:n]]
            for p in ppl:
                H.nerve[p] = 9.0                                  # nobody breaks and runs, for this test
            z = _brute(s, x, y)
            for _ in range(3):                                    # fifteen minutes of it
                if Z.alive[z]:
                    combat.fight(s, [p for p in ppl if H.alive[p] and not H.infected[p]] or ppl[:1], np.array([z]), False)
            if tally == "alone":
                alone_down += not Z.alive[z]
                alone_dead += sum(1 for p in ppl if not H.alive[p])
            else:
                team_down += not Z.alive[z]
    assert team_down > alone_down
    assert team_down >= 14 and alone_dead >= 3


def test_specials_can_be_turned_off():
    s = small_sim(extra=["specials.enabled=false"])
    H, Z = s.H, s.Z
    z = Z.spawn(100.0, 100.0, -1, 0, 0, 0)
    assert s.specials.on_rise(z, 0) == 0 and Z.kind[z] == 0 and Z.hp[z] == 1


def _hours(sim, n):
    for _ in range(n):
        sim.tick += sim.util.tph
        sim.util._hourly()


def test_texas_holds_when_the_virus_is_only_here():
    """Even a county that is falling apart keeps its grid when the rest of the state is fine."""
    sim = small_sim(extra=["outside.presence=0", "power.fault_per_day=0", "power.storm_every_days=10000"])
    sim.H.alive[: sim.H.n // 2] = False
    sim.alert_tick = 0
    _hours(sim, 24 * 15)
    u = sim.util
    assert u.stress == 0 and u.grid_up and u.b_power.all() and sim.phones_ok()


def test_a_brutal_strain_loose_across_texas_takes_the_grid_down():
    sim = small_sim(extra=["outside.presence=1", "power.fault_per_day=0", "power.storm_every_days=10000"])
    sim.H.alive[: sim.H.n // 2] = False          # the county has lost half its people
    sim.alert_tick = 0
    _hours(sim, 24 * 4)
    u = sim.util
    assert u.stress > 0.4                       # blackouts by now
    _hours(sim, 24 * 10)
    assert not u.grid_up and not u.b_power.any() and u.crews_coming() == 0
    sim.tick += 12
    assert not sim.phones_ok()


def test_line_crews_fix_faults_only_where_the_dead_are_thin():
    sim = small_sim(extra=["outside.presence=0", "power.fault_per_day=0", "power.storm_every_days=10000",
                           "power.repair_hours=[1,1]"])
    u = sim.util
    u._fault(np.arange(u.nf), "test")
    sim.Z.alive[:] = False
    sim.Z.alive[:20] = True                     # a crowd in one feeder
    f0 = int(np.argmax(u.f_nb))
    sim.Z.x[:20], sim.Z.y[:20] = u.f_x[f0], u.f_y[f0]
    u.f_critical[f0] = False
    _hours(sim, 6)
    assert u.f_on.sum() == u.nf - 1 and not u.f_on[f0]


def test_the_water_runs_out_when_nobody_runs_the_plant():
    sim = small_sim(extra=["outside.presence=1", "power.fault_per_day=0", "power.storm_every_days=10000"])
    u = sim.util
    town = int(np.flatnonzero((sim.world.b["town"] >= 0) & ~sim.world.b["well"] & ~sim.b_near_water)[0])
    assert sim.has_water(town)
    sim.H.alive[u.operators] = False
    u.stress = 0.9                               # and nobody from outside to send
    u.oc["follow_days_down"] = 1e9
    _hours(sim, int(sim.cfg.water.storage_hours) + 2)
    assert not u.plant_running and u.plant_why == "nobody is left to run it" and not u.water_on
    assert not sim.has_water(town)


def test_with_its_operators_gone_a_working_state_sends_some_in():
    sim = small_sim(extra=["outside.presence=0"])
    u = sim.util
    sim.H.alive[u.operators] = False
    sim.alert_tick = 0
    _hours(sim, 48)
    assert u.plant_running and u.outside_staff and u.water_on


def test_collapse_mode_keeps_the_old_fixed_days():
    sim = small_sim(extra=["outside.mode=collapse"])
    u = sim.util
    while sim.tick < sim.power_fail_tick + 12:
        sim.tick += u.tph
        u._hourly()
    assert not u.grid_up and u.grid_down_tick is not None


# ---------------------------------------------------------------- ordinary life's supply line
def _empty_home(sim):
    from zombiesim.supplies import HOMES
    wb = sim.world.b
    H = sim.H
    home = int(H.home[np.flatnonzero((H.home >= 0) & np.isin(wb["type"][np.maximum(H.home, 0)], HOMES[:4]))[0]])
    wb["food"][home] = 0.0
    return home


def test_homes_restock_from_the_shops_while_the_trucks_run():
    sim = small_sim(extra=["run.outbreak=false"])
    wb = sim.world.b
    home = _empty_home(sim)
    shelves = float(wb["food"][sim.supplies.shops].sum())
    sim.supplies.daily()
    assert sim.supplies.level == 1.0
    assert wb["food"][home] > 0
    assert float(wb["food"][sim.supplies.shops].sum()) < shelves
    # and the shelves fill back up the next day
    low = float(wb["food"][sim.supplies.shops].sum())
    sim.supplies.daily()
    assert float(wb["food"][sim.supplies.shops].sum()) > low - 1.0


def test_no_trucks_when_texas_goes_under_and_no_shopping_with_the_dead_outside():
    sim = small_sim(extra=["run.outbreak=false"])
    wb = sim.world.b
    sim.util.stress = 0.95
    s = sim.supplies.shops
    wb["food"][s] *= 0.5
    before = float(wb["food"][s].sum())
    sim.supplies.daily()
    assert sim.supplies.level == 0.0
    assert float(wb["food"][s].sum()) <= before        # nothing came in; homes only took
    # with the dead in the street, nobody goes out to the shops
    sim2 = small_sim(extra=["run.outbreak=false"])
    home = _empty_home(sim2)
    sim2.z_far = np.ones_like(sim2.z_far)
    sim2.supplies.daily()
    assert sim2.world.b["food"][home] == 0.0


def test_starving_is_not_an_outbreak():
    sim = small_sim(extra=["run.outbreak=false"])
    from zombiesim.constants import D_STARVED
    for p in range(200):
        sim.kill(p, D_STARVED)
    for _ in range(int(sim.cfg.time.alert_delay_hours * 12) + 24):
        sim._world_events()
        sim.tick += 1
    assert sim.alert_tick < 0


def test_someone_outside_stops_in_for_a_drink():
    from zombiesim.constants import M_WALK
    sim = small_sim(extra=["run.outbreak=false"])
    H, wb = sim.H, sim.world.b
    town = int(np.flatnonzero(wb["town"] >= 0)[0])
    i = 0
    H.mode[i], H.b[i] = M_WALK, -1
    H.x[i], H.y[i] = wb["x"][town] + 30, wb["y"][town]
    H.thirst[i] = 2.0
    sim.supplies.stop_in()
    assert H.thirst[i] == 0.0


def test_bodies_follow_age_and_sex(sim):
    H = sim.H
    men = H.male & (H.age >= 20) & (H.age <= 60)
    women = ~H.male & (H.age >= 20) & (H.age <= 60)
    kids = H.age < 10
    assert 85 < H.weight[men].mean() < 97 and 72 < H.weight[women].mean() < 84
    assert H.strength[men].mean() > H.strength[women].mean() + 1.0
    carry = np.array([sim.carry_kg(i) for i in range(H.n)])
    assert 20 < carry[men].mean() < 30 and 12 < carry[women].mean() < 21
    assert carry[kids].mean() < 5 and carry.max() <= sim.cfg.humans.carry.max_kg


def test_a_load_slows_a_walker_and_too_much_slows_them_more():
    sim = small_sim()
    H = sim.H
    i = int(np.flatnonzero(H.male & (H.age >= 25) & (H.age <= 40) & ~H.patient)[0])
    H.food[i] = H.water[i] = 0
    H.gun[i] = H.ammo[i] = 0
    free = sim.walk_speed(i)
    H.food[i] = sim.carry_kg(i) / sim.cfg.humans.carry.food_kg
    full = sim.walk_speed(i)
    H.food[i] *= 2.0
    over = sim.walk_speed(i)
    assert free > full > over and full / free == pytest.approx(0.75, abs=0.02)


def test_looting_stops_at_what_they_can_carry_and_a_car_outside_takes_more():
    sim = small_sim()
    H, wb, V = sim.H, sim.world.b, sim.traffic.V
    i = int(np.flatnonzero(~H.male & (H.age >= 25) & (H.age <= 40) & ~H.patient)[0])
    b = int(V.b[0])
    sim.actions.tow[:] = -1

    def loot(rode):
        H.food[i] = H.water[i] = 0
        H.gun[i] = H.ammo[i] = 0
        H.rode[i] = rode
        wb["food"][b], wb["water"][b], wb["ammo"][b], wb["meds"][b] = 500.0, 0.0, 0.0, 0.0
        sim._loot(i, b)
        return float(H.food[i])

    on_foot = loot(-1)
    assert sim.load_kg(i) <= sim.carry_kg(i) + 0.01 and on_foot < 30
    V.state[0] = V_PARKED
    by_car = loot(0)
    assert by_car > on_foot + 100


def test_a_party_shares_the_car_they_came_in():
    sim = small_sim()
    H, V = sim.H, sim.traffic.V
    party = [int(p) for p in np.flatnonzero((H.age >= 20) & (H.age <= 50) & ~H.patient)[:3]]
    for m in party:
        H.food[m] = H.water[m] = 0
        H.gun[m] = H.ammo[m] = 0
        H.rode[m] = -1
    b = int(V.b[0])
    V.state[0] = V_PARKED
    backs = sim.party_room_kg(party, b)
    assert backs == pytest.approx(sum(sim.carry_kg(m) for m in party))
    for m in party:
        H.rode[m] = 0
    assert sim.party_room_kg(party, b) == pytest.approx(backs + sim.cfg.humans.carry.vehicle_kg[int(V.kind[0])])


def test_zombie_grid_sums_match_the_plain_window_sums():
    from zombiesim.zombies import _box3, box3_at, box_sums
    rng = np.random.default_rng(3)

    def window(g, r):          # the plain definition: clip the window at the map's edge
        ny, nx = g.shape
        out = np.zeros_like(g)
        for y in range(ny):
            for x in range(nx):
                out[y, x] = g[max(0, y - r):y + r + 1, max(0, x - r):x + r + 1].sum()
        return out

    for ny, nx in [(23, 31), (1, 1), (2, 40)]:
        g = np.zeros((ny, nx), np.float32)
        np.add.at(g.ravel(), rng.integers(0, g.size, 300), 1)
        B = box_sums(g, (1, 3, 8))
        for r in (1, 3, 8):
            assert np.array_equal(B[r], window(g, r))
        assert np.array_equal(B[1], _box3(g))
        w = rng.normal(0, 1, g.shape).astype(np.float32)          # headings: floats, same order of adds
        cells = rng.integers(0, g.size, 500)
        assert np.array_equal(box3_at(w, cells), _box3(w).ravel()[cells])


def test_walking_routes_cut_short_match_full_searches(sim):
    from scipy.sparse.csgraph import dijkstra
    from zombiesim.world import Router
    w = sim.world
    r = Router(w)
    rng = np.random.default_rng(5)
    dests = rng.integers(0, w.n_nodes, 12)
    for dest in dests:
        full, pred = dijkstra(r.g_walk_rev, directed=True, indices=int(dest), return_predecessors=True)
        near = np.argsort(np.hypot(w.node_x - w.node_x[dest], w.node_y - w.node_y[dest]))
        # close sources first (a short search), then far ones (it has to search further)
        for src in list(near[1:6]) + list(rng.integers(0, w.n_nodes, 6)):
            src = int(src)
            assert r.distance(src, int(dest), drive=False) == np.float32(full[src])
            p = r.path(src, int(dest), drive=False)
            if np.isfinite(full[src]):
                assert p[0] == src and p[-1] == dest and all(int(pred[a]) == b for a, b in zip(p, p[1:]))
            else:
                assert p is None


def test_search_helpers_match_numpy():
    from zombiesim.sim import _drop, _union
    rng = np.random.default_rng(6)
    for _ in range(50):
        a = np.sort(rng.integers(0, 60, rng.integers(0, 20)))
        b = rng.integers(0, 60, rng.integers(0, 20))
        assert np.array_equal(_union(a, b), np.unique(np.concatenate([a, b])))
        ids = set(rng.integers(0, 60, rng.integers(1, 40)).tolist())
        assert np.array_equal(_drop(b, ids), b[~np.isin(b, list(ids))])


# ---------------------------------------------------------------- hunger in groups (scarcity.py)
def test_a_child_on_their_own_is_taken_in_and_one_with_a_parent_stays_with_the_parent():
    s = small_sim()
    H = s.H
    g, members, base = _hungry_enclave(s, n=6, food_per_head=50.0)
    hhs = {int(H.hh[m]) for m in members}
    kids = [int(k) for k in np.flatnonzero(H.age < 10) if int(H.hh[k]) not in hhs]
    kid = kids[0]
    s.move_inside(kid, base, 0)
    H.group[kid] = -1
    s._guardians()
    assert H.group[kid] == g.gid and s.log.counts.get("took_in") == 1
    s._guardians()
    assert s.log.counts.get("took_in") == 1            # taken in once, said once
    # a child whose own grown-up is here goes with that grown-up's group, not the one around them
    c = next(k for k in kids[1:] if int(H.hh[k]) != int(H.hh[kid])
             and any(H.age[m] >= 18 and not H.dependent[m] for m in H.hh_members[H.hh[k]]))
    p = int(next(m for m in H.hh_members[H.hh[c]] if H.age[m] >= 18 and not H.dependent[m]))
    s.move_inside(p, base, 0)
    s.move_inside(c, base, 0)
    H.group[p] = H.group[c] = -1
    fam = s.social.new_group("family", p, [], base_b=base)
    s.social.join(g.gid, c, log=False)
    s._guardians()
    assert H.group[c] == fam.gid


def test_the_all_clear_waits_for_calm_days_then_opens_the_county():
    s = small_sim()
    H = s.H
    g, members, base = _hungry_enclave(s, n=4, food_per_head=50.0)
    g.gate_skill = 6.0
    s.traffic.cordon = True
    H.infected[:] = False
    s.alert_tick = 0
    s.tick = 2 * s.ticks_per_day
    s.recovery.daily()                                  # too soon after the alert
    assert not s.recovery.active and s.recovery.calm_days == 0
    s.tick = 6 * s.ticks_per_day
    s.recovery.daily()
    s.recovery.daily()
    H.infected[np.flatnonzero(H.alive)[:8]] = True     # people carrying bites: not over yet
    s.recovery.daily()
    assert not s.recovery.active and s.recovery.calm_days == 0
    H.infected[:] = False
    for _ in range(3):
        s.recovery.daily()
    assert s.recovery.active and s.log.counts.get("all_clear") == 1
    assert not s.traffic.cordon and g.gate_skill == 0.0
    assert s.recovery.summary()["all_clear_day"] is not None


def test_a_fight_between_the_living_names_everyone_and_how_it_ended_for_them():
    from zombiesim.viewer.server import _living_fight, _living_roles
    r = _living_roles({"k": "mistaken", "a": 1, "b": 2, "outcome": "dead"})
    assert r[1] == ("fired, taking them for one of the undead", "") and r[2][1] == "killed"
    raid = {"k": "raid", "a": 5, "party": [5, 6], "defenders": [7, 8], "killed": [8], "lost": [6], "shots": 3}
    r = _living_roles(raid)
    assert _living_fight(raid) and r[5][0] == "led the raid" and r[8] == ("defender", "killed") and r[6][1] == "killed"
    assert r[7] == ("defender", "")
    assert not _living_fight({"k": "raid", "a": 1, "party": [1], "defenders": [], "food": 4})   # an empty house


def _hungry_enclave(s, n=12, food_per_head=5.0, leader_compassion=5.0, base_idx=30):
    """n adults from n different households in one building, an enclave, no packs, nothing eaten yet."""
    H = s.H
    wb = s.world.b
    base = int(s.world.residences[base_idx])
    seen, members = set(), []
    for p in range(2000, H.n):
        if int(H.hh[p]) not in seen and H.age[p] >= 20 and not H.dependent[p]:
            seen.add(int(H.hh[p]))
            members.append(p)
        if len(members) == n:
            break
    for m in members:
        s.move_inside(m, base, 0)
        H.aware[m] = True
        H.group[m] = -1
        H.food[m] = 0.0
        H.hunger[m] = 0.0
    L = members[0]
    H.compassion[L] = leader_compassion
    H.leadership[L] = 4.0
    g = s.social.new_group("enclave", L, members[1:], base_b=base)
    wb["food"][base] = food_per_head * n
    return g, members, base


def test_a_group_short_of_food_goes_on_rations_and_a_kind_leader_eats_last():
    s = small_sim()
    H = s.H
    g, members, base = _hungry_enclave(s, food_per_head=5.0, leader_compassion=8.0)
    L = members[0]
    s.scarcity._group(g)
    assert g.ration == 0.5 and g.eats_last          # 5 days a head is under half of 7 + leadership 4
    assert s.log.counts.get("rations") == 1
    # one meal from the stores: half for the members, a quarter for the leader
    others = np.flatnonzero((H.b == base) & H.alive)
    others = [int(p) for p in others if p not in members]
    for p in others:
        H.hunger[p] = 0.0
    H.hunger[np.array(members)] = 1.0
    s._eat_drink(H.alive & (H.mode != M_ESCAPED))
    assert np.allclose(H.hunger[np.array(members[1:])], 1.0 - 0.25 * 0.5)
    assert np.isclose(H.hunger[L], 1.0 - 0.25 * 0.25)
    # someone who leaves the group eats a full meal again
    s.social.leave(members[1], quiet=True)
    H.hunger[members[1]] = 1.0
    s._eat_drink(H.alive & (H.mode != M_ESCAPED))
    assert np.isclose(H.hunger[members[1]], 0.75)


def test_hunger_costs_a_well_fed_leader_more_trust_than_a_hungry_one():
    drops = {}
    for leader_hungry in (False, True):
        s = small_sim()
        H = s.H
        g, members, base = _hungry_enclave(s, food_per_head=50.0)
        L = members[0]
        for m in members[1:]:
            s.social.set(m, L, 6.0, "test")
            H.hunger[m] = 2.0
            H.compassion[m] = 5.0
        H.hunger[L] = 2.0 if leader_hungry else 0.0
        s.scarcity._strain(g, L, members[1:], 0.5)
        drops[leader_hungry] = np.mean([6.0 - s.social.get(m, L) for m in members[1:]])
    assert drops[False] > 4 * drops[True] > 0


def test_food_goes_missing_someone_is_blamed_and_a_hard_leader_throws_them_out():
    s = small_sim()
    H = s.H
    wb = s.world.b
    g, members, base = _hungry_enclave(s, food_per_head=5.0, leader_compassion=2.0)
    L = members[0]
    for m in members[1:]:
        H.hunger[m] = 2.0
    s.rng = _Rolls(s.rng, 0.0)            # every chance comes up
    before = float(wb["food"][base])
    s.scarcity._theft(g, L, base, members, members[1:])
    assert s.log.counts.get("stole_food") == 2       # at most two a day
    assert s.log.counts.get("food_missing") == 1
    assert s.log.counts.get("cast_out") == 1
    thieves = [m for m in members[1:] if H.food[m] > 0]
    assert len(thieves) == 2 and float(wb["food"][base]) < before
    assert sum(1 for m in thieves if H.group[m] != g.gid) == 1    # the one blamed is out...
    out = next(m for m in thieves if H.group[m] != g.gid)
    assert base in s._refused[out]                                  # ...and not let back in
    # a thief keeps what they took: nothing of theirs is shared at the next meal
    kept = next(m for m in thieves if H.group[m] == g.gid)
    have = float(H.food[kept])
    s._share(H.alive & (H.mode != M_ESCAPED), H.food, H.hunger > 0.25, 0.25)
    assert float(H.food[kept]) == have


def test_a_group_that_has_lost_faith_in_its_leader_splits_along_trust_lines():
    s = small_sim()
    H = s.H
    wb = s.world.b
    g, members, base = _hungry_enclave(s, n=12, food_per_head=5.0)
    L, R = members[0], members[1]
    faction, loyal = members[1:6], members[6:]
    for m in members[1:]:
        s.social.set(m, L, 2.0 if m in faction else 7.0, "test")
        s.social.set(m, R, 8.0 if m in faction else 3.0, "test")
    H.leadership[R] = 8.0
    s.rng = _Rolls(s.rng, 0.0)
    store = float(wb["food"][base])
    s.scarcity._split(g, L, base, members, 5.0, 0.5)
    assert s.log.counts.get("split") == 1
    g2 = H.group[R]
    assert g2 != g.gid and s.social.groups[int(g2)].leader == R
    assert all(H.group[m] == g2 for m in faction)
    assert all(H.group[m] == g.gid for m in [L] + loyal)
    took = store - float(wb["food"][base])
    assert took > 0 and np.isclose(float(H.food[np.array(faction)].sum()), took, rtol=1e-4)
    assert all(base in s._refused[m] for m in faction)
    # the old gate stays shut to them for a while, even to someone it would take on skill
    assert all(s.scarcity.barred_from(m, base) for m in faction)
    assert not s.social.gate(faction[0], g)
    s.tick += 11 * s.ticks_per_day
    assert not s.scarcity.barred_from(faction[0], base)


def test_scarcity_switched_off_does_nothing():
    s = small_sim(extra=["scarcity.enabled=false"])
    g, members, base = _hungry_enclave(s, food_per_head=1.0, leader_compassion=1.0)
    s.scarcity.daily()
    assert not any(s.log.counts.get(k) for k in ("rations", "stole_food", "food_missing", "cast_out", "split"))
    assert g.ration == 1.0


# ------------------------------------------------------------ how a group is run (rule.py)
def _recorder(s):
    seen = []
    ev = s.log.ev

    def rec(k, **kw):
        seen.append((k, kw))
        ev(k, **kw)
    s.log.ev = rec
    return seen


def test_a_hard_leader_rules_by_fear_and_kind_equals_make_a_council():
    s = small_sim()
    H = s.H
    g, members, base = _hungry_enclave(s, n=8, food_per_head=200.0, leader_compassion=2.0)
    H.violence[members[0]] = 6.0
    s.rule._group(g)
    assert g.style == "fear" and s.log.counts.get("rule") == 1
    s2 = small_sim()
    H = s2.H
    g2, m2, b2 = _hungry_enclave(s2, n=8, food_per_head=200.0)
    for m in m2:
        H.compassion[m], H.sociability[m], H.violence[m] = 7.0, 7.0, 1.0
        for o in m2:
            if o != m:
                s2.social.set(m, o, 5.0, "test")
    s2.rule._group(g2)
    assert g2.style == "council"


def test_a_council_votes_and_a_vote_can_fail():
    s = small_sim()
    g, members, base = _hungry_enclave(s, n=8, food_per_head=200.0)
    assert not s.rule.vote(g, "raid", lambda m: 0.0)
    assert s.rule.vote(g, "raid", lambda m: 1.0)
    assert s.log.counts.get("vote") == 2


def test_a_council_puts_a_raid_to_everyone():
    s = small_sim()
    g, members, base, target = _enclave_ready_to_raid(s)
    g.style = "council"
    s.rng = _Rolls(s.rng, 0.0)                   # the leader wants it, and every vote is yes
    s.social._plan_raid(g, members, food_days=10.0)
    assert s.log.counts.get("vote") == 1
    assert [x for x in s.social.groups.values() if x.kind == "raid"]


def _rival_setup(s, rival_violence=2.0):
    H = s.H
    g, members, base = _hungry_enclave(s, n=10, food_per_head=200.0)
    L, R = members[0], members[1]
    for m in members:
        H.violence[m] = 2.0
    H.violence[R] = rival_violence
    H.leadership[R], H.nerve[R], H.nerve[L] = 8.0, 8.0, 3.0
    for m in members[2:]:
        s.social.set(m, L, 2.0, "test")
        s.social.set(m, R, 8.0, "test")
    s.rng = _Rolls(s.rng, 0.0)
    s.tick = g.created + 5 * s.ticks_per_day     # past the group's first days
    s.rule._group(g)                             # the rival starts winning people over
    assert s.log.counts.get("courting") == 1 and g.rival == R
    s.tick += 3 * s.ticks_per_day
    s.rule._group(g)                             # and then makes their play
    assert s.log.counts.get("challenge") == 1
    return g, L, R


def test_a_rival_who_has_won_the_room_takes_over():
    s = small_sim()
    g, L, R = _rival_setup(s)
    assert g.leader == R and s.H.alive[L]


def test_a_violent_challenge_can_end_in_a_killing():
    s = small_sim()
    g, L, R = _rival_setup(s, rival_violence=8.0)
    assert not s.H.alive[L] and g.leader == R and g.style == "fear"


def _raiders_with_people_at_home(s):
    """A raid-ready enclave where nobody is a dependent, so two able adults stay home when the party goes."""
    s.H.dependent[400:410] = False
    return _enclave_ready_to_raid(s)


def test_a_leader_out_on_a_raid_is_still_the_leader_when_they_get_back():
    s = small_sim()
    g, members, base, target = _raiders_with_people_at_home(s)
    L = members[0]
    raid = _launch(s, g, members)
    assert g.away_leader == L and g.leader != L      # someone minds the place
    s.social.resolve_raid(raid, target)
    s.social.raid_returned(raid)
    assert g.leader == L and g.away_leader == -1
    assert s.log.counts.get("new_leader", 0) == 0


def test_a_leader_who_dies_on_a_raid_gets_a_successor_at_home():
    s = small_sim()
    g, members, base, target = _raiders_with_people_at_home(s)
    L = members[0]
    raid = _launch(s, g, members)
    seen = _recorder(s)
    s.kill(L, D_KILLED)
    s.social.resolve_raid(raid, target)
    s.social.raid_returned(raid)
    assert g.away_leader == -1 and g.leader != L and s.H.alive[g.leader]
    home = [kw for k, kw in seen if k in ("new_leader", "succession") and kw["g"] == g.gid]
    assert len(home) == 1


def test_a_leader_s_death_with_two_near_equal_heirs_is_contested():
    s = small_sim()
    H = s.H
    g, members, base = _hungry_enclave(s, n=10, food_per_head=200.0)
    L, A, B = members[:3]
    for m in members[3:]:
        H.leadership[m], H.nerve[m] = 2.0, 2.0
    H.leadership[A] = H.leadership[B] = 7.0
    H.nerve[A] = H.nerve[B] = 6.0
    for k, m in enumerate(members[3:]):
        s.social.set(m, A, 7.0 if k % 2 == 0 else 3.0, "test")
        s.social.set(m, B, 3.0 if k % 2 == 0 else 7.0, "test")
    s.kill(L, D_KILLED)
    assert s.log.counts.get("succession") == 1 and g.leader in (A, B)
    assert g.pending_split is not None


def test_rule_switched_off_does_nothing():
    s = small_sim(extra=["rule.enabled=false"])
    H = s.H
    g, members, base = _hungry_enclave(s, n=10, food_per_head=200.0, leader_compassion=1.0)
    H.violence[members[0]] = 9.0
    s.rule.daily()
    s.kill(members[0], D_KILLED)
    assert not any(s.log.counts.get(k) for k in ("rule", "courting", "challenge", "vote", "succession"))
    assert g.style == ""


def test_an_enclave_leader_away_from_home_is_a_visitor_elsewhere_and_is_replaced_if_gone_for_days():
    s = small_sim()
    H = s.H
    g, members, base = _hungry_enclave(s, n=10, food_per_head=200.0)
    L = members[0]
    assert s.social.leads_elsewhere(L) and not s.social.leads_elsewhere(L, g)
    assert not s.social.leads_elsewhere(members[1])
    away = int(s.world.residences[60])
    s.move_inside(L, away, 0)
    assert not s.rule._gone_too_long(g)          # just left: the clock starts
    s.tick += 4 * s.ticks_per_day
    assert s.rule._gone_too_long(g) and g.leader != L and H.group[L] < 0


def test_a_scattered_raid_party_still_belongs_to_its_enclave():
    s = small_sim()
    g, members, base, target = _raiders_with_people_at_home(s)
    L = members[0]
    raid = _launch(s, g, members)
    party = list(raid.party0)
    raid.raid_state = "returning"
    raid.turn_tick = s.tick - 2 * s.ticks_per_day
    s.social.raid_watch()
    assert raid.gid not in s.social.groups
    assert all(s.H.group[m] == g.gid for m in party)
    s.rule.daily()
    assert g.leader == L and g.away_leader == -1


# ---------------------------------------------------------------- strain, talk, fights, couples (mood.py)
def _two_strangers_inside(s):
    H = s.H
    b = int(s.world.residences[30])
    ad = np.flatnonzero((H.age >= 25) & (H.age <= 40) & ~H.dependent)
    i = int(ad[0])
    j = int(next(p for p in ad[1:] if H.hh[p] != H.hh[i] and H.male[p] != H.male[i]))
    for p in (i, j):
        s.move_inside(p, b, 0)
        H.aware[p] = True
    return i, j, b


def test_a_brawl_hurts_both_turns_the_room_and_carries_outside():
    s = small_sim()
    H = s.H
    i, j, b = _two_strangers_inside(s)
    w = int(np.flatnonzero((H.age >= 30) & (H.hh != H.hh[i]) & (H.hh != H.hh[j]))[0])
    s.move_inside(w, b, 0)
    before = (float(H.injury[i]), float(H.injury[j]), s.social.get(w, i), s.social.get(i, j))
    noises = len(s.noises)
    s.mood._brawl(i, j, b, [w], "an insult")
    assert H.injury[i] > before[0] and H.injury[j] > before[1]
    assert s.social.get(w, i) < before[2] and s.social.get(i, j) < before[3]
    assert len(s.noises) == noises + 1 and s.noises[-1][3] == s.SND["shout"]
    assert s.log.counts.get("brawl") == 1


def test_hunger_and_grief_wear_someone_down_until_they_break():
    s = small_sim(extra=["mood.break_prob_per_hour=1.0"])
    H = s.H
    i, j, b = _two_strangers_inside(s)
    H.hunger[i] = 5.0
    H.thirst[i] = 2.0
    H.nerve[i] = 1.0
    calm = float(s.mood.strain[j])
    s.mood.shock[i] = 6.0
    for _ in range(40):
        s.mood.hourly()
        s.tick += 12
        if s.log.counts.get("breakdown"):
            break
    assert s.log.counts.get("breakdown") == 1
    assert s.mood.strain[i] <= s.cfg.mood.after_break + 0.01
    assert s.mood.strain[j] < 3.0 and calm < 3.0


def test_two_who_trust_each_other_get_together_and_part_when_the_trust_is_gone():
    s = small_sim()
    i, j, b = _two_strangers_inside(s)
    s.mood.drawn_to[[i, j]] = 0
    soc = s.social
    soc.set(i, j, 8.5, "test")
    soc.set(j, i, 8.5, "test")
    for _ in range(50):
        s.mood._court(i, j, b)
        if s.mood.partner[i] == j:
            break
    assert s.mood.partner[i] == j and s.mood.partner[j] == i
    s.kill(j, D_KILLED)
    assert s.mood.partner[i] == -1 and s.mood.shock[i] >= s.cfg.mood.grief_partner
    k = int(np.flatnonzero((s.H.age >= 25) & (s.H.age <= 40) & (s.H.hh != s.H.hh[i]) & (s.H.male != s.H.male[i]) & s.H.alive)[3])
    s.mood.partner[i], s.mood.partner[k] = k, i
    soc.set(k, i, 2.0, "test")
    s.mood.daily()
    assert s.mood.partner[i] == -1 and s.log.counts.get("breakup") == 1


# ---------------------------------------------------------------- walls (walls.py)
def test_nobody_stands_on_a_roof():
    from types import SimpleNamespace
    from zombiesim.walls import Walls
    b = {"x": np.array([100.0, 300.0], np.float32), "y": np.array([100.0, 100.0], np.float32)}
    foot = {"fw": np.array([20.0, 40.0], np.float32), "fd": np.array([10.0, 10.0], np.float32),
            "fang": np.array([0.0, np.pi / 2], np.float32)}
    w = Walls(SimpleNamespace(b=b, n_b=2, foot=foot))
    assert w.on
    x, y, moved = w.push_out([103.0, 150.0, 301.0], [98.0, 100.0, 115.0])
    assert list(moved) == [True, False, True]
    assert abs(y[0] - 100.0) >= 5.0 and x[0] == pytest.approx(103.0)    # out the nearer (long) side
    assert abs(x[2] - 300.0) >= 5.0                                        # the turned house: its long side faces east
    _, _, kept = w.push_out([103.0], [98.0], skip=np.array([0]))
    assert not kept.any()                                                  # the house they are going into
    rng = np.random.default_rng(0)
    fx, fy = w.at_wall(np.zeros(20, np.int64), np.full(20, 60.0), np.full(20, 101.0), rng)
    assert (fx < 90.0).all() and (fx > 80.0).all()                        # at the west wall, facing them


# ---------------------------------------------------------------- hope: the dead go quiet and wander off
def test_a_crowd_with_no_sign_of_the_living_goes_quiet():
    from zombiesim import zombies
    s = small_sim()
    ids = [s.Z.spawn(2000.0 + k % 7, 2000.0 + k // 7, -1, 0, -1, 0) for k in range(60)]
    s.tick = 3 * s.tick if s.tick else 3
    zombies.build_moans(s)
    loud = float(s.moan.sample(np.array([2200.0], np.float32), np.array([2000.0], np.float32))[0][0])
    s.Z.fed_t[ids] = s.tick - 3 * s.ticks_per_day
    s.tick += 3
    zombies.build_moans(s)
    quiet = float(s.moan.sample(np.array([2200.0], np.float32), np.array([2000.0], np.float32))[0][0])
    assert loud > s.cfg.zombies.hear_threshold and quiet < loud * 0.2


def test_a_shotgun_does_more_to_a_brute_than_a_pistol():
    from zombiesim import combat
    s = small_sim(extra=["specials.brute=1.0", "specials.howler=0", "specials.lurker=0", "specials.runner=0"])
    H, Z = s.H, s.Z
    x, y = s.world.width * 0.5, s.world.height * 0.5
    dealt = {1: 0.0, 3: 0.0}
    for gun in (1, 3):
        for k in range(30):
            s.rng = np.random.default_rng([k, gun])
            p = int(np.flatnonzero(~H.dependent & (H.age >= 25) & (H.age <= 50))[k])
            H.alive[p] = True; H.infected[p] = False; H.mode[p] = M_WALK; H.b[p] = -1
            H.x[p], H.y[p] = x, y
            H.aware[p] = True; H.asleep[p] = False; H.fear[p] = 0.0
            H.nerve[p] = 9.0; H.firearm[p] = 6.0; H.gun[p] = gun; H.ammo[p] = 50; H.action[p] = A_FIGHT
            z = _brute(s, x, y)
            combat.fight(s, [p], np.array([z]), False)
            dealt[gun] += float(Z.dmg[z].sum())         # what got through its frame
            Z.alive[z] = False
    assert dealt[3] > 1.5 * dealt[1]


def test_the_body_it_rose_in_shapes_the_dead():
    s = small_sim(extra=["specials.enabled=false"])
    H, Z = s.H, s.Z
    child = int(np.flatnonzero((H.age >= 5) & (H.age <= 8))[0])
    strong = int(np.flatnonzero((H.age >= 20) & (H.age <= 40) & (H.strength >= 7.5) & (H.fitness >= 7))[0])
    old = int(np.flatnonzero(H.age >= 90)[0]) if (H.age >= 90).any() else None
    bed = int(np.flatnonzero(H.mobile == False)[0]) if (~H.mobile).any() else None   # noqa: E712
    zs = {}
    for name, p in (("child", child), ("strong", strong), ("old", old), ("bed", bed)):
        if p is None:
            continue
        z = Z.spawn(100.0, 100.0, -1, 0, p, 0)
        s.specials.on_rise(z, p)
        zs[name] = z
    c, g = zs["child"], zs["strong"]
    assert Z.body[c] < 0.8 < 1.2 < Z.body[g]
    assert Z.stride[c] < Z.stride[g]
    assert not Z.crawl[c] and not Z.crawl[g]
    for name in ("old", "bed"):
        if name in zs:
            assert Z.crawl[zs[name]]
    assert "old" in zs or "bed" in zs


def test_bare_hands_never_get_through_a_brute():
    from zombiesim import combat
    s = small_sim(extra=["specials.brute=1.0", "specials.howler=0", "specials.lurker=0", "specials.runner=0",
                         "strain.enabled=false"])
    H, Z = s.H, s.Z
    x, y = s.world.width * 0.5, s.world.height * 0.5
    through = 0.0
    for k in range(15):
        _street_fight(s, 6, 0, armed=False, seed=k)
        ppl = [int(i) for i in np.flatnonzero(~H.dependent & (H.age >= 25) & (H.age <= 50))[:6]]
        for p in ppl:
            H.nerve[p] = 9.0
            H.melee_w[p] = 0                              # fists
        z = _brute(s, x, y)
        for _ in range(3):
            live = [p for p in ppl if H.alive[p] and not H.infected[p]]
            if live and Z.alive[z]:
                combat.fight(s, live, np.array([z]), False)
        through += float(Z.dmg[z].sum())
        assert Z.alive[z]
        Z.alive[z] = False
    assert through == 0.0
    # and the dice: no roll of a d100 with nothing added beats armor over 100
    from zombiesim.body import Arms
    rng = np.random.default_rng(0)
    assert not any(Arms.through(rng, 0.0, 101.0) for _ in range(2000))
    assert any(Arms.through(rng, 30.0, 105.0) for _ in range(2000))


def test_a_hard_hat_turns_blows_to_the_head():
    from zombiesim.body import G_HARDHAT, HEAD
    s = small_sim(extra=["specials.enabled=false", "strain.enabled=false"])
    Z, A = s.Z, s.arms
    z = Z.spawn(100.0, 100.0, -1, 0, -1, 0)
    bare = A.z_armor_of(Z, z, HEAD, False)
    Z.gear[z] = G_HARDHAT
    assert A.z_armor_of(Z, z, HEAD, False) == bare + A.gear[G_HARDHAT]
    Z.cond[z] = 0.1
    assert A.z_armor_of(Z, z, HEAD, False) < bare + A.gear[G_HARDHAT]      # rotted: softer underneath


def test_a_scratch_only_sometimes_carries_it_and_they_dont_know():
    for prob, want in ((0.0, False), (1.0, True)):
        s = small_sim(extra=[f"infection.scratch_infect_prob={prob}", "strain.enabled=false"])
        H = s.H
        p = int(np.flatnonzero(~H.dependent & (H.age >= 25))[0])
        z = s.Z.spawn(float(H.x[p]), float(H.y[p]), -1, 0, -1, 0)
        s.bite(p, z, scratch=True)
        assert bool(H.infected[p]) == want
        assert not H.knows_bitten[p]                      # "it's only a scratch"
        assert H.scratched_tick[p] == s.tick
        assert H.injury[p] > 0 and (H.pstage[p] > 0).any()


def test_a_leg_left_to_rot_comes_off_or_kills():
    from zombiesim.body import LLEG, W_INFECTED, W_LOST, W_NECROTIC
    s = small_sim(extra=["strain.enabled=false"])
    H = s.H
    p = int(np.flatnonzero(~H.dependent & (H.age >= 25) & (H.age <= 50))[0])
    s.wounds.hurt(p, 2.0, part=LLEG)
    H.pstage[p, LLEG] = W_INFECTED
    s.wounds.sync(p)
    assert H.wound_inf[p]
    for _ in range(6):
        s.wounds.daily(p)
    assert H.pstage[p, LLEG] == W_NECROTIC
    assert s.wounds.limbs_out(p)[1] == 1
    medic = int(np.flatnonzero(~H.dependent & (H.age >= 25) & (H.age <= 60))[1])
    H.medical[medic] = 8.0
    done = s.wounds.treat(medic, p, has_meds=True)
    assert ("amputated", LLEG) in done
    assert H.pstage[p, LLEG] == W_LOST and not H.wound_inf[p]
    assert s.walk_speed(p) < 0.6 * (s.cfg.humans.walk_base_mps + s.cfg.humans.walk_per_fitness * float(H.fitness[p]))


def test_an_injury_written_the_old_way_lands_on_the_body():
    s = small_sim(extra=["strain.enabled=false"])
    H = s.H
    p = int(np.flatnonzero(~H.dependent & (H.age >= 25))[0])
    H.injury[p] = 4.0
    s.wounds.absorb(p)
    assert (H.part[p] > 0).any() and abs(float(H.injury[p]) - 4.0) < 0.6


def test_rooftops_see_over_town_and_fields_see_far():
    from zombiesim.sight import Sight
    s = small_sim(extra=["strain.enabled=false"])
    sg = Sight(s.world, s.cfg)
    if not (sg.cover > 0.05).any():
        pytest.skip("no built-up cells in the test county")
    # the most built-up cell, and a line across it
    c = int(np.argmax(sg.cover))
    cx, cy = (c % sg.nx + 0.5) * sg.cell, (c // sg.nx + 0.5) * sg.cell
    x0, y0, x1, y1 = cx - 150.0, cy, cx + 150.0, cy
    ground = np.mean([sg.p_clear(x0, y0, 1.6, x1, y1) for _ in range(3)])
    roof = sg.p_clear(x0, y0, float(sg.roof.max()) + 6.0, x1, y1)
    assert roof > ground
    # open country: nothing but tree lines
    e = int(np.argmin(sg.cover + (sg.roof > 0)))
    ex, ey = (e % sg.nx + 0.5) * sg.cell, (e // sg.nx + 0.5) * sg.cell
    assert sg.p_clear(ex, ey, 1.6, ex + 200.0, ey) > 0.6


def test_a_guard_with_a_rifle_picks_off_the_dead_coming_in():
    s = small_sim(extra=["strain.enabled=false", "specials.enabled=false", "watch.every_ticks=1"])
    H, Z = s.H, s.Z
    s.alert_tick = 0
    s.tick = 2 * s.ticks_per_day + 12 * 12            # noon, two days in
    b = int(np.flatnonzero(s.world.b["type"] == B_FARMHOUSE)[0])
    p = int(np.flatnonzero(~H.dependent & (H.age >= 25) & (H.age <= 50))[0])
    H.alive[p] = True; H.mode[p] = M_INSIDE; H.b[p] = b; H.floor[p] = 0
    H.x[p], H.y[p] = s.world.b["x"][b], s.world.b["y"][b]
    H.aware[p] = True; H.asleep[p] = False; H.action[p] = A_GUARD
    H.gun[p] = 2; H.ammo[p] = 100; H.firearm[p] = 7.0; H.nerve[p] = 8.0; H.fear[p] = 2.0
    zs = [Z.spawn(float(H.x[p]) + 120.0 + 5 * k, float(H.y[p]), -1, 0, -1, s.tick) for k in range(6)]
    for z in zs:
        Z.tb[z] = b
    s._recount_zombies()
    s._vis = None
    for _ in range(4):
        s.watch.step()
        s.tick += 1
    assert H.ammo[p] < 100
    assert (~Z.alive[np.array(zs)]).sum() >= 1


def test_armed_defenders_can_drive_off_a_raid():
    from zombiesim.gunfight import skirmish
    s = small_sim(extra=["strain.enabled=false"])
    H = s.H
    ppl = [int(i) for i in np.flatnonzero(~H.dependent & (H.age >= 25) & (H.age <= 50))[:8]]
    raiders, defenders = ppl[:4], ppl[4:]
    wins = {"a": 0, "b": 0}
    for k in range(20):
        s.rng = np.random.default_rng(k)
        for p in ppl:
            H.alive[p] = True; H.part[p] = 0; H.pstage[p] = 0; H.injury[p] = 0; H.aware[p] = True
            H.nerve[p] = 6.0; H.fear[p] = 2.0; H.firearm[p] = 5.0; H.melee[p] = 5.0; H.melee_w[p] = 2
        for p in raiders:
            H.gun[p] = 1; H.ammo[p] = 30
        for p in defenders:
            H.gun[p] = 3; H.ammo[p] = 30
        r = skirmish(s, raiders, defenders, d0=4.0, b=0, b_cover=0.6)
        if r["broke"]:
            wins["a" if r["broke"] == "b" else "b"] += 1
    assert wins["b"] > wins["a"]          # dug in, with shotguns


def test_walkers_turn_back_from_a_door_the_dead_are_milling_around():
    s = small_sim(extra=["strain.enabled=false", "specials.enabled=false"])
    H, Z = s.H, s.Z
    s.alert_tick = 0
    s.tick = 2 * s.ticks_per_day + 12 * 12
    b = int(np.flatnonzero(s.world.b["type"] == B_HOUSE)[5])
    bx, by = float(s.world.b["x"][b]), float(s.world.b["y"][b])
    p = int(np.flatnonzero(~H.dependent & (H.age >= 25) & (H.age <= 50))[0])
    H.alive[p] = True; H.mode[p] = M_WALK; H.b[p] = -1; H.aware[p] = True; H.action[p] = A_SEEK_SAFE
    H.x[p], H.y[p] = bx - 200.0, by
    H.moving[p] = True; H.target_b[p] = b
    for k in range(5):
        Z.spawn(bx + 20.0 + 3 * k, by + 10.0, -1, 0, -1, s.tick)
    s._recount_zombies()
    s._look_ahead()
    assert not H.moving[p] and H.target_b[p] == -1
    assert b in (s.refused_for(p) or ())
    assert not s.shelter_ok(p, b) or b in s.refused_for(p)



def _hungry_at_home(s, i=300):
    H = s.H
    b = int(s.world.residences[5])
    s.move_inside(i, b, 0)
    H.aware[i] = True
    H.nerve[i] = 9
    H.fear[i] = 0.0
    H.food[i] = 0.0                        # hungry, and nothing in the house: going out for supplies is on the list
    s.world.b["food"][b] = 0
    H.group[i] = -1
    s.tick = 3 * s.ticks_per_day
    return b


def test_driven_off_by_the_dead_they_lie_low_and_keep_clear_of_the_spot_for_a_while():
    from zombiesim.ai import OUTDOOR_MOVES
    s = small_sim()
    H = s.H
    i = 300
    b = _hungry_at_home(s, i)
    out = lambda: {o[0]: o[1] for o in s.ai.options(i, s.ai.context(i))}  # noqa: E731
    calm = out()
    assert any(a in OUTDOOR_MOVES for a in calm)
    s.ai.scared(i, s.ai.context(i))
    assert b in (s.refused_for(i) or ())             # the doors around where it happened
    low = out()
    assert low[A_STAY] >= 3.5                         # waiting them out, food or no food
    assert all(low[a] <= calm[a] * 0.13 for a in calm if a in OUTDOOR_MOVES)
    hold = s.ai.scare_hold(i)
    s.ai.scared(i, s.ai.context(i))                   # driven off the same spot again: longer
    assert s.ai.scare_n[i] == 2 and s.ai.scare_hold(i) == 2 * hold
    s.tick += s.ai.scare_hold(i) + 1
    after = out()
    assert b not in (s.refused_for(i) or ())
    assert all(after[a] > low[a] * 5 for a in after if a in OUTDOOR_MOVES and a in low)


def test_a_plan_survives_running_from_the_dead():
    s = small_sim()
    H = s.H
    i = 300
    _hungry_at_home(s, i)
    x = s.find_supplies(i)
    assert x >= 0
    s.ai.plan_a[i], s.ai.plan_t[i], s.ai.plan_tick[i] = A_SCAVENGE, x, s.tick
    for _ in range(8):
        H.action[i], H.target_b[i] = A_FLEE, -1   # ran, and the dead are gone now
        H.decide_now[i] = True
        s.ai.decide(i)
        assert H.action[i] == A_SCAVENGE and H.target_b[i] == x


def test_they_do_not_head_straight_back_to_the_place_they_just_left():
    s = small_sim()
    H = s.H
    i = 300
    _hungry_at_home(s, i)
    y = int(s.world.residences[40])
    c = s.ai.context(i)
    opts = [(A_SEEK_SAFE, 5.0, 0.0, y), (A_STAY, 2.0, 0.0, -1)]
    assert s.ai._settle(i, c, opts, True)[0][1] == 5.0
    s.ai.left_b[i], s.ai.left_t[i] = y, s.tick
    assert s.ai._settle(i, c, opts, True)[0][1] == 1.5
    H.home[i] = y                                     # home is another matter
    assert s.ai._settle(i, s.ai.context(i), opts, True)[0][1] == 5.0


def test_mind_switched_off_keeps_no_plan_and_no_scare():
    s = small_sim(extra=["mind.enabled=false"])
    H = s.H
    i = 300
    _hungry_at_home(s, i)
    for _ in range(4):
        H.decide_now[i] = True
        s.ai.decide(i)
    assert s.ai.plan_a[i] == -1 and s.ai.scare_t[i] < 0 and not s.ai.mind_on



def _one_on_the_floor(s, i=300, person=-1):
    H = s.H
    b = int(s.world.residences[5])
    s.move_inside(i, b, 0)
    H.aware[i] = True
    H.asleep[i] = False
    H.nerve[i] = 6
    H.fear[i] = 2.0
    H.group[i] = -1
    H.age[i] = 40
    H.dependent[i] = False
    s.tick = s.ticks_per_day // 2
    z = s.Z.spawn(float(s.world.b["x"][b]), float(s.world.b["y"][b]), b, 0, person, s.tick)
    s._recount_zombies()
    return b, z


def test_someone_who_does_not_understand_goes_up_to_one_instead_of_running():
    s = small_sim()
    i = 300
    _one_on_the_floor(s, i)
    sc = lambda: {o[0]: o[1] for o in s.ai.options(i, s.ai.context(i))}  # noqa: E731
    s.know.level[i] = 1
    o = sc()
    assert o[A_APPROACH] > o[A_FLEE]
    s.know.level[i] = 2
    o = sc()
    assert A_APPROACH not in o and A_FLEE in o


def test_understanding_spreads_by_talk_in_the_same_building():
    s = small_sim()
    H = s.H
    b = int(s.world.residences[5])
    a, q = 300, 301
    for p in (a, q):
        s.move_inside(p, b, 0)
        H.aware[p] = True
        H.asleep[p] = False
    s.know.level[a], s.know.level[q] = 3, 1
    for t in range(0, 400, 2):
        s.tick = t
        s.know.tick()
    assert s.know.level[q] == 3


def test_a_fight_lived_through_teaches_and_only_the_taught_go_for_the_head():
    s = small_sim()
    H = s.H
    i = 300
    s.know.level[i] = 1
    assert not s.know.head(i) and not s.bite_is_fatal_known(i)
    s.survived_threat(i, 1)
    # getting away from one: they're dangerous; what a bite does, nobody has told them yet
    assert s.know.level[i] == 2 and not s.bite_is_fatal_known(i) and not s.know.head(i)
    s.survived_threat(i, 1)
    assert s.know.head(i) and not s.bite_is_fatal_known(i)      # where to hit them, not what a bite does
    s.know.raise_to(i, 2, "told")
    assert s.bite_is_fatal_known(i)
    assert s.log.counts.get("understands")


def test_someone_who_sees_a_turned_wife_may_go_to_her():
    s = small_sim(extra=["know.loved_p=10"])
    H = s.H
    i, wife = 300, 301
    H.hh[wife] = H.hh[i]
    H.hh_members[H.hh[i]] = list(set(H.hh_members[H.hh[i]]) | {i, wife})
    H.attachment[i] = 8.0
    H.alive[wife] = False
    b, z = _one_on_the_floor(s, i, person=wife)
    s.know._loved_ones()
    assert H.action[i] == A_APPROACH and s.log.counts.get("went_to_turned") == 1
    s.know._loved_ones()                               # weighed once, not every tick
    assert s.log.counts.get("went_to_turned") == 1


def test_know_switched_off_leaves_understanding_to_the_alert():
    s = small_sim(extra=["know.enabled=false"])
    i = 300
    _one_on_the_floor(s, i)
    assert not any(o[0] == A_APPROACH for o in s.ai.options(i, s.ai.context(i)))
    s.survived_threat(i, 1)
    assert s.know.level[i] == 0 and not s.bite_is_fatal_known(i)


def _bitten_unknowing(s, i=300, wife=301, wife_level=1):
    """i is bitten without knowing what a bite means, at home with his wife."""
    H = s.H
    b = int(s.world.residences[7])
    H.home[i] = H.home[wife] = b
    H.hh[wife] = H.hh[i]
    H.hh_members[H.hh[i]] = list(set(H.hh_members[H.hh[i]]) | {i, wife})
    for p in (i, wife):
        s.move_inside(p, b, 0)
        H.aware[p] = True
        H.asleep[p] = False
        H.dependent[p] = False
        H.mobile[p] = True
        H.age[p] = 40
        H.group[p] = -1
        s.know.level[p] = 1
    s.know.level[wife] = wife_level
    s.tick = s.ticks_per_day // 2
    H.infected[i] = True
    H.knows_bitten[i] = True
    H.bitten_tick[i] = s.tick
    H.turn_tick[i] = s.tick + 100
    s.know.on_bitten(i)
    return b


def test_a_bite_before_they_understand_is_only_a_bite():
    s = small_sim(extra=["know.shrug_p=1"])
    H = s.H
    i = 300
    b = _bitten_unknowing(s, i)
    assert i in s.know.shrugged and s.log.counts.get("shrugs_off") == 1
    # away from home: they want it seen to, or to get home; hiding it or asking to be locked up doesn't occur to them
    other = next(int(x) for x in s.world.residences if int(x) != b)
    s.move_inside(i, other, 0)
    acts = [o[0] for o in s.ai.options(i, s.ai.context(i))]
    assert A_SEEK_SAFE in acts and A_CONCEAL not in acts and A_ISOLATE not in acts


def test_the_fever_puts_them_to_bed_and_the_family_sits_with_them():
    s = small_sim(extra=["know.shrug_p=1"])
    H = s.H
    i, wife = 300, 301
    b = _bitten_unknowing(s, i, wife)
    s.tick += 80                                       # well into the time to turning
    s.know._bites()
    assert s.log.counts.get("fever") == 1 and s.log.counts.get("sat_with") == 1
    assert s.know.carer.get(wife) == i and H.floor[wife] == H.floor[i]
    s.know._bites()
    assert H.asleep[i]
    assert any(o[0] == A_STAY and o[1] >= 8 for o in s.ai.options(wife, s.ai.context(wife)))


def test_someone_who_knows_sees_the_fever_for_what_it_is():
    s = small_sim(extra=["know.shrug_p=1"])
    i, wife = 300, 301
    _bitten_unknowing(s, i, wife, wife_level=2)
    s.tick += 80
    s.know._bites()
    s.know._bites()
    assert s.log.counts.get("recognised_bite") == 1 and i not in s.know.shrugged
    assert s.bite_is_fatal_known(i)
    assert A_CONCEAL in [o[0] for o in s.ai.options(i, s.ai.context(i))]


def _named(s):
    s.alert_tick = 0
    s.tick = int(float(s.cfg.refuge.announce_hours) * 60 / s.dt_min) + 2
    s.tick += s.tick % 2
    s.refuge.tick()
    return s.refuge.places


def test_the_broadcast_names_refuges_and_people_go_and_wait_there():
    s = small_sim(extra=["refuge.min_people=1"])
    H = s.H
    places = _named(s)
    assert places and s.log.counts.get("refuge_named") == len(places)
    assert any(p["kind"] == "shelter" for p in places.values())
    i = 300
    home = int(s.world.residences[3])
    s.move_inside(i, home, 0)
    H.aware[i] = True
    H.group[i] = -1
    s.refuge.heard[i] = True
    opts = s.ai.options(i, s.ai.context(i))
    assert any(o[0] == A_SEEK_SAFE and o[3] in places for o in opts)
    # once there, they wait as told
    b = next(b for b, p in places.items() if p["kind"] == "shelter")
    s.move_inside(i, b, 0)
    s.tick += 2
    s.refuge.tick()
    assert s.log.counts.get("reached_refuge") == 1 and i in places[b]["arrived"]
    assert any(o[0] == A_STAY and o[1] >= float(s.cfg.refuge.stay) for o in s.ai.options(i, s.ai.context(i)))


def test_a_refuge_falls_when_the_dead_are_inside_and_the_toll_is_counted():
    s = small_sim(extra=["refuge.min_people=1"])
    H = s.H
    places = _named(s)
    b = next(iter(places))
    i = 300
    s.move_inside(i, b, 0)
    H.aware[i] = True
    s.refuge.on_turned(301, b)
    for _ in range(2):
        s.Z.spawn(float(s.world.b["x"][b]), float(s.world.b["y"][b]), b, 0, -1, s.tick)
    s._recount_zombies()
    s.tick += 2
    s.refuge.tick()
    assert s.log.counts.get("refuge_fell") == 1 and not places[b]["open"]
    H.alive[i] = False
    s.tick += int(float(s.cfg.refuge.toll_hours) * 60 / s.dt_min) + 2
    s.tick += s.tick % 2
    s.refuge.tick()
    assert s.log.counts.get("refuge_toll") == 1


def test_refuges_switched_off_name_nothing():
    s = small_sim(extra=["refuge.enabled=false"])
    assert not s.refuge.on
    s.alert_tick = 0
    s.tick = 200
    s.refuge.heard[:] = True
    assert not s.refuge.places
    assert not s.log.counts.get("refuge_named")


# ------------------------------------------------------------------ interiors (rooms.py)
def test_every_kind_of_building_gets_rooms_that_tile_its_floors_the_same_each_time():
    from zombiesim.rooms import layout
    for bt in B_NAMES:
        for floors, cap, res in ((1, 6, 2), (2, 60, 5), (3, 300, 0)):
            lay = layout(bt, floors, cap, res)
            assert lay == layout(bt, floors, cap, res)
            assert 1 <= len(lay) <= floors             # (a cabin is one storey whatever it says)
            for rooms in lay:
                assert rooms and len({r["name"] for r in rooms}) == len(rooms)
                area = 0.0
                for r in rooms:
                    x0, y0, x1, y1 = r["rect"]
                    assert 0 <= x0 < x1 <= 1 and 0 <= y0 < y1 <= 1
                    area += (x1 - x0) * (y1 - y0)
                assert abs(area - 1.0) < 1e-3          # no gaps, no overlaps
    homes = layout(B_HOUSE, 2, 8, 6)
    names = {r["name"] for f in homes for r in f}
    assert {"kitchen", "living room", "main bedroom", "bathroom"} <= names


def test_the_fever_is_in_a_bedroom_with_the_carer_and_a_bite_locked_away_in_a_room_that_locks():
    from zombiesim.rooms import BED, LOCK
    s = small_sim(extra=["know.shrug_p=1"])
    H = s.H
    i, wife = 300, 301
    b = _bitten_unknowing(s, i, wife)
    s.tick += 80
    s.know._bites()
    s.know._bites()
    s.interiors.tick()
    rs = s.interiors.rooms(b, int(H.floor[i]))
    assert rs[s.interiors.h[i]]["flags"] & BED
    assert s.interiors.h[wife] == s.interiors.h[i]
    j = 302
    s.move_inside(j, b, 0)
    s.actions.isolated[j] = True
    H.action[j] = A_ISOLATE
    s.interiors.tick()
    assert s.interiors.rooms(b, 0)[s.interiors.h[j]]["flags"] & LOCK


def test_rooms_change_nothing_that_happens_and_go_in_the_frames(tmp_path):
    import json
    from zombiesim.events import frame_files, load_frames
    logs, cols = [], []
    for k, on in enumerate(("true", "false")):
        out = tmp_path / f"r{k}"
        s = small_sim(out, ["run.days=1", "run.snapshot_every_ticks=1", f"interiors.enabled={on}"])
        for _ in range(200):
            s.step()
        s.log.close()
        s.snap.close()
        with gzip.open(out / "events.jsonl.gz", "rt") as f:
            evs = [json.loads(x) for x in f]
        logs.append([{kk: v for kk, v in e.items() if kk != "room"} for e in evs])
        if on == "true":
            assert any("room" in e for e in evs)
        else:
            assert not any("room" in e for e in evs)
        fr = load_frames(frame_files(out / "frames")[0])
        cols.append((fr[min((x for x in fr if x.startswith("h_")), key=lambda x: int(x[2:]))].shape[1],
                     fr[min((x for x in fr if x.startswith("z_")), key=lambda x: int(x[2:]))].shape[1]))
    assert logs[0] == logs[1]
    assert cols[0] == (cols[1][0] + 1, cols[1][1] + 1)


def test_a_garden_shed_is_a_poor_shelter_a_barn_a_better_one_and_a_house_the_best():
    import numpy as np
    from zombiesim.constants import B_HOUSE, B_SHED, B_STORE
    from zombiesim.sim import shelter_quality
    q = shelter_quality(np.array([B_SHED, B_SHED, B_SHED, B_STORE, B_HOUSE]), np.array([2, 5, 40, 30, 5]))
    assert q[0] < 0.2 < q[1] < q[2] < q[3] < q[4] == 1.0


def test_someone_who_saw_the_bite_and_knows_the_rules_puts_it_down_as_it_rises():
    s = small_sim(extra=["watch_turn.p_rules=1", "watch_turn.kin_mult=1"])
    H, Z = s.H, s.Z
    i, wife = 300, 301
    b = _bitten_unknowing(s, i, wife, wife_level=3)
    s.bite_seen[i] = True
    H.turn_tick[i] = s.tick
    others = np.flatnonzero(H.infected & (np.arange(H.n) != i))
    H.turn_tick[others] = s.tick + 10_000              # nobody else turns now
    down0 = s.counters["zombies_destroyed"]
    s._turning()
    z = int(np.flatnonzero(Z.person[:Z.n] == i)[0])
    assert not H.alive[i] and not Z.alive[z] and s.counters["zombies_destroyed"] == down0 + 1
    assert H.kills[wife] >= 1 and s.log.counts.get("put_down_turning") == 1
    # a bite nobody saw: it rises among them
    j = 302
    s.move_inside(j, b, 0)
    H.aware[j] = True; H.asleep[j] = False; H.age[j] = 30; H.infected[j] = True; H.turn_tick[j] = s.tick
    s._turning()
    zj = int(np.flatnonzero(Z.person[:Z.n] == j)[0])
    assert Z.alive[zj] and s.log.counts.get("put_down_turning") == 1


# ------------------------------------------------------------------ shooting: nerves, the head, windows
def test_a_frightened_novice_shakes_and_the_hardened_hold_steady():
    s = small_sim()
    H, A = s.H, s.arms
    i, j = 300, 301
    for p in (i, j):
        H.fear[p] = 9.0
    H.nerve[i], H.threats_survived[i], H.kills[i] = 3.0, 0, 0
    H.nerve[j], H.threats_survived[j], H.kills[j] = 8.0, 30, 40
    novice, hard = A.steady(H, i), A.steady(H, j)
    assert novice[0] < 0.65 and novice[1] < 0.5
    assert hard[0] > 0.9 and hard[1] > 0.85
    H.fear[i] = 2.0
    assert A.steady(H, i) == (1.0, 1.0)


def test_the_head_is_hard_to_find_for_a_poor_shot():
    s = small_sim()
    A = s.arms
    w = A.gun(2)
    poor, good = A.aim(w, 2.0, 1.0, 10.0), A.aim(w, 9.0, 1.0, 10.0)
    assert poor < 0.03 and good > 0.4
    assert A.aim(w, 9.0, 1.0, 200.0) < 0.5 * good          # and harder at range
    s2 = small_sim(extra=["arms.aim_pow=1", "arms.aim_gun=[0.1,0.05]"])
    assert abs(s2.arms.aim(w, 4.0, 1.0, 10.0) - 0.30) < 1e-9  # the straight line it was


def _window_siege(s, street=3):
    H, Z = s.H, s.Z
    b = int(s.world.residences[11])
    i = 300
    s.move_inside(i, b, 0)
    H.alive[i], H.aware[i], H.asleep[i] = True, True, False
    H.gun[i], H.ammo[i], H.firearm[i], H.fear[i] = 2, 40, 6.0, 1.0
    H.action[i] = A_FIGHT
    bx, by = float(s.world.b["x"][b]), float(s.world.b["y"][b])
    wall = [Z.spawn(bx + 4, by + k, -1, 0, -1, s.tick) for k in range(2)]
    for z in wall:
        Z.state[z], Z.tb[z] = Z_PRESS, b
    road = [Z.spawn(bx + 30 + 5 * k, by, -1, 0, -1, s.tick) for k in range(street)]
    s.b_pressure[b] = len(wall)
    s._recount_zombies()
    return i, b, wall, road


def test_window_fire_comes_in_volleys_and_reaches_the_street():
    s = small_sim(extra=["window.every_ticks=3", "window.street_m=60", "window.rounds=20", "arms.nerves.enabled=true"])
    i, b, wall, road = _window_siege(s)
    ammo0 = int(s.H.ammo[i])
    s.actions._shoot_from_building(i, b)
    fired = ammo0 - int(s.H.ammo[i])
    assert 0 < fired <= s.arms.gun(2).mag                 # never more than a magazine
    assert s.counters["rounds_window"] == fired and s.counters["rounds_fired"] == fired
    s.tick += 1
    s.actions._shoot_from_building(i, b)
    assert ammo0 - int(s.H.ammo[i]) == fired              # still reloading
    assert s.actions._street_dead(i, b, 60.0)[0][0] == road[0]   # the street: nearest first, not the ones at the walls
    assert all(z not in [zz for zz, _ in s.actions._street_dead(i, b, 60.0)] for z in wall)


def test_window_settings_at_their_old_values_fire_every_tick_at_the_walls_only():
    s = small_sim(extra=["window.every_ticks=1", "window.street_m=0", "window.per_floor=0"])
    i, b, wall, road = _window_siege(s)
    a0 = int(s.H.ammo[i])
    s.actions._shoot_from_building(i, b)
    a1 = int(s.H.ammo[i])
    s.tick += 1
    if all(s.Z.alive[z] for z in wall):
        s.actions._shoot_from_building(i, b)
        assert int(s.H.ammo[i]) < a1                      # again, the very next tick
    assert a0 > a1


def _sneak(s, stealth: float, careful: bool, seed: int):
    """One person on a street with one of the undead 18 m off that hasn't seen them: is it still there after?"""
    from zombiesim import combat
    H, Z = s.H, s.Z
    s.rng = np.random.default_rng(seed)
    p = int(np.flatnonzero(~H.dependent & (H.age >= 25) & (H.age <= 50))[0])
    x, y = s.world.width * 0.5, s.world.height * 0.5
    H.alive[p], H.mode[p], H.b[p], H.x[p], H.y[p] = True, M_WALK, -1, x, y
    H.aware[p], H.knows_sound_rule[p], H.action[p] = True, careful, A_SEEK_SAFE
    H.fear[p], H.injury[p], H.food[p], H.water[p] = 2.0, 0.0, 0.0, 0.0
    s.stealth.base[p] = stealth
    z = Z.spawn(x + 18, y, -1, 0, -1, s.tick)
    zs, d, missed = combat._unseen(s, [p], np.array([z]), np.array([18.0]), 30.0)
    Z.alive[z] = False
    return missed


def test_the_careful_and_stealthy_slip_past_the_undead_and_the_careless_do_not():
    s = small_sim()
    assert s.stealth.on
    sneaky = sum(_sneak(s, 10.0, True, k) for k in range(60))
    clumsy = sum(_sneak(s, 1.0, True, k) for k in range(60))
    careless = sum(_sneak(s, 10.0, False, k) for k in range(60))
    assert sneaky > 40 and clumsy < sneaky / 2 and careless == 0


def test_wounds_fear_a_load_and_company_make_someone_easier_to_notice():
    s = small_sim()
    H = s.H
    p = int(np.flatnonzero(~H.dependent & (H.age >= 25) & (H.age <= 50))[0])
    H.mode[p], H.aware[p], H.knows_sound_rule[p], H.action[p] = M_WALK, True, True, A_SEEK_SAFE
    H.fear[p], H.injury[p], H.food[p], H.water[p] = 2.0, 0.0, 0.0, 0.0
    m0 = float(s.stealth.mult(np.array([p]))[0])
    H.injury[p] = 8.0
    m1 = float(s.stealth.mult(np.array([p]))[0])
    H.fear[p] = 9.5
    m2 = float(s.stealth.mult(np.array([p]))[0])
    m3 = float(s.stealth.mult(np.array([p]), company=np.array([3]))[0])
    assert m0 < m1 < m2 < m3
    s.stealth.trips[p] = 5
    H.injury[p], H.fear[p] = 0.0, 2.0
    assert float(s.stealth.mult(np.array([p]))[0]) < m0
    off = small_sim(extra=["stealth.enabled=false"])
    assert not off.stealth.on and not off.scout.on


def test_a_scout_goes_looking_for_family_and_brings_them_home():
    from zombiesim.constants import RESIDENTIAL
    s = small_sim()
    H, Z = s.H, s.Z
    Z.alive[:] = False
    H.infected[:] = False
    s.alert_tick = 0
    wb = s.world.b
    homes = np.flatnonzero(np.isin(wb["type"], RESIDENTIAL))
    a = int(homes[0])
    d = np.hypot(wb["x"][homes] - wb["x"][a], wb["y"][homes] - wb["y"][a])
    b = int(homes[np.argmin(np.where(d > 300, d, np.inf))])
    hh = int(np.flatnonzero(np.bincount(H.hh[H.hh >= 0]) >= 2)[0])
    p, q = [int(i) for i in np.flatnonzero(H.hh == hh)[:2]]
    for i, bb in ((p, a), (q, b)):
        H.alive[i], H.mode[i], H.b[i], H.floor[i] = True, M_INSIDE, bb, 0
        H.x[i], H.y[i] = wb["x"][bb], wb["y"][bb]
        H.aware[i], H.moving[i], H.action[i], H.age[i], H.dependent[i], H.injury[i] = True, False, A_STAY, 35, False, 0.0
    seen = []
    ev0 = s.log.ev
    s.log.ev = lambda k, **kw: (seen.append(dict(kw, k=k)) if k in ("errand", "errand_end") else None, ev0(k, **kw))
    s.scout._send(p, "family", a, b, [p], q, 10.0)
    assert s.stealth.scouting[p] and s.intents.on_errand(p)
    for _ in range(2 * s.ticks_per_day):
        s.step()
        if not s.intents.on_errand(p):
            break
    end = [e for e in seen if e["k"] == "errand_end" and e["a"] == p]
    assert end and end[0]["what"] == "scout" and end[0]["why"] == "family"
    assert end[0]["outcome"] in ("back", "chased") and end[0]["found"] == "alive" and end[0]["about"] == q
    assert not s.stealth.scouting[p] and s.stealth.trips[p] == 1


def _evade(s, seed: int, n: int = 1, cond: float = 0.4, runner: bool = False, injury: float = 0.0,
           careful: bool = True, fitness: float = 7.0, age_days: float = 10.0) -> bool:
    """One fit person on a street with n of the undead (half rotted unless cond says) 20 m off: do they walk away?"""
    H, Z = s.H, s.Z
    s.rng = np.random.default_rng(seed)
    p = int(np.flatnonzero(~H.dependent & (H.age >= 25) & (H.age <= 50))[0])
    x, y = s.world.width * 0.5, s.world.height * 0.5
    H.alive[p], H.mode[p], H.b[p], H.x[p], H.y[p] = True, M_WALK, -1, x, y
    H.aware[p], H.knows_sound_rule[p], H.action[p] = True, careful, A_SEEK_SAFE
    H.fear[p], H.injury[p], H.food[p], H.water[p], H.fitness[p] = 2.0, injury, 0.0, 0.0, fitness
    zs = []
    for k in range(n):
        z = Z.spawn(x + 20, y + 3 * k, -1, 0, -1, s.tick - int(age_days * 288))
        Z.cond[z], Z.kind[z] = cond, 4 if runner else 0
        zs.append(z)
    zs = np.array(zs)
    ok = s.stealth.break_away([p], zs)
    Z.alive[zs] = False
    return ok


def test_a_couple_split_between_groups_comes_back_together():
    s = small_sim()
    H, soc, mood = s.H, s.social, s.mood
    adults = np.flatnonzero(~H.dependent & (H.age >= 25) & (H.age <= 40))
    i, j, x, y = (int(v) for v in adults[:4])
    s.move_inside(i, 0)
    s.move_inside(x, 0)
    s.move_inside(j, 1)
    s.move_inside(y, 1)
    g1 = soc.new_group("band", i, [x], base_b=0)
    s.tick += 1
    g2 = soc.new_group("band", y, [j], base_b=1)     # j joined y's group last
    mood.partner[i], mood.partner[j] = j, i
    mood.together()
    assert H.group[j] == g1.gid and H.group[i] == g1.gid    # j goes to i, who leads


def test_the_same_chore_over_and_over_is_one_line():
    from zombiesim.miner import fold_repeats
    items = []
    for d in range(10):
        items.append({"t": d * 288, "k": "errand", "text": "Ann goes out for water.",
                      "e": {"k": "errand", "what": "water", "bld": 5, "a": 1}})
        items.append({"t": d * 288 + 5, "k": "treated", "text": "Ann treats Bo's wounds.",
                      "e": {"k": "treated", "a": 1, "b": 10 + d % 3, "bld": 5}})
    items.append({"t": 3000, "k": "bitten", "text": "Ann is bitten.", "e": {"k": "bitten", "a": 1}})
    out = fold_repeats(items)
    assert [o["text"] for o in out] == [
        "Ann goes out for water (and 9 more like it, through day 9).",
        "Ann treats Bo's wounds, the first of 10 treatments for 3 people through day 9.",
        "Ann is bitten."]


def test_grief_waits_until_word_reaches_them():
    from zombiesim.constants import D_KILLED
    s = small_sim()
    H = s.H
    assert s.news.on
    adults = np.flatnonzero(~H.dependent & (H.age >= 25) & (H.age <= 60))
    p, q, k = (int(x) for x in adults[:3])
    for x in (p, q, k):
        H.aware[x] = True
    s.social.bonds.setdefault(p, set()).add(q)
    s.social.bonds.setdefault(q, set()).add(p)
    b1, b2 = 0, 1
    s.move_inside(p, b1)
    s.move_inside(k, b1)                      # k sees it happen
    s.move_inside(q, b2)                      # q is across town
    s.kill(p, D_KILLED)
    assert q in s.news.pending and p in s.news.pending[q]
    assert k in s.news.knows[p]
    fear0 = float(H.fear[q])
    s.tick = (s.tick // 6 + 1) * 6
    s.news.step()
    assert q in s.news.pending                # nobody has told them
    s.move_inside(k, b2)                      # k comes over with the news
    s.tick += 6
    s.news.step()
    assert q not in s.news.pending and q in s.news.knows[p]
    assert float(H.fear[q]) > fear0


def test_the_fit_walk_away_from_one_or_two_slow_undead_but_not_a_runner_a_crowd_or_hurt():
    s = small_sim()
    one = sum(_evade(s, k) for k in range(60))
    two = sum(_evade(s, k, n=2) for k in range(60))
    assert 25 < one < 58 and 0 < two < one
    assert sum(_evade(s, k, n=3) for k in range(30)) == 0           # three of them: no
    assert sum(_evade(s, k, runner=True) for k in range(30)) == 0   # one that runs: no
    # the unfit can't outwalk even a rotting one, nor anyone a whole one
    assert sum(_evade(s, k, fitness=2.0) for k in range(30)) == 0
    s.Z.fresh_cfg = (0.35, 288.0)
    assert sum(_evade(s, k, cond=1.0, fitness=4.0, age_days=0.0) for k in range(30)) == 0
    s.Z.fresh_cfg = (0.0, 1.0)
    assert sum(_evade(s, k, injury=6.0) for k in range(30)) == 0    # too hurt
    assert sum(_evade(s, k, careful=False) for k in range(30)) == 0  # doesn't know to


def test_nobody_sneaks_through_a_crowd_or_out_of_a_surrounded_house():
    from zombiesim import combat
    s = small_sim()
    H, Z, st = s.H, s.Z, s.stealth
    p = int(np.flatnonzero(~H.dependent & (H.age >= 25) & (H.age <= 50))[0])
    x, y = s.world.width * 0.5, s.world.height * 0.5
    H.alive[p], H.mode[p], H.b[p], H.x[p], H.y[p] = True, M_WALK, -1, x, y
    H.aware[p], H.knows_sound_rule[p], H.action[p], H.fear[p], H.injury[p] = True, True, A_SEEK_SAFE, 2.0, 0.0
    st.base[p] = 10.0
    # a crowd of six at 18-25 m: some of them see the stealthiest
    zs = np.array([Z.spawn(x + 18 + k, y, -1, 0, -1, s.tick) for k in range(6)])
    for k in range(30):
        s.rng = np.random.default_rng(k)
        _, _, missed = combat._unseen(s, [p], zs, np.hypot(Z.x[zs] - x, Z.y[zs] - y), 30.0)
        assert missed == 0
    Z.alive[zs] = False
    # surrounded: five at the walls, and the door opens into them; one at the walls, and they may slip out
    five = np.arange(5)
    assert all(len(st.at_the_door(p, five, 2, False)) == 2 for _ in range(30))
    got_out = sum(len(st.at_the_door(p, np.arange(1), 1, False)) == 0 for _ in range(60))
    assert 5 < got_out < 60
    H.knows_sound_rule[p] = False
    assert all(len(st.at_the_door(p, np.arange(1), 1, False)) == 1 for _ in range(30))


def test_a_walker_does_not_pass_through_a_horde_between_ticks():
    s = small_sim()
    H, st, f = s.H, s.stealth, s.sound
    p = int(np.flatnonzero(~H.dependent & (H.age >= 25) & (H.age <= 50))[0])
    x0, y0 = s.world.width * 0.3, s.world.height * 0.5
    H.alive[p], H.mode[p], H.action[p] = True, M_WALK, A_SEEK_SAFE
    H.x[p], H.y[p] = x0 + 400.0, y0                    # where they got to this tick
    s.z_cnt1 = np.zeros_like(s.z_cnt1)
    s.z_cnt1[f.cells(x0 + 200.0, y0)] = 40             # a horde halfway along
    st.stop_at_hordes(np.array([p]), np.array([x0]), np.array([y0]))
    assert f.cells(float(H.x[p]), float(H.y[p])) == f.cells(x0 + 200.0, y0)
    # running for their life, they are not held
    H.x[p], H.action[p] = x0 + 400.0, A_FLEE
    st.stop_at_hordes(np.array([p]), np.array([x0]), np.array([y0]))
    assert float(H.x[p]) == x0 + 400.0


def test_a_blade_finds_the_skull_only_in_practised_hands():
    from zombiesim.body import Arms
    A = Arms(load_config(None, ["arms.aim_melee=[0.0,0.04]", "arms.aim_melee_pow=2.0"]))
    w = A.melee(1)
    novice, average, expert = (A.aim(w, s, 1.0) for s in (2, 5, 9))
    assert novice < 0.03 and 0.08 < average < 0.12 and expert > 0.3
    old = Arms(load_config(None, ["arms.aim_melee=[0.10,0.05]", "arms.aim_melee_pow=1.0"]))
    assert abs(old.aim(old.melee(1), 5, 1.0) - 0.35) < 1e-9
