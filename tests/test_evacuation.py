"""County boundaries, consequences, checkpoints and replay accounting."""
from collections import deque
import gzip
import json

from zombiesim import checkpoint
from zombiesim.config import load_config
from zombiesim.constants import M_ESCAPED, M_WALK
from zombiesim.sim import Sim


def scenario(out=None, *options):
    cfg = load_config("configs/navarro_east.yaml", [
        "run.outbreak=false", "run.snapshot_every_ticks=0", "run.live_every_ticks=0",
        "outside.presence=0", "evacuation.incident_chance=1", "evacuation.return_chance=1",
        "evacuation.screen_chance=1", "evacuation.companion_chance=1", *options])
    return Sim(cfg, out_dir=out, verbose=False)


def infect(s, p, due):
    s.H.aware[p] = True
    s.H.infected[p] = True
    s.H.turn_tick[p] = due


def check_totals(s):
    c = s.census()
    assert s.living_count() + c["infected"] + c["dead"] + c["escaped"] == s.H.n
    assert c["escaped"] == c["escaped_healthy"] + c["escaped_infected"] + c["turned_outside"]
    assert c["escaped"] + c["returned"] == s.counters["escaped"]


def test_crossing_keeps_the_clock_and_never_spawns_locally(tmp_path):
    from zombiesim.director import Director
    from zombiesim.viewer.server import Run
    s = scenario(tmp_path)
    infect(s, 2, 3)
    s.escape(2, "West")
    s.escape(2, "West")
    assert s.census()["infected"] == 0 and s.census()["escaped_infected"] == 1
    check_totals(s)
    for _ in range(3):
        s.step()
    assert s.H.alive[2]
    s.step()
    assert not s.H.alive[2] and s.H.mode[2] == M_ESCAPED and s.H.death_tick[2] == 3
    assert s.census()["dead"] == s.Z.n == s.counters["turned"] == 0
    assert s.census()["turned_outside"] == 1
    check_totals(s)
    s.finish(0)
    with gzip.open(tmp_path / "events.jsonl.gz") as f:
        ev = [e for e in map(json.loads, f) if e.get("a") == 2]
    assert [e["k"] for e in ev] == ["escaped", "turned_outside"]
    assert "z" not in ev[-1] and "x" not in ev[-1]
    run = Run(tmp_path, follow=False)
    history = run.meta_json()["outside"]
    assert history == [(0, 0, 1, 0), (3, 0, 0, 1)]
    assert run.meta_json()["outside"] == history  # polling must not duplicate events
    person = run.person(2)
    assert person["zombie"] is None and person["life"]["outside_fate"] == "turned outside"
    assert person["timeline"][-1]["k"] == "turned_outside"
    d = Director(tmp_path)
    assert "turned outside" in d.markdown(d.tell(2))


def test_only_the_actual_travelling_party_is_exposed():
    s = scenario(None, "evacuation.incident_chance=0")
    infect(s, 1, 5)
    s.actions.tow[2] = 1
    s.reach_county_line(1, 0)
    s.reach_county_line(3, 0)
    s.tick = 5
    s.evacuation.step()
    assert s.H.infected[2] and not s.H.infected[3]
    assert s.H.turn_tick[2] > s.tick
    s.tick = int(s.H.turn_tick[2])
    s.evacuation.step()
    assert s.census()["turned_outside"] == 2
    assert s.Z.n == 0 and not s.evacuation.queue
    check_totals(s)


def test_outside_report_closes_one_route_and_displaces_a_real_party(tmp_path):
    s = scenario(tmp_path / "parent")
    H = s.H
    H.age[3], H.dependent[3], H.dependent[4] = 40, False, True
    infect(s, 1, 60)
    for p in (1, 2):
        s.escape(p, "West", (1, 2))
    for p in (3, 4):
        s.escape(p, "West", (3, 4))
    s.tick = 60
    s.evacuation.step()
    assert not H.infected[2] and not s.evacuation.closed
    saved = checkpoint.save(s, tmp_path / "branch.pkl.gz")
    _, copy = checkpoint.load(saved)
    assert copy.evacuation.queue == s.evacuation.queue and copy.evacuation.sim is copy
    s.tick += s.evacuation.ticks(6)
    s.evacuation.step()
    assert s.evacuation.blocked("West", [5]) and not s.evacuation.blocked("East", [5])
    infect(s, 6, s.tick + 50)
    assert s.evacuation.blocked("East", [5, 6]) and s.evacuation.blocked("East", [5, 6])
    assert s.log.counts["screened"] == 1
    s.util._outside()
    assert s.util.stress > 0
    s.tick += s.evacuation.ticks(4)
    s.evacuation.step()
    assert H.mode[3] == H.mode[4] == M_WALK and s.actions.tow[4] == 3
    assert H.mode[2] == M_ESCAPED and s.census()["returned"] == 2
    assert not s.evacuation.ready(3)
    assert not s.evacuation.blocked("East", [3])
    s.tick = s.evacuation.screen_until
    assert not s.evacuation.blocked("West", [6])
    s.tick += s.ticks_per_day
    assert s.evacuation.ready(3)
    s.escape(3, "East")
    s.escape(4, "East")
    check_totals(s)
    s.log.close()


def test_refuge_names_only_an_active_turn_inside(tmp_path):
    s = scenario(tmp_path, "refuge.min_people=1", "refuge.fall_z=1")
    s.alert_tick = 0
    s.tick = 2 * s.ticks_per_day
    s.refuge.tick()
    b = next(iter(s.refuge.places))
    for p in (31, 32):
        s.refuge.on_turned(p, b)
        z = s.Z.spawn(float(s.world.b["x"][b]), float(s.world.b["y"][b]), b, 0, p, s.tick)
        s.Z.alive[z] = (p == 32)
    s._recount_zombies()
    s.tick += 2
    s.refuge.tick()
    s.log.close()
    with gzip.open(tmp_path / "events.jsonl.gz") as f:
        fall = next(e for e in map(json.loads, f) if e["k"] == "refuge_fell")
    assert fall["a"] == 32


def test_optional_consequences_do_not_disable_outside_timers():
    s = scenario(None, "evacuation.consequences=false")
    infect(s, 1, 1)
    for p in (1, 2):
        s.escape(p, "West", (1, 2))
    s.tick = 1
    s.evacuation.step()
    assert s.census()["turned_outside"] == 1
    assert not s.H.infected[2] and not s.evacuation.queue
    assert s.census()["outside_incidents"] == 0
    check_totals(s)


def test_vehicle_crossing_keeps_the_party_together():
    s = scenario()
    t = s.traffic
    node = next(iter(t.exit_nodes))
    edge = next(i for i, v in enumerate(s.world.e_v) if v == node)
    t.q[edge] = deque([0])
    t.V.occ[0] = [12, 13]
    infect(s, 12, 1)
    t._exit(0, edge)
    s.tick = 1
    s.evacuation.step()
    assert s.census()["escaped_infected"] == 1 and s.H.infected[13]
    assert s.Z.n == 0 and s.census()["turned_outside"] == 1
    check_totals(s)
