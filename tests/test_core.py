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


def _brute(s, x, y):
    from zombiesim.specials import BRUTE
    H, Z = s.H, s.Z
    p = int(np.flatnonzero(~H.dependent & (H.age >= 25) & (H.age <= 50) & (H.fitness >= 5))[-1])
    z = Z.spawn(x + 5, y + 5, -1, 0, p, s.tick)
    s.specials.on_rise(z, p)
    assert Z.kind[z] == BRUTE and Z.hp[z] == 6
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
    s.social._plan_raid(g, members, food_days=40.0)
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
