"""Phase 3 C4a: occupancy, perception and knowledge in Rust (`zsim step --through perceive`).

Expectations are defined here, from what a resident could have learned and how, not by comparison
with Python (docs/rust-migration-priorities.md). Inputs are tick-zero starts of the small county,
patched (tools/phase3/c1_python.py --ticks 0 --patch) to set up each situation; every run is then
native. Each scenario also checks the evidence invariants (`invariants`).

Needs the zsim binary (cargo build --release in rust/); skips without it unless ZSIM_REQUIRED=1.
"""
from __future__ import annotations

import json
import os
import subprocess
import sys
from pathlib import Path

import numpy as np
import pytest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools" / "phase3"))
import c3_scenarios as c3  # noqa: E402
import export_state as ex  # noqa: E402

ZSIM = ROOT / "rust" / "target" / "release" / "zsim"
ENV = dict(os.environ, OPENBLAS_NUM_THREADS="1")
M_INSIDE = 0
HOW = {"unknown": 0, "saw": 1, "heard": 2, "dog": 3, "told": 4, "phone": 5, "alert": 6, "family": 7}
REL = {"partner": 0, "parent": 1, "guardian": 2, "grandparent": 3, "sibling": 4, "half_sibling": 5,
       "step_sibling": 6, "housemate": 7, "named_after": 8}
# official channels off: the grid down (no TV), the phone network gone, no battery radios
NO_CHANNEL = {"sim.util.grid_up": False, "sim.util.grid_down_tick": -100, "sim.util.b_power": False,
              "sim.H.radio": 0, "sim.world.b.dogs": 0}


@pytest.fixture(scope="module")
def zsim():
    if not ZSIM.exists():
        if os.environ.get("ZSIM_REQUIRED") == "1":
            pytest.fail(f"{ZSIM} missing: cargo build --release in rust/")
        pytest.skip("zsim not built (cargo build --release in rust/)")
    return str(ZSIM)


@pytest.fixture(scope="module")
def start(zsim, tmp_path_factory):
    """The small county at 10:00 on the start day (people awake), with typed ties."""
    p = tmp_path_factory.mktemp("c4a") / "start.zsfx"
    go(zsim, "start", "--config", "configs/small.yaml", "--set", "run.start_hour=10", "-o", p)
    return p


def go(*cmd) -> str:
    r = subprocess.run(list(map(str, cmd)), cwd=ROOT, env=ENV, capture_output=True, text=True)
    assert r.returncode == 0, r.stderr[-3000:]
    return r.stdout


def load(p):
    return ex.restore(str(p))[1]


def patch(src: Path, out: Path, values: dict) -> Path:
    f = out.with_suffix(".patch.json")
    f.write_text(json.dumps(values))
    go(sys.executable, "tools/phase3/c1_python.py", src, "--ticks", 0, "--patch", f"@{f}", "-o", out)
    return out


def step(zsim, src, ticks, out, *extra) -> dict:
    return json.loads(go(zsim, "step", src, "--ticks", ticks, "--through", "perceive", "--quiet", "-o", out, *extra))


def same(a, b) -> bool:
    return "IDENTICAL" in go(sys.executable, "tools/phase3/compare_state.py", a, b)


def invariants(s, exempt=()) -> None:
    """What anyone knows has a source: the official word only with awareness; every aware person
    (who learned after C4a began) has a kind of evidence; a person-to-person source names someone
    who knew first; nobody saw the dead on a floor or a cell where there were none at the time is
    checked per scenario."""
    H = s.H
    how, frm = s.aware_how, s.aware_from
    assert not (H.heard_evac & ~H.aware).any(), "the evacuation order without awareness"
    assert not (s.cordon_heard & ~H.aware).any(), "the cordon without awareness"
    told = np.isin(how, [HOW["told"], HOW["phone"], HOW["family"]])
    assert ((frm >= 0) == told).all(), "a teller without telling, or telling without a teller"
    ids = np.flatnonzero(told)
    if len(ids):
        src = frm[ids]
        assert H.aware[src].all() and (H.aware_tick[src] <= H.aware_tick[ids]).all(), "told by someone who did not know"
    unknown = H.aware & (how == HOW["unknown"])
    unknown[list(exempt)] = False             # made aware by the scenario's patch, not by the engine
    assert not unknown.any(), "aware with no evidence"
    # each order's receipt: held by the receiver, and a person named as its source had it too
    for fact, have in (("evac", H.heard_evac), ("cordon", s.cordon_heard)):
        rh, rf = getattr(s, f"{fact}_how", None), getattr(s, f"{fact}_from", None)
        if rh is None:
            continue
        assert have[rh > 0].all(), f"a {fact} receipt for someone without the order"
        assert ((rf >= 0) == np.isin(rh, [HOW["told"], HOW["phone"], HOW["family"]])).all(), f"{fact}: source mismatch"
        assert have[rf[rf >= 0]].all(), f"{fact} passed on by someone who did not have it"


