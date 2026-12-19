"""Phase 3 C4b: the refuges in Rust (`zsim step --through refuge`): what is so at each refuge, and
what each resident has heard of it.

Expectations are defined here, not by comparison with Python (docs/rust-migration-priorities.md).
Starts are the small county at 10:00 with the broadcast naming refuges as soon as the alert is out
(refuge.announce_hours=0), closing them after 3 hours and counting the toll an hour after a fall,
so that the life of a refuge fits in a short run. Later stages (movement) are not ported: people
arrive, leave and die here by patching the state (tools/phase3/c1_python.py --patch).

Needs the zsim binary (cargo build --release in rust/); skips without it unless ZSIM_REQUIRED=1.
"""
from __future__ import annotations

import json
import sys
from pathlib import Path

import numpy as np
import pytest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools" / "phase3"))
sys.path.insert(0, str(ROOT / "tests"))
import c3_scenarios as c3  # noqa: E402
from test_phase3_c4a import (HOW, NO_CHANNEL, alone, far_alone, go, guardian_pair, housemates, kin_of,  # noqa: E402
                             load, patch, place, same, zsim)  # noqa: F401  (zsim: the fixture)

OPEN, CLOSED, FELL = 1, 2, 3
SET = ["run.start_hour=10", "refuge.announce_hours=0", "refuge.close_hours=3", "refuge.toll_hours=1"]
# the official channels off; the phones too unless a scenario turns them on
QUIET = {**NO_CHANNEL, "sim.alert_tick": 0}
PHONES = {"sim.util.grid_down_tick": None}


def start_with(zsim, tmp_path_factory, *more):
    p = tmp_path_factory.mktemp("c4b") / "start.zsfx"
    args = [a for s in SET + list(more) for a in ("--set", s)]
    go(zsim, "start", "--config", "configs/small.yaml", *args, "-o", p)
    return p


@pytest.fixture(scope="module")
def start(zsim, tmp_path_factory):
    return start_with(zsim, tmp_path_factory)


@pytest.fixture(scope="module")
def chatty(zsim, tmp_path_factory):
    """Everyone who can pass news on does, every update (talk and phone certain)."""
    return start_with(zsim, tmp_path_factory, "refuge.talk_p=1", "refuge.phone_p=1")


@pytest.fixture(scope="module")
def closing(zsim, tmp_path_factory):
    """Every set that works hears the broadcast each update; the refuges close after 30 minutes."""
    return start_with(zsim, tmp_path_factory, "refuge.broadcast_p=1", "refuge.close_hours=0.5")


@pytest.fixture(scope="module")
def radio(zsim, tmp_path_factory):
    """Every set that works hears the broadcast each update."""
    return start_with(zsim, tmp_path_factory, "refuge.broadcast_p=1")


@pytest.fixture(scope="module")
def loud(zsim, tmp_path_factory):
    """The same, with the broadcast heard more often (a busy news day)."""
    return start_with(zsim, tmp_path_factory, "refuge.broadcast_p=0.5")


def step(zsim, src, ticks, out, *extra) -> dict:
    return json.loads(go(zsim, "step", src, "--ticks", ticks, "--through", "refuge", "--quiet", "-o", out, *extra))


def news(s) -> dict:
    """(person, refuge) -> report."""
    n = getattr(s.refuge, "news", None)
    if n is None:
        return {}
    p, b, st, asof, t, how, frm = n
    return {(int(p[k]), int(b[k])): dict(status=int(st[k]), as_of=int(asof[k]), tick=int(t[k]), how=int(how[k]),
                                         frm=int(frm[k])) for k in range(len(p))}


def invariants(s) -> None:
    """Every report is about a named refuge, says something a source could have said, and has a
    source: the broadcast (open, nobody), being there (nobody), or a person who has a report of the
    same place at least as recent. Python's `heard` flag is set exactly for those with a report."""
    rep = news(s)
    places = set(int(b) for b in s.refuge.places)
    have = {}
    for (p, b), r in rep.items():
        have.setdefault(p, set()).add(b)
    for (p, b), r in rep.items():
        assert b in places, (p, b)
        assert r["status"] in (OPEN, CLOSED, FELL) and r["as_of"] <= r["tick"] < s.tick
        if r["how"] in (HOW["alert"], HOW["saw"]):
            assert r["frm"] == -1 and r["as_of"] == r["tick"]
            if r["how"] == HOW["alert"]:
                assert r["status"] == OPEN
        else:
            assert r["how"] in (HOW["told"], HOW["phone"]) and r["frm"] >= 0, r
            src = rep.get((r["frm"], b))
            assert src is not None and src["as_of"] >= r["as_of"], (p, b, r, src)
    heard = np.zeros(s.H.n, bool)
    heard[list(have)] = True
    assert (heard == s.refuge.heard).all()


