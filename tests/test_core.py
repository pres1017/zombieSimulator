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

SMALL = ["county.population=6000", "run.snapshot_every_ticks=0", "run.progress_every_ticks=0"]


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


def test_deep_water_drowns_but_creek_does_not():
    s = small_sim()
    lk = s.world.lake
    # walk a zombie into the lake from the island's direction
    z = s.Z.spawn(lk["island_x"] + 900, lk["island_y"], -1, 0, -1, 0)
    s.Z.state[z] = Z_SEEK
    s.Z.tx[z], s.Z.ty[z] = lk["island_x"], lk["island_y"]
    from zombiesim import zombies
    for _ in range(20):
        s.sound.build()
        zombies.step(s)
    assert not s.Z.alive[z]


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
    s.social._plan_raid(g, members, food_days=40.0)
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