def ties(s, rel):
    a, b, k = s.ties
    m = k == REL[rel]
    return list(zip(a[m].tolist(), b[m].tolist()))


def kin_of(s, i) -> set[int]:
    a, b, k = s.ties
    m = (k <= 6) & ((a == i) | (b == i))
    return set(a[m].tolist()) | set(b[m].tolist()) - {i}


def empty_buildings(s, k):
    ok = (s.b_occ == 0) & (s.world.b["x"] > 1500) & (s.world.b["y"] > 1500)
    return [int(b) for b in np.flatnonzero(ok)[:k]]


def place(s, i, b, floor=0, **more) -> dict:
    x, y = c3.bxy(s, b)
    d = {f"sim.H.b@[{i}]": b, f"sim.H.floor@[{i}]": floor, f"sim.H.mode@[{i}]": M_INSIDE, f"sim.H.x@[{i}]": x,
         f"sim.H.y@[{i}]": y, f"sim.H.moving@[{i}]": False, f"sim.H.asleep@[{i}]": False}
    d.update({f"sim.H.{k}@[{i}]": v for k, v in more.items()})
    return d


def dead_inside(s, b, floor, n=1) -> dict:
    x, y = c3.bxy(s, b)
    return c3.zpatch([{"x": [x] * n, "y": [y] * n, "state": c3.Z_INSIDE, "b": b, "floor": floor}])


def alone(s) -> int:
    """An adult at home alone (the only one in the building), on the ground floor."""
    H = s.H
    ok = H.alive & (H.mode == M_INSIDE) & (H.b == H.home) & ~H.dependent & (H.floor == 0)
    ok &= s.b_occ[np.maximum(H.b, 0)] == 1
    ok &= (s.world.b["x"][np.maximum(H.b, 0)] > 1500) & (s.world.b["y"][np.maximum(H.b, 0)] > 1500)
    return int(np.flatnonzero(ok)[0])


# ------------------------------------------------------------------ local danger vs official word

def isolated_then_knock(zsim, start, t):
    """The alert is out, but the grid and phones are down and there is no radio: someone at home
    alone. 12 ticks, then the dead pound on the door for 2."""
    s = load(start)
    p = alone(s)
    b = int(s.H.b[p])
    inp = patch(start, t / "in.zsfx", {**NO_CHANNEL, "sim.alert_tick": 0, "sim.cordon_tick": 0,
                                         "sim.traffic.cordon": True, **place(s, p, b)})
    step(zsim, inp, 12, t / "t12.zsfx")
    s12 = load(t / "t12.zsfx")
    x, y = c3.bxy(s12, b)
    knock = patch(t / "t12.zsfx", t / "knock.zsfx", {
        f"sim.b_hp@[{b}]": 1e6, f"sim.b_noise_tick@[{b}]": 12,
        **c3.zpatch([{"x": [x + 5] * 6, "y": [y] * 6, "state": c3.Z_PRESS, "tb": b}])})
    step(zsim, knock, 2, t / "t14.zsfx")
    return p, b, s12, load(t / "t14.zsfx")


def test_no_channel_no_news_and_a_noise_is_not_an_order(zsim, start, tmp_path):
    """Isolated with the alert out: nothing for 12 ticks. Then the pounding: they know something
    is wrong (heard), and still not the evacuation order or the cordon. Before C4a a global timer
    handed both to anyone who became aware, by any means."""
    p, b, s12, s14 = isolated_then_knock(zsim, start, tmp_path)
    invariants(s12)
    assert not s12.H.aware[p] and not s12.H.heard_evac[p]
    invariants(s14)
    assert s14.H.aware[p] and s14.aware_how[p] == HOW["heard"] and s14.aware_from[p] == -1
    assert not s14.H.heard_evac[p] and not s14.cordon_heard[p]