def named(zsim, src, out) -> tuple:
    """One tick: the refuges are named at tick 0."""
    step(zsim, src, 1, out)
    s = load(out)
    assert s.refuge.named
    return s, [int(b) for b in s.refuge.places]


# ------------------------------------------------------------------ naming

def test_disabled_refuges_do_nothing(zsim, tmp_path_factory, tmp_path):
    st = start_with(zsim, tmp_path_factory, "refuge.enabled=false")
    out = step(zsim, patch(st, tmp_path / "in.zsfx", {"sim.alert_tick": 0}), 6, tmp_path / "o.zsfx")
    s = load(tmp_path / "o.zsfx")
    assert not s.refuge.named and not s.refuge.places and not s.refuge.heard.any() and news(s) == {}
    assert not any('"refuge_' in e for e in out["events"]) and "refuge_naming" not in out


def test_no_eligible_site(zsim, start, tmp_path):
    """Every hospital, clinic, school and church broken into: the broadcast names nothing, and
    nobody hears of anywhere."""
    s0 = load(start)
    t = s0.world.b["type"]
    bad = [int(b) for b in np.flatnonzero(np.isin(t, (8, 9, 10, 11)))]
    inp = patch(start, tmp_path / "in.zsfx", {"sim.alert_tick": 0, f"sim.b_breached@{bad}": True})
    out = step(zsim, inp, 8, tmp_path / "o.zsfx")
    s = load(tmp_path / "o.zsfx")
    assert s.refuge.named and not s.refuge.places and news(s) == {}
    assert out["refuge_naming"]["candidates"] == 0


def test_naming_counts_the_dead_inside_now(zsim, start, tmp_path):
    """The building that would be the hospital has one of the dead inside at tick 0 (not yet in any
    recount): it is passed over."""
    s0, first = named(zsim, patch(start, tmp_path / "a.zsfx", {"sim.alert_tick": 0}), tmp_path / "a1.zsfx")
    hosp = next(int(b) for b, p in s0.refuge.places.items() if p["kind"] == "hospital")
    x, y = c3.bxy(s0, hosp)
    inp = patch(start, tmp_path / "b.zsfx", {"sim.alert_tick": 0,
                                             **c3.zpatch([{"x": [x], "y": [y], "state": c3.Z_INSIDE, "b": hosp}])})
    s1, again = named(zsim, inp, tmp_path / "b1.zsfx")
    assert hosp in first and hosp not in again


# ------------------------------------------------------------------ how news travels

def witness(zsim, start, tmp_path, extra=None):
    """The refuges named at tick 0 with no channel and no phones; returns the state after tick 0 and
    the shelters."""
    s, places = named(zsim, patch(start, tmp_path / "in.zsfx", {**QUIET, **(extra or {})}), tmp_path / "t1.zsfx")
    assert len(places) >= 2
    return s, places


