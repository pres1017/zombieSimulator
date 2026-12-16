"""Story task 12: mending a broken-into building (restore.py, opt-in). Success, failure and the reasons
nobody can start; with it off nothing changes."""
from __future__ import annotations

import gzip
import hashlib
from types import SimpleNamespace

from test_core import small_sim


def _house(s, hands=3, skill=7.0, food=100.0):
    """A breached house with `hands` grown-ups inside, the first with mechanic `skill`; midday, nothing at the walls."""
    H = s.H
    b = next(int(b) for b in s.world.residences if not s.people_in(int(b)))   # an empty house
    ppl = list(range(300, 300 + hands))
    for p in ppl:
        H.alive[p] = True
        s.move_inside(p, b, 0)
        H.age[p] = 35
        H.injury[p] = 0.0
        H.mechanic[p] = 2.0
    H.mechanic[ppl[0]] = skill
    s.world.b["food"][b] = food
    s.b_breached[b] = True
    s.z_in_b[b] = 0
    s.b_pressure[b] = 0
    s.tick = 16 * 12 + 5                  # day 0, 12:00
    s._recount_occupancy()
    return b, ppl


def _events(s, k):
    return s.log.counts.get(k, 0)


def test_a_handy_crew_mends_the_door_and_the_house_is_whole_again():
    s = small_sim(extra=["restore.on=true", "restore.p_base=1.0"])
    b, ppl = _house(s)
    s.restore.hourly()
    assert s.restore.jobs[b]["lead"] == ppl[0] and sorted(s.restore.jobs[b]["crew"]) == ppl
    hp0 = float(s.b_hp[b])
    for h in range(1, 5):
        s.tick += 12
        s.restore.hourly()
    assert not s.b_breached[b] and b not in s.restore.jobs
    assert float(s.b_hp[b]) >= max(hp0, 0.7 * float(s.world.b["hp"][b])) - 1e-3
    assert _events(s, "restored") == 1 and s.restore.summary() == {"restored": 1, "failed": 0}


def test_the_undead_coming_stops_the_work_and_it_waits_a_day():
    s = small_sim(extra=["restore.on=true"])
    b, _ = _house(s)
    s.restore.hourly()
    s.tick += 12
    s.z_in_b[b] = 1
    s.restore.hourly()
    assert s.b_breached[b] and b not in s.restore.jobs and _events(s, "restore_failed") == 1
    s.z_in_b[b] = 0
    s.tick += 12
    s.restore.hourly()
    assert b not in s.restore.jobs                       # not again until the cooldown is over
    s.tick += 288
    s.restore.hourly()
    assert b in s.restore.jobs


def test_work_that_does_not_hold_leaves_it_broken():
    s = small_sim(extra=["restore.on=true"])
    b, _ = _house(s)
    s.restore.rng = SimpleNamespace(random=lambda: 0.999)   # the try fails
    s.restore.hourly()
    for h in range(4):
        s.tick += 12
        s.restore.hourly()
    assert s.b_breached[b] and _events(s, "restore_failed") == 1 and _events(s, "restored") == 0


def test_who_cannot_start():
    s = small_sim(extra=["restore.on=true"])
    b, ppl = _house(s, skill=2.0)
    assert s.restore.crew(b)[2] == "nobody handy enough"
    s.H.mechanic[ppl[0]] = 7.0
    s.world.b["food"][b] = 0.0
    assert s.restore.crew(b)[2] == "not enough food to stay and work"
    s.world.b["food"][b] = 100.0
    s.b_pressure[b] = 3
    assert s.restore.crew(b)[2] == "the undead are there"
    s.b_pressure[b] = 0
    for p in ppl[1:]:
        s.H.age[p] = 10                                  # children don't hang doors
    assert s.restore.crew(b)[2] == "not enough hands"
    s.b_breached[b] = False
    assert s.restore.crew(b)[2] == "not broken into"
    s.tick = 4 * 12                                      # night: nobody starts
    s.b_breached[b] = True
    for p in ppl[1:]:
        s.H.age[p] = 35
    s.restore.hourly()
    assert not s.restore.jobs


def test_off_by_default_and_on_with_nothing_to_mend_changes_nothing(tmp_path):
    digests = []
    for k, extra in enumerate(([], ["restore.on=true"])):
        s = small_sim(tmp_path / f"r{k}", ["run.days=1", *extra])
        assert s.restore.on == bool(extra)
        for _ in range(160):
            s.step()
        s.log.close()
        with gzip.open(tmp_path / f"r{k}" / "events.jsonl.gz", "rb") as f:
            digests.append(hashlib.sha256(f.read()).hexdigest())
    assert digests[0] == digests[1]


def test_a_checkpoint_from_before_it_steps_on():
    s = small_sim()
    del s.restore
    for _ in range(3):
        s.step()