def test_a_credible_contact_brings_the_order_later(zsim, start, tmp_path):
    """The same resident, aware from the noise but without the order. A neighbour who heard the
    broadcast comes in and stands on their floor: within 12 ticks they have the order from them,
    and how they first learned stays "heard". A neighbour who never heard it passes on nothing
    official. Saved after the neighbour arrives and resumed: the same as one run."""
    p, b, _, s14 = isolated_then_knock(zsim, start, tmp_path)
    q = int(np.flatnonzero(s14.H.alive & ~s14.H.dependent & (s14.H.b != b) & (s14.H.hh != s14.H.hh[p]))[0])
    for official, tag in ((True, "evac"), (False, "none")):
        inp = patch(tmp_path / "t14.zsfx", tmp_path / f"in-{tag}.zsfx", {
            **place(s14, q, b, floor=int(s14.H.floor[p])), f"sim.H.aware@[{q}]": True,
            f"sim.H.aware_tick@[{q}]": 0, f"sim.H.heard_evac@[{q}]": official, f"sim.aware_how@[{q}]": HOW["alert"]})
        step(zsim, inp, 12, tmp_path / f"out-{tag}.zsfx")
        o = load(tmp_path / f"out-{tag}.zsfx")
        invariants(o)
        assert bool(o.H.heard_evac[p]) == official
        assert o.aware_how[p] == HOW["heard"]
    step(zsim, tmp_path / "in-evac.zsfx", 1, tmp_path / "a.zsfx")
    step(zsim, tmp_path / "a.zsfx", 11, tmp_path / "b.zsfx")
    assert same(tmp_path / "b.zsfx", tmp_path / "out-evac.zsfx")


def test_told_by_someone_on_the_floor_who_heard_it(zsim, start, tmp_path):
    """Unaware and isolated; a neighbour who heard the broadcast stands on their floor: they learn
    from that neighbour (told, from them), with the order."""
    s = load(start)
    p = alone(s)
    b = int(s.H.b[p])
    q = int(np.flatnonzero(s.H.alive & ~s.H.dependent & (s.H.b != b) & (s.H.hh != s.H.hh[p]))[0])
    inp = patch(start, tmp_path / "in.zsfx", {
        **NO_CHANNEL, "sim.alert_tick": 0, **place(s, p, b), **place(s, q, b, floor=int(s.H.floor[p])),
        f"sim.H.aware@[{q}]": True, f"sim.H.aware_tick@[{q}]": 0, f"sim.H.heard_evac@[{q}]": True})
    step(zsim, inp, 12, tmp_path / "out.zsfx")
    o = load(tmp_path / "out.zsfx")
    invariants(o, [q])
    assert o.H.aware[p] and o.aware_how[p] == HOW["told"] and o.aware_from[p] == q and o.H.heard_evac[p]


def test_the_radio_repeats_and_the_first_report_stands(zsim, start, tmp_path):
    """No grid, no phones; one resident has a battery radio and the station is on air. They learn
    from the alert (with the order) on some tick and keep that tick and source however often it
    repeats. A neighbour, aware already but without the order, with a radio too, still gets the
    order from the radio (C4a review: being aware first must not shut out the broadcast), and how
    they first learned stays as it was."""
    s = load(start)
    p = alone(s)
    b = int(s.H.b[p])
    r = int(np.flatnonzero(s.H.alive & ~s.H.dependent & (s.H.b != b) & (s.H.mode == M_INSIDE) & ~s.H.aware)[5])
    inp = patch(start, tmp_path / "in.zsfx", {
        **NO_CHANNEL, "sim.alert_tick": 0, "sim.radio_off_tick": 10**6, **place(s, p, b),
        f"sim.H.radio@[{p}]": 1, f"sim.H.radio@[{r}]": 1, f"sim.H.aware@[{r}]": True, f"sim.H.aware_tick@[{r}]": 0,
        f"sim.H.asleep@[{r}]": False})
    out = step(zsim, inp, 18, tmp_path / "out.zsfx", "--trace-resident", p)
    tr = out["resident_trace"]
    first = next(k for k, e in enumerate(tr) if e["aware"])
    assert tr[first]["how"] == "alert" and tr[first]["heard_evac"]
    assert all(e["aware_tick"] == tr[first]["aware_tick"] and e["how"] == "alert" for e in tr[first:])
    out2 = step(zsim, inp, 18, tmp_path / "out2.zsfx", "--trace-resident", r)
    tr2 = out2["resident_trace"]
    flips = [e["tick"] for k, e in enumerate(tr2) if e["heard_evac"] and (k == 0 or not tr2[k - 1]["heard_evac"])]
    assert len(flips) == 1 and tr2[-1]["evac_how"] == "alert" and tr2[-1]["evac_from"] == -1, flips
    assert tr2[-1]["how"] == "unknown"       # aware by the scenario's patch: no first record invented
    invariants(load(tmp_path / "out.zsfx"), [r])
    # tracing does not change the run
    plain = step(zsim, inp, 18, tmp_path / "plain.zsfx")
    assert plain["sha256"] == out["sha256"] == out2["sha256"]