def test_news_of_one_place_is_only_that_place(zsim, start, tmp_path):
    """No broadcast, no phones. A has been at refuge X and B at refuge Y (each saw it open); then
    each goes to stand on the floor of someone who knows nothing: C with A, D with B. C learns of X
    from A, and nothing of Y; D learns of Y from B, and nothing of X. What C has of X is what A
    saw, when A saw it (as_of), not how X is now."""
    s, (x_b, y_b, *_) = witness(zsim, start, tmp_path)
    c, d = alone(s), far_alone(s, alone(s))[0]
    H = s.H
    a_, b_ = (int(i) for i in np.flatnonzero(H.alive & ~H.dependent & (H.b >= 0) & ~np.isin(H.b, [x_b, y_b, H.b[c], H.b[d]]))[:2])
    vals = {**place(s, a_, x_b), **place(s, b_, y_b), f"sim.H.aware@[{a_}, {b_}, {c}, {d}]": True,
            f"sim.H.aware_tick@[{a_}, {b_}, {c}, {d}]": 0}
    step(zsim, patch(tmp_path / "t1.zsfx", tmp_path / "there.zsfx", vals), 2, tmp_path / "t2.zsfx")
    s2 = load(tmp_path / "t2.zsfx")
    assert news(s2)[(a_, x_b)]["how"] == HOW["saw"] and (a_, y_b) not in news(s2)
    cb, db = int(H.b[c]), int(H.b[d])
    moved = {**place(s2, a_, cb, int(s2.H.floor[c])), **place(s2, b_, db, int(s2.H.floor[d]))}
    out = step(zsim, patch(tmp_path / "t2.zsfx", tmp_path / "moved.zsfx", moved), 30, tmp_path / "t26.zsfx")
    s3 = load(tmp_path / "t26.zsfx")
    invariants(s3)
    n = news(s3)
    assert n[(c, x_b)]["frm"] == a_ and n[(c, x_b)]["how"] == HOW["told"] and (c, y_b) not in n
    assert n[(d, y_b)]["frm"] == b_ and (d, x_b) not in n
    assert n[(c, x_b)]["as_of"] == n[(a_, x_b)]["as_of"] < n[(c, x_b)]["tick"]
    assert not any(v["how"] in (HOW["alert"], HOW["phone"]) for v in n.values())
    assert out["deferred_work"] == {}


def test_the_broadcast_needs_a_working_set(zsim, start, tmp_path):
    """The same county with the power on and phones down: those with a set hear the broadcast name
    every place still on the air (as open); with the grid down and no radios nobody does."""
    on = step(zsim, patch(start, tmp_path / "on.zsfx", {"sim.alert_tick": 0, "sim.util.grid_down_tick": -100}), 12,
              tmp_path / "on-out.zsfx")
    s = load(tmp_path / "on-out.zsfx")
    invariants(s)
    by_alert = {k: v for k, v in news(s).items() if v["how"] == HOW["alert"]}
    assert by_alert and all(v["status"] == OPEN for v in by_alert.values())
    step(zsim, patch(start, tmp_path / "off.zsfx", QUIET), 12, tmp_path / "off-out.zsfx")
    off = load(tmp_path / "off-out.zsfx")
    invariants(off)
    assert not any(v["how"] in (HOW["alert"], HOW["phone"]) for v in news(off).values())
    assert on["stage_s"]["refuge"] >= 0


def test_kin_on_the_phone_not_housemates(zsim, chatty, tmp_path):
    """Phones up, no broadcast, every call made. A guardian who was at a refuge calls their ward across town; an
    unrelated housemate of someone who was there gets no call. With kinship unknown (a start
    without ties) the household stands in and the housemate is called."""
    start = chatty
    s0 = load(start)
    g, c = guardian_pair(s0)
    u, v = housemates(s0)
    for tag, extra in (("ties", {}), ("legacy", {"sim.ties": None})):
        t = tmp_path / tag
        t.mkdir()
        s, (x_b, *_) = witness(zsim, start, t, {**PHONES, **extra})
        p_c, p_v = far_alone(s, g, 2)
        vals = {**place(s, g, x_b), **place(s, u, x_b, 1), **place(s, c, int(s.H.b[p_c])), **place(s, v, int(s.H.b[p_v])),
                f"sim.H.aware@[{g}, {c}, {u}, {v}]": True, f"sim.H.aware_tick@[{g}, {c}, {u}, {v}]": 0}
        step(zsim, patch(t / "t1.zsfx", t / "go.zsfx", vals), 24, t / "out.zsfx")
        o = load(t / "out.zsfx")
        invariants(o)
        n = news(o)
        if tag == "ties":
            assert n[(c, x_b)]["how"] == HOW["phone"] and n[(c, x_b)]["frm"] in kin_of(o, c)
            assert (v, x_b) not in n
        else:
            assert n[(v, x_b)]["how"] == HOW["phone"] and n[(v, x_b)]["frm"] == u


# ------------------------------------------------------------------ what is so: closing, falling