# ------------------------------------------------------------------ seeing, hearing, being told

def test_a_breach_seen_on_one_floor_heard_on_another(zsim, start, tmp_path):
    """A house breaks the tick the run starts and the dead come in on the ground floor. Someone
    awake there sees them. Sleepers on the top floor are not told by their address: whoever of them
    knows by the end of the tick heard it (or was told on their own floor), never saw it."""
    s = load(start)
    wb = s.world.b
    occ = np.flatnonzero((s.b_occ >= 3) & (wb["floors"] >= 2) & (wb["x"] > 1500))
    b = int(occ[0])
    ppl = [int(q) for q in np.flatnonzero((s.H.b == b) & (s.H.mode == M_INSIDE) & s.H.alive)]
    a, up = ppl[0], ppl[1:]
    x, y = c3.bxy(s, b)
    zx, zy = c3.around(x, y, 30, 12, 71)
    vals = {"sim.world.b.dogs": 0, **place(s, a, b, 0), f"sim.b_hp@[{b}]": 0.01, f"sim.world.b.hold@[{b}]": 5.0, f"sim.b_noise_tick@[{b}]": 0,
            **c3.zpatch([{"x": zx, "y": zy, "state": c3.Z_PRESS, "tb": b}])}
    for q in up:
        vals.update(place(s, q, b, 1, asleep=True))
    inp = patch(start, tmp_path / "in.zsfx", vals)
    out = step(zsim, inp, 1, tmp_path / "out.zsfx")
    o = load(tmp_path / "out.zsfx")
    invariants(o)
    assert any('"k":"breach"' in e for e in out["events"])
    assert o.H.aware[a] and o.aware_how[a] == HOW["saw"]
    dead_on = {(int(o.Z.b[k]), int(o.Z.floor[k])) for k in range(o.Z.n) if o.Z.alive[k] and o.Z.state[k] == c3.Z_INSIDE}
    for q in up:
        if o.H.aware[q]:
            assert o.aware_how[q] != HOW["saw"] or (b, int(o.H.floor[q])) in dead_on, (q, o.aware_how[q])
            if o.aware_how[q] in (HOW["told"], HOW["family"]):
                assert o.H.floor[o.aware_from[q]] == o.H.floor[q]


# ------------------------------------------------------------------ family is the typed ties

def guardian_pair(s):
    for g, c in ties(s, "guardian"):
        if s.H.alive[g] and s.H.alive[c] and not s.H.dependent[g]:
            return g, c
    raise AssertionError("no guardian tie")


def test_a_separated_guardian_phones_the_child(zsim, start, tmp_path):
    """A guardian at one address sees the dead; their ward is alone across town. Before any alert,
    phones working: the child learns by phone from the guardian (and nobody else could have told
    them). Saved mid-way and resumed, and traced or not: the same run."""
    s = load(start)
    g, c = guardian_pair(s)
    x_b, y_b = empty_buildings(s, 2)
    inp = patch(start, tmp_path / "in.zsfx", {
        "sim.world.b.dogs": 0, **place(s, g, x_b), **place(s, c, y_b), **dead_inside(s, x_b, 0)})
    out = step(zsim, inp, 8, tmp_path / "out.zsfx")
    o = load(tmp_path / "out.zsfx")
    invariants(o)
    assert o.aware_how[g] == HOW["saw"]
    assert o.H.aware[c] and o.aware_how[c] == HOW["phone"] and o.aware_from[c] in kin_of(o, c)
    step(zsim, inp, 3, tmp_path / "a.zsfx")
    step(zsim, tmp_path / "a.zsfx", 5, tmp_path / "b.zsfx")
    assert same(tmp_path / "b.zsfx", tmp_path / "out.zsfx")
    traced = step(zsim, inp, 8, tmp_path / "tr.zsfx", "--trace-resident", c)
    assert traced["sha256"] == out["sha256"]


def housemates(s):
    for u, v in ties(s, "housemate"):
        if s.H.alive[u] and s.H.alive[v] and not s.H.dependent[u] and v not in kin_of(s, u) \
                and s.H.hh[u] == s.H.hh[v]:
            return u, v
    raise AssertionError("no unrelated housemates")


def test_unrelated_housemates_are_not_family(zsim, start, tmp_path):
    """Two unrelated people who share a home, each somewhere else today. One sees the dead. With
    typed ties the other is not phoned as family and, with no other source, stays unaware; any of
    the first one's actual relatives may be. On a start without ties (kinship unknown) the
    household stands in and the housemate is phoned."""
    s = load(start)
    u, v = housemates(s)
    x_b, y_b = empty_buildings(s, 2)
    vals = {"sim.world.b.dogs": 0, **place(s, u, x_b), **place(s, v, y_b), **dead_inside(s, x_b, 0)}
    inp = patch(start, tmp_path / "in.zsfx", vals)
    step(zsim, inp, 8, tmp_path / "out.zsfx")
    o = load(tmp_path / "out.zsfx")
    invariants(o)
    assert o.aware_how[u] == HOW["saw"] and not o.H.aware[v]
    phoned = np.flatnonzero((o.aware_how == HOW["phone"]) & (o.aware_from == u))
    assert set(phoned.tolist()) <= kin_of(o, u)
    legacy = patch(start, tmp_path / "legacy.zsfx", {**vals, "sim.ties": None})
    step(zsim, legacy, 8, tmp_path / "legacy-out.zsfx")
    lo = load(tmp_path / "legacy-out.zsfx")
    assert lo.ties is None if hasattr(lo, "ties") else True
    assert lo.H.aware[v] and lo.aware_how[v] == HOW["phone"] and lo.aware_from[v] == u


def test_two_runs_are_the_same(zsim, start, tmp_path):
    """Native determinism through the perception stage, with the outbreak spreading word."""
    s = load(start)
    g, c = guardian_pair(s)
    x_b, y_b = empty_buildings(s, 2)
    inp = patch(start, tmp_path / "in.zsfx", {"sim.alert_tick": 0, **place(s, g, x_b), **dead_inside(s, x_b, 0, 3)})
    a = step(zsim, inp, 12, tmp_path / "a.zsfx")
    b = step(zsim, inp, 12, tmp_path / "b.zsfx")
    assert a["sha256"] == b["sha256"]
    invariants(load(tmp_path / "a.zsfx"))


# ------------------------------------------------------------------ C4a review (PR #16, 7857328549)

def head_of(p) -> dict:
    import zsfx
    return zsfx.read(str(p))[0]


def two_alone(s, k=2):
    H = s.H
    ok = H.alive & (H.mode == M_INSIDE) & (H.b == H.home) & ~H.dependent & (H.floor == 0)
    ok &= s.b_occ[np.maximum(H.b, 0)] == 1
    return [int(i) for i in np.flatnonzero(ok)[:k]]


def far_alone(s, p, k=1, dmin=600.0):
    """Others at home alone, far from p."""
    H = s.H
    ok = H.alive & (H.mode == M_INSIDE) & (H.b == H.home) & ~H.dependent & (H.floor == 0)
    ok &= s.b_occ[np.maximum(H.b, 0)] == 1
    ok &= np.hypot(H.x - H.x[p], H.y - H.y[p]) > dmin
    return [int(i) for i in np.flatnonzero(ok)[:k]]