def test_closure_and_stale_news(zsim, start, tmp_path):
    """A resident who saw refuge X open goes home before it closes (3 hours on). Those still there
    when it closes see it closed; the one who left still has it open, as of when they left; the
    broadcast stops naming it. Saved across the closure and resumed: the same."""
    s, (x_b, *_) = witness(zsim, start, tmp_path)
    H = s.H
    stay = [int(i) for i in np.flatnonzero(H.alive & (H.b == x_b) & (H.mode == 0))[:2]]
    a_ = alone(s)
    home = int(H.b[a_])
    step(zsim, patch(tmp_path / "t1.zsfx", tmp_path / "visit.zsfx", {**place(s, a_, x_b)}), 3, tmp_path / "t4.zsfx")
    s4 = load(tmp_path / "t4.zsfx")
    seen = news(s4)[(a_, x_b)]
    assert seen["status"] == OPEN and seen["how"] == HOW["saw"]
    back = patch(tmp_path / "t4.zsfx", tmp_path / "back.zsfx", {**place(s4, a_, home)})
    out = step(zsim, back, 40, tmp_path / "t44.zsfx")
    o = load(tmp_path / "t44.zsfx")
    invariants(o)
    assert any('"k":"refuge_closed"' in e and f'"bld":{x_b}' in e for e in out["events"])
    assert not o.refuge.places[x_b]["open"] and o.refuge.places[x_b]["fell"] == -1
    n = news(o)
    assert n[(a_, x_b)] == seen                                     # stale, kept with its source and time
    for q in stay:
        if o.H.b[q] == x_b:
            assert n[(q, x_b)]["status"] == CLOSED and n[(q, x_b)]["how"] == HOW["saw"]
    closed_at = next(json.loads(e)["t"] for e in out["events"] if '"k":"refuge_closed"' in e and f'"bld":{x_b}' in e)
    assert not any(v["how"] == HOW["alert"] and b == x_b and v["tick"] >= closed_at for (p, b), v in n.items())
    step(zsim, back, closed_at - 4, tmp_path / "a.zsfx")
    step(zsim, tmp_path / "a.zsfx", 44 - closed_at, tmp_path / "b.zsfx")
    assert same(tmp_path / "b.zsfx", tmp_path / "t44.zsfx")


def test_a_breach_on_the_update_tick_and_the_toll(zsim, start, tmp_path):
    """The dead break into refuge X: it falls on the first update with them inside, counted after
    this tick's entries; the cause is an overrun (the doors broke), those inside see it fell, and
    an hour later the toll counts who came and who is dead (two of them, by patch). Saved across the
    fall and resumed: the same."""
    s, (x_b, *_) = witness(zsim, start, tmp_path)
    x, y = c3.bxy(s, x_b)
    zx, zy = c3.around(x, y, 30, 12, 71)
    vals = {f"sim.b_hp@[{x_b}]": 0.01, f"sim.world.b.hold@[{x_b}]": 5.0, f"sim.b_noise_tick@[{x_b}]": 1,
            **c3.zpatch([{"x": zx, "y": zy, "state": c3.Z_PRESS, "tb": x_b}])}
    inp = patch(tmp_path / "t1.zsfx", tmp_path / "siege.zsfx", vals)
    step(zsim, inp, 1, tmp_path / "t2.zsfx")
    s2 = load(tmp_path / "t2.zsfx")
    assert s2.b_breached[x_b] and s2.refuge.places[x_b]["open"]
    entered = int(s2.b_hold_until[x_b])                            # the dead come in on this tick
    out = step(zsim, inp, 9, tmp_path / "t8.zsfx")
    fell = [json.loads(e) for e in out["events"] if '"k":"refuge_fell"' in e]
    assert fell and fell[0]["bld"] == x_b and fell[0]["how"] == "overrun"
    assert fell[0]["t"] == entered + (entered % 2)                  # the first update with them inside
    o = load(tmp_path / "t8.zsfx")
    invariants(o)
    there = [int(q) for q in fell[0]["occupants"]]
    n = news(o)
    assert there and all(n[(q, x_b)]["status"] == FELL for q in there if o.H.alive[q] and o.H.b[q] == x_b)
    dead = there[:2]
    later = patch(tmp_path / "t8.zsfx", tmp_path / "dead.zsfx", {f"sim.H.alive@{dead}": False})
    out2 = step(zsim, later, 14, tmp_path / "t22.zsfx")
    toll = [json.loads(e) for e in out2["events"] if '"k":"refuge_toll"' in e]
    assert toll and toll[0]["dead"] >= 2 and set(dead) <= set(toll[0]["lost"])
    step(zsim, inp, fell[0]["t"] - 1, tmp_path / "a.zsfx")                 # saved the tick before the fall
    step(zsim, tmp_path / "a.zsfx", 10 - fell[0]["t"], tmp_path / "b.zsfx")
    assert same(tmp_path / "b.zsfx", tmp_path / "t8.zsfx")