@pytest.mark.parametrize("phones", [True, False])
def test_aware_first_still_gets_the_order_by_phone(zsim, start, tmp_path, phones):
    """No power anywhere (the grid is down, so the tick's utility pass cannot bring it back), no
    radios. The dead gather outside a house with a dog and someone at home alone: at tick 1 the dog
    warns them (a real warning, no alert yet: aware by dog, no order). Someone else, far away,
    knows nothing. Then the alert and the cordon go out. With the phone network up, both get both
    orders by the phone alert, and the dog stays how the first one learned; with the network gone,
    neither gets them. Saved on the tick the order arrives and resumed: the same run."""
    s = load(start)
    d = alone(s)
    u = far_alone(s, d)[0]
    b = int(s.H.b[d])
    x, y = c3.bxy(s, b)
    zx, zy = c3.around(x, y, 4, 40, 5)
    inp = patch(start, tmp_path / "in.zsfx", {
        "sim.util.grid_up": False, "sim.util.b_power": False, "sim.H.radio": 0, "sim.world.b.dogs": 0,
        f"sim.world.b.dogs@[{b}]": 1, **place(s, d, b), **place(s, u, int(s.H.b[u])),
        **c3.zpatch([{"x": zx, "y": zy, "state": c3.Z_IDLE}])})
    step(zsim, inp, 2, tmp_path / "t2.zsfx")
    s2 = load(tmp_path / "t2.zsfx")
    assert s2.H.aware[d] and s2.aware_how[d] == HOW["dog"] and s2.H.aware_tick[d] == 1
    assert not s2.H.heard_evac[d] and not s2.cordon_heard[d] and not s2.H.aware[u]
    more = {"sim.alert_tick": 2, "sim.cordon_tick": 2}
    if not phones:
        more["sim.util.grid_down_tick"] = -100
    inp = patch(tmp_path / "t2.zsfx", tmp_path / "alert.zsfx", more)
    out = step(zsim, inp, 22, tmp_path / "out.zsfx", "--trace-resident", d)
    o = load(tmp_path / "out.zsfx")
    invariants(o)
    for p in (d, u):
        assert bool(o.H.heard_evac[p]) == phones and bool(o.cordon_heard[p]) == phones, (p, phones)
        if phones:
            assert o.evac_how[p] == HOW["alert"] and o.cordon_how[p] == HOW["alert"]
    assert o.aware_how[d] == HOW["dog"] and o.H.aware_tick[d] == 1     # the first record is kept
    if phones:
        tr = out["resident_trace"]
        k = next(e["tick"] for e in tr if e["heard_evac"]) - 2 + 1     # ticks run from 2 to the arrival
        step(zsim, inp, k, tmp_path / "a.zsfx")
        step(zsim, tmp_path / "a.zsfx", 22 - k, tmp_path / "b.zsfx")
        assert same(tmp_path / "b.zsfx", tmp_path / "out.zsfx")


LIFT = 4


@pytest.mark.parametrize("radio_from", [0, LIFT, LIFT + 2])
def test_a_lifted_cordon_is_no_longer_announced(zsim, start, tmp_path, radio_from):
    """At home alone, no grid, no phones; the alert and the cordon at tick 0, the cordon lifted at
    tick LIFT. A battery radio from tick `radio_from` (a resumed run patched then). Before the lift
    the broadcast carries the cordon; from the tick it is lifted it no longer does, and a receipt
    taken before stays. The evacuation order comes through either way."""
    s = load(start)
    p = alone(s)
    inp = patch(start, tmp_path / "in.zsfx", {
        **NO_CHANNEL, "sim.alert_tick": 0, "sim.cordon_tick": 0, "sim.cordon_end_tick": LIFT,
        "sim.radio_off_tick": 9999, **place(s, p, int(s.H.b[p]))})
    total = 16
    if radio_from:
        step(zsim, inp, radio_from, tmp_path / "pre.zsfx")
        pre = load(tmp_path / "pre.zsfx")
        assert not pre.H.aware[p] and pre.traffic.cordon == (radio_from <= LIFT)   # lifted in the world update of tick LIFT
        src = tmp_path / "pre.zsfx"
    else:
        src = inp
    on = patch(src, tmp_path / "on.zsfx", {f"sim.H.radio@[{p}]": 1})
    out = step(zsim, on, total - radio_from, tmp_path / "out.zsfx", "--trace-resident", p)
    o = load(tmp_path / "out.zsfx")
    invariants(o)
    assert not o.traffic.cordon
    tr = out["resident_trace"]
    assert o.H.heard_evac[p] and o.evac_how[p] == HOW["alert"]
    if radio_from < LIFT:
        got = next(e["tick"] for e in tr if e["cordon_heard"])
        assert got < LIFT and o.cordon_heard[p] and o.cordon_how[p] == HOW["alert"]      # kept after the lift
    else:
        assert not any(e["cordon_heard"] for e in tr) and not o.cordon_heard[p]
    # resumed in the middle: the same
    step(zsim, on, 3, tmp_path / "a.zsfx")
    step(zsim, tmp_path / "a.zsfx", total - radio_from - 3, tmp_path / "b.zsfx")
    assert same(tmp_path / "b.zsfx", tmp_path / "out.zsfx")


def test_a_turn_elsewhere_does_not_stop_the_county(zsim, start, tmp_path):
    """Someone turned at tick 0 at the far side of the map, with nobody of theirs in sight; an
    unrelated resident is reached by the alert. Every stage runs (no abort) and nothing is deferred.
    With a relative of theirs awake and aware right next to them, the loved-ones action (ported with
    decisions) is counted as deferred work in the report and the snapshot, and everything else still
    runs. Saved and resumed: the same state and the same count of deferred work."""
    s = load(start)
    H = s.H
    x = int(np.flatnonzero(H.alive & (H.mode == M_INSIDE) & (H.b == H.home))[3])
    kin = sorted(kin_of(s, x))
    q = next(k for k in kin if not H.dependent[k] and H.mobile[k])
    zx, zy = float(H.x[x]) + 400.0, float(H.y[x]) + 400.0
    base = {"sim.world.b.dogs": 0, "sim.alert_tick": 0, f"sim.H.alive@[{x}]": False,
            **c3.zpatch([{"x": [zx], "y": [zy], "state": c3.Z_IDLE}]), "sim.Z.person@[0]": x}
    out = step(zsim, patch(start, tmp_path / "far.zsfx", base), 6, tmp_path / "far-out.zsfx")
    o = load(tmp_path / "far-out.zsfx")
    invariants(o)
    assert out["deferred_work"] == {} and (o.evac_how == HOW["alert"]).any()
    near = {**base, f"sim.H.b@[{q}]": -1, f"sim.H.mode@[{q}]": 1, f"sim.H.x@[{q}]": zx + 5.0, f"sim.H.y@[{q}]": zy,
            f"sim.H.moving@[{q}]": False, f"sim.H.asleep@[{q}]": False, f"sim.H.aware@[{q}]": True,
            f"sim.H.aware_tick@[{q}]": 0}
    inp = patch(start, tmp_path / "near.zsfx", near)
    out = step(zsim, inp, 6, tmp_path / "near-out.zsfx")
    assert out["deferred_work"].get("know.loved_ones", 0) >= 1, out["deferred_work"]
    assert head_of(tmp_path / "near-out.zsfx")["provenance"]["deferred_work"]["know.loved_ones"] == \
        out["deferred_work"]["know.loved_ones"]
    step(zsim, inp, 3, tmp_path / "a.zsfx")
    b = step(zsim, tmp_path / "a.zsfx", 3, tmp_path / "b.zsfx")
    assert same(tmp_path / "b.zsfx", tmp_path / "near-out.zsfx") and b["deferred_work"] == out["deferred_work"]