# ------------------------------------------------------------------ one household, two pictures

def test_one_household_two_pictures(zsim, loud, tmp_path):
    """Two people of one household (typed family): one at home with the TV on hears the broadcast;
    the other is out across town (no set, nobody to talk to) and the phones are down, so hears
    nothing. The traces show what each could know and why; traced or not, the run is the same."""
    start = loud
    s0 = load(start)
    g, c = guardian_pair(s0)
    far = far_alone(s0, g, 1)[0]
    vals = {"sim.alert_tick": 0, "sim.util.grid_down_tick": -100, "sim.H.radio": 0, "sim.world.b.dogs": 0,
            **place(s0, g, int(s0.H.home[g])), f"sim.H.b@[{c}]": -1, f"sim.H.mode@[{c}]": 1,
            f"sim.H.x@[{c}]": float(s0.H.x[far]) + 30.0, f"sim.H.y@[{c}]": float(s0.H.y[far]),
            f"sim.H.moving@[{c}]": False, f"sim.H.asleep@[{c}]": False,
            f"sim.H.aware@[{g}, {c}]": True, f"sim.H.aware_tick@[{g}, {c}]": 0}
    inp = patch(start, tmp_path / "in.zsfx", vals)
    tg = step(zsim, inp, 12, tmp_path / "g.zsfx", "--trace-resident", g)
    tc = step(zsim, inp, 12, tmp_path / "c.zsfx", "--trace-resident", c)
    plain = step(zsim, inp, 12, tmp_path / "p.zsfx")
    assert tg["sha256"] == tc["sha256"] == plain["sha256"]
    last_g, last_c = tg["resident_trace"][-1], tc["resident_trace"][-1]
    assert last_g["refuges"] and all(r["how"] == "alert" and r["status"] == "open" for r in last_g["refuges"])
    assert last_c["refuges"] == [] and not last_c["refuge_heard"]
    (tmp_path / "household.json").write_text(json.dumps({"a": g, "b": c, "a_trace": tg["resident_trace"],
                                                         "b_trace": tc["resident_trace"]}))


def test_two_runs_are_the_same(zsim, start, tmp_path):
    inp = patch(start, tmp_path / "in.zsfx", {"sim.alert_tick": 0})
    a = step(zsim, inp, 16, tmp_path / "a.zsfx")
    b = step(zsim, inp, 16, tmp_path / "b.zsfx")
    assert a["sha256"] == b["sha256"]
    invariants(load(tmp_path / "a.zsfx"))


# ------------------------------------------------------------------ C4b review (PR #17, 7859231409)

def awake_in(s, b, k=1, exclude=()):
    H = s.H
    ok = H.alive & (H.b == b) & (H.mode == 0) & ~H.asleep & ~H.dependent
    return [int(q) for q in np.flatnonzero(ok) if int(q) not in exclude][:k]


def aware(*ps) -> dict:
    ids = list(ps)
    return {f"sim.H.aware@{ids}": True, f"sim.H.aware_tick@{ids}": 0, f"sim.H.asleep@{ids}": False}


def test_a_site_closing_this_tick_is_not_broadcast_open(zsim, closing, tmp_path):
    """Every working set hears the broadcast each update; site X closes at tick 6. One resident at
    home and one at X have battery radios. Neither is told X is open as of the closing tick: the one
    at home keeps the last open report from before (stale, with its time), the one there sees it
    closed. Saved the tick before the closure and resumed: the same."""
    s, (x_b, *_) = witness(zsim, closing, tmp_path, {"sim.radio_off_tick": 9999})
    rem = alone(s)
    occ = awake_in(s, x_b)[0]
    inp = patch(tmp_path / "t1.zsfx", tmp_path / "radios.zsfx",
                {f"sim.H.radio@[{rem}, {occ}]": 1, **place(s, rem, int(s.H.b[rem])), **aware(rem, occ)})
    out = step(zsim, inp, 9, tmp_path / "t10.zsfx")
    closed = next(json.loads(e)["t"] for e in out["events"] if '"k":"refuge_closed"' in e and f'"bld":{x_b}' in e)
    assert closed == 6
    o = load(tmp_path / "t10.zsfx")
    invariants(o)
    n = news(o)
    assert n[(rem, x_b)]["status"] == OPEN and n[(rem, x_b)]["how"] == HOW["alert"] and n[(rem, x_b)]["as_of"] < closed
    assert n[(occ, x_b)]["status"] == CLOSED and n[(occ, x_b)]["how"] == HOW["saw"] and n[(occ, x_b)]["as_of"] >= closed
    assert not any(b == x_b and v["status"] == OPEN and v["as_of"] >= closed for (p, b), v in n.items())
    step(zsim, inp, closed - 2, tmp_path / "a.zsfx")
    step(zsim, tmp_path / "a.zsfx", 9 - (closed - 2), tmp_path / "b.zsfx")
    assert same(tmp_path / "b.zsfx", tmp_path / "t10.zsfx")