@pytest.mark.parametrize("evac_first", [True, False])
def test_each_order_comes_from_someone_who_had_it(zsim, start, tmp_path, evac_first):
    """On one floor, no channel: A has only the evacuation order, B only the cordon, C knows
    nothing. Whoever tells C passes on what they themselves know, and each order C ends up with
    names a source who had it on the tick before. Both id orders of A and B."""
    s = load(start)
    p = alone(s)
    b = int(s.H.b[p])
    x, y = (int(i) for i in np.flatnonzero(s.H.alive & ~s.H.dependent & (s.H.b != b) & (s.H.hh != s.H.hh[p]))[:2])
    a_, b_ = (x, y) if evac_first else (y, x)
    fl = int(s.H.floor[p])
    vals = {**NO_CHANNEL, "sim.alert_tick": 0, "sim.cordon_tick": 0, "sim.traffic.cordon": True,
            **place(s, p, b), **place(s, a_, b, floor=fl), **place(s, b_, b, floor=fl)}
    for t, ev, co in ((a_, True, False), (b_, False, True)):
        vals.update({f"sim.H.aware@[{t}]": True, f"sim.H.aware_tick@[{t}]": 0, f"sim.H.heard_evac@[{t}]": ev,
                     f"sim.cordon_heard@[{t}]": co})
    inp = patch(start, tmp_path / "in.zsfx", vals)
    tr = {who: step(zsim, inp, 16, tmp_path / f"{who}.zsfx", "--trace-resident", who) for who in (p, a_, b_)}
    assert len({v["sha256"] for v in tr.values()}) == 1
    o = load(tmp_path / f"{p}.zsfx")
    invariants(o, [a_, b_])
    c = tr[p]["resident_trace"]
    assert c[-1]["aware"] and c[-1]["how"] == "told" and c[-1]["from"] in (a_, b_)
    first = next(e for e in c if e["aware"])
    teller = {e["tick"]: e for e in tr[first["from"]]["resident_trace"]}
    prev = teller.get(first["tick"] - 1, {"heard_evac": first["from"] == a_, "cordon_heard": first["from"] == b_})
    # on the tick C was told: nothing the teller did not have
    assert not first["heard_evac"] or prev["heard_evac"]
    assert not first["cordon_heard"] or prev["cordon_heard"]
    for fact, flag in (("evac", "heard_evac"), ("cordon", "cordon_heard")):
        got = next((e for e in c if e[flag]), None)
        if got is None:
            continue
        src = got[f"{fact}_from"]
        assert got[f"{fact}_how"] == "told" and src in (a_, b_)
        before = {e["tick"]: e for e in tr[src]["resident_trace"]}.get(got["tick"] - 1)
        assert before is None and ((fact == "evac") == (src == a_)) or before[flag], (fact, src)


def test_a_newcomer_downstairs_does_not_hide_the_dead_upstairs(zsim, start, tmp_path):
    """One of the dead is already upstairs; the door gives way this tick and more come in on the
    ground floor. Everyone inside counts the dead as they are now: the threat of each resident is
    the dead on their floor, all the dead in the building and the pressure, so the one upstairs
    still counts for those downstairs."""
    s = load(start)
    wb = s.world.b
    occ = np.flatnonzero((s.b_occ >= 2) & (wb["floors"] >= 2) & (wb["x"] > 1500))
    b = int(occ[0])
    ppl = [int(q) for q in np.flatnonzero((s.H.b == b) & (s.H.mode == M_INSIDE) & s.H.alive)]
    x, y = c3.bxy(s, b)
    zx, zy = c3.around(x, y, 30, 12, 71)
    vals = {"sim.world.b.dogs": 0, f"sim.b_hp@[{b}]": 0.01, f"sim.world.b.hold@[{b}]": 5.0,
            f"sim.b_noise_tick@[{b}]": 0,
            **c3.zpatch([{"x": [x], "y": [y], "state": c3.Z_INSIDE, "b": b, "floor": 1},
                         {"x": zx, "y": zy, "state": c3.Z_PRESS, "tb": b}])}
    for k, q in enumerate(ppl):
        vals.update(place(s, q, b, 0 if k == 0 else 1))
    inp = patch(start, tmp_path / "in.zsfx", vals)
    step(zsim, inp, 1, tmp_path / "out.zsfx")
    o = load(tmp_path / "out.zsfx")
    invariants(o)
    Z = o.Z
    ins = Z.alive[:Z.n] & (Z.state[:Z.n] == c3.Z_INSIDE) & (Z.b[:Z.n] == b)
    down, total = int((ins & (Z.floor[:Z.n] == 0)).sum()), int(ins.sum())
    assert down >= 1 and total == down + 1, (down, total)   # entered this tick, plus the one upstairs
    press = np.float32(o.b_pressure[b])
    for q in ppl:
        here = int((ins & (Z.floor[:Z.n] == o.H.floor[q])).sum())
        want = np.float32(here) * np.float32(3.0) + np.float32(total) * np.float32(0.3) + press * np.float32(0.04)
        assert o.threat[q] == want, (q, here, total, o.threat[q], want)