def test_a_site_falling_this_tick_is_not_broadcast_open(zsim, radio, tmp_path):
    """The same with a fall: the dead break into X. On the fall tick nobody is told it is open;
    the one there with a radio sees it fell. Saved before the fall and resumed: the same."""
    s, (x_b, *_) = witness(zsim, radio, tmp_path, {"sim.radio_off_tick": 9999})
    rem = alone(s)
    occ = awake_in(s, x_b)[0]
    x, y = c3.bxy(s, x_b)
    zx, zy = c3.around(x, y, 30, 12, 71)
    inp = patch(tmp_path / "t1.zsfx", tmp_path / "siege.zsfx", {
        f"sim.H.radio@[{rem}, {occ}]": 1, **place(s, rem, int(s.H.b[rem])), **aware(rem, occ),
        f"sim.b_hp@[{x_b}]": 0.01, f"sim.b_noise_tick@[{x_b}]": 1,
        **c3.zpatch([{"x": zx, "y": zy, "state": c3.Z_PRESS, "tb": x_b}])})
    out = step(zsim, inp, 11, tmp_path / "t12.zsfx")
    fell = next(json.loads(e)["t"] for e in out["events"] if '"k":"refuge_fell"' in e and f'"bld":{x_b}' in e)
    o = load(tmp_path / "t12.zsfx")
    invariants(o)
    n = news(o)
    assert not any(b == x_b and v["status"] == OPEN and v["as_of"] >= fell for (p, b), v in n.items())
    assert n[(rem, x_b)]["status"] == OPEN and n[(rem, x_b)]["as_of"] < fell
    if o.H.alive[occ] and o.H.b[occ] == x_b and not o.H.asleep[occ]:
        assert n[(occ, x_b)]["status"] == FELL and n[(occ, x_b)]["how"] == HOW["saw"]
    step(zsim, inp, fell - 2, tmp_path / "a.zsfx")
    step(zsim, tmp_path / "a.zsfx", 11 - (fell - 2), tmp_path / "b.zsfx")
    assert same(tmp_path / "b.zsfx", tmp_path / "t12.zsfx")


def test_a_sleeper_sees_the_change_on_waking(zsim, closing, tmp_path):
    """Someone at X sees it open (ticks 2 and 4), falls asleep before it closes at 6 and keeps
    what they knew; they stay in the crowd's records. Woken, they see it closed at the next
    update. (A shelter: the hospital's backup generator is loud enough to wake people, as it
    should be.)"""
    s, (_, x_b, *_) = witness(zsim, closing, tmp_path)
    assert s.refuge.places[x_b]["kind"] == "shelter"
    q = awake_in(s, x_b)[0]
    step(zsim, patch(tmp_path / "t1.zsfx", tmp_path / "aw.zsfx", aware(q)), 4, tmp_path / "t5.zsfx")
    s5 = load(tmp_path / "t5.zsfx")
    before = news(s5)[(q, x_b)]
    assert before["status"] == OPEN and before["how"] == HOW["saw"]
    step(zsim, patch(tmp_path / "t5.zsfx", tmp_path / "zz.zsfx", {f"sim.H.asleep@[{q}]": True}), 2, tmp_path / "t7.zsfx")
    s7 = load(tmp_path / "t7.zsfx")
    assert s7.H.asleep[q] and not s7.refuge.places[x_b]["open"] and news(s7)[(q, x_b)] == before
    assert q in s7.refuge.places[x_b]["before"]
    step(zsim, patch(tmp_path / "t7.zsfx", tmp_path / "up.zsfx", {f"sim.H.asleep@[{q}]": False}), 2, tmp_path / "t9.zsfx")
    after = news(load(tmp_path / "t9.zsfx"))[(q, x_b)]
    assert after["status"] == CLOSED and after["how"] == HOW["saw"] and after["as_of"] == 8


@pytest.fixture(scope="module")
def chatty_closing(zsim, tmp_path_factory):
    return start_with(zsim, tmp_path_factory, "refuge.talk_p=1", "refuge.close_hours=0.5")


def test_two_tellers_two_sites(zsim, chatty, tmp_path):
    """Everyone tells, every update; no channel. A has seen X, B has seen Y; both then stand on
    C's floor. C learns X from A and Y from B, and each of them learns the other's: the first teller
    by id does not shut out the other."""
    s, (x_b, y_b, *_) = witness(zsim, chatty, tmp_path)
    c = alone(s)
    a_, b_ = sorted(far_alone(s, c, 2))
    step(zsim, patch(tmp_path / "t1.zsfx", tmp_path / "see.zsfx",
                     {**place(s, a_, x_b), **place(s, b_, y_b), **aware(a_, b_, c)}), 2, tmp_path / "t3.zsfx")
    s3 = load(tmp_path / "t3.zsfx")
    fl = int(s3.H.floor[c])
    step(zsim, patch(tmp_path / "t3.zsfx", tmp_path / "meet.zsfx",
                     {**place(s3, a_, int(s3.H.b[c]), fl), **place(s3, b_, int(s3.H.b[c]), fl)}), 6, tmp_path / "t9.zsfx")
    o = load(tmp_path / "t9.zsfx")
    invariants(o)
    n = news(o)
    assert n[(c, x_b)]["frm"] == a_ and n[(c, y_b)]["frm"] == b_
    assert n[(a_, y_b)]["frm"] == b_ and n[(b_, x_b)]["frm"] == a_


@pytest.mark.parametrize("closed_is_lower", [False, True])
def test_newer_closed_beats_older_open(zsim, chatty_closing, tmp_path, closed_is_lower):
    """A saw X open early and went home; B stayed and saw it close. Both then stand on C's floor:
    C (and A) learn it closed, from B, whichever of A and B has the lower id."""
    s, (x_b, *_) = witness(zsim, chatty_closing, tmp_path)
    c = alone(s)
    lo, hi = sorted([far_alone(s, c, 1)[0], awake_in(s, x_b)[0]])
    b_, a_ = (lo, hi) if closed_is_lower else (hi, lo)
    vals = {**aware(a_, b_, c), **place(s, b_, x_b), **place(s, a_, x_b)}
    step(zsim, patch(tmp_path / "t1.zsfx", tmp_path / "see.zsfx", vals), 2, tmp_path / "t3.zsfx")
    s3 = load(tmp_path / "t3.zsfx")
    step(zsim, patch(tmp_path / "t3.zsfx", tmp_path / "home.zsfx", place(s3, a_, int(s3.H.b[c]), int(s3.H.floor[c]))),
         4, tmp_path / "t7.zsfx")
    s7 = load(tmp_path / "t7.zsfx")
    assert news(s7)[(b_, x_b)]["status"] == CLOSED and news(s7)[(a_, x_b)]["status"] == OPEN
    step(zsim, patch(tmp_path / "t7.zsfx", tmp_path / "meet.zsfx", place(s7, b_, int(s7.H.b[c]), int(s7.H.floor[c]))),
         4, tmp_path / "t11.zsfx")
    o = load(tmp_path / "t11.zsfx")
    invariants(o)
    n = news(o)
    assert n[(c, x_b)]["status"] == CLOSED and n[(c, x_b)]["frm"] == b_
    assert n[(a_, x_b)]["status"] == CLOSED and n[(a_, x_b)]["frm"] == b_


def test_peak_counts_the_crowd_at_designation(zsim, start, tmp_path):
    """The crowd the broadcast found at X counts toward its peak, even if half of them leave
    before the first update."""
    s, (x_b, *_) = witness(zsim, start, tmp_path)
    before = sorted(int(q) for q in s.refuge.places[x_b]["before"])
    assert before and s.refuge.places[x_b]["peak"] == len(before)
    gone = before[: len(before) // 2]
    away = int(s.H.b[far_alone(s, gone[0], 1)[0]])
    vals = {}
    for q in gone:
        vals.update(place(s, q, int(s.H.home[q]) if s.H.home[q] != x_b else away))
    step(zsim, patch(tmp_path / "t1.zsfx", tmp_path / "leave.zsfx", vals), 3, tmp_path / "t4.zsfx")
    assert load(tmp_path / "t4.zsfx").refuge.places[x_b]["peak"] == len(before)
