"""Phase 3 C3: the undead stage in Rust against the Python reference.

    OPENBLAS_NUM_THREADS=1 python tools/phase3/c3_scenarios.py --out /tmp/c3 [--map small|east|navarro]
        [--only lures,hordes] [--seed N] [--json report.json]

Each scenario builds a controlled input from the map's tick-zero snapshot (the dead placed by
patches: nobody has turned yet at tick zero), then runs the world, field and undead stages
(`--through undead`) in both engines (tools/phase3/c1_scenarios.py does the plumbing). The results
must be the same state, field for field and event for event, and each scenario's own checks must
hold. The reference harness carries the documented deliberate differences (tools/phase3/
c1_python.py): C2's two, and C3's libm functions and breach-entry correction. Exit 0 when every
scenario passes.
"""
from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

import numpy as np

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools" / "phase3"))
import c1_scenarios as c1  # noqa: E402
import export_state as ex  # noqa: E402

COLLAPSE = ["outside.mode=collapse"]
DARK_TOWN = {"sim.power_fail_tick": 0, "sim.water_fail_tick": 100000}
Z_IDLE, Z_SEEK, Z_PURSUE, Z_DRIFT, Z_PRESS, Z_INSIDE = 0, 1, 2, 3, 4, 5
M_INSIDE, M_WALK = 0, 1


def zpatch(groups: list[dict]) -> dict:
    """The dead from groups of columns (x, y and optional state, b, tb, tx, ty, floor, kind, interest, lure_t), as
    patches of the first n slots: alive, fresh (turned and fed at tick 0)."""
    cols: dict[str, list] = {}
    n = 0
    for g in groups:
        m = len(g["x"])
        for k in ("x", "y", "state", "b", "tb", "tx", "ty", "floor", "kind", "interest", "lure_t"):
            d = {"state": Z_IDLE, "b": -1, "tb": -1, "floor": 0, "kind": 0, "lure_t": -10**6}.get(k, 0.0)
            v = g.get(k, d)
            v = list(v) if isinstance(v, (list, np.ndarray)) else [v] * m
            if k in ("tx", "ty") and k not in g:
                v = list(g["x" if k == "tx" else "y"])
            cols.setdefault(k, []).extend(float(a) if k in ("x", "y", "tx", "ty", "interest") else int(a) for a in v)
        n += m
    out = {"sim.Z.n": n, "sim.Z.alive": [True] * n, "sim.Z.fed_t": [0] * n, "sim.Z.turned_tick": [0] * n}
    out.update({f"sim.Z.{k}": v for k, v in cols.items()})
    return out


def around(cx: float, cy: float, n: int, r: float, seed: int) -> tuple[list, list]:
    g = np.random.default_rng(seed)
    a, d = g.uniform(0, 2 * np.pi, n), r * np.sqrt(g.uniform(0.05, 1, n))
    return list(np.round(cx + d * np.cos(a), 1)), list(np.round(cy + d * np.sin(a), 1))


def bxy(s, b: int) -> tuple[float, float]:
    return float(s.world.b["x"][b]), float(s.world.b["y"][b])


def occupied(s, k: int = 5, floors: int = 1) -> int:
    """The first building with k or more inside, at least `floors` high, away from the map's edge."""
    wb = s.world.b
    ok = (s.b_occ >= k) & (wb["floors"] >= floors) & (wb["x"] > 1500) & (wb["y"] > 1500) & \
        (wb["x"] < s.world.width - 1500) & (wb["y"] < s.world.height - 1500)
    return int(np.flatnonzero(ok)[0])


def rec(z: int, kind: int) -> dict:
    return {str(z): {"kind": kind, "person": -1, "born": 0, "kills": 0, "bitten": 0, "breaches": [], "howls": 0}}


# ---------------------------------------------------------------------------------------- builders
def silence(s):
    g = np.random.default_rng(3)
    x, y = list(np.round(g.uniform(500, s.world.width - 500, 40), 1)), list(np.round(g.uniform(500, s.world.height - 500, 40), 1))
    # everyone asleep (no talking, no house lights) and no dogs to bark at the dead
    return {"sim.H.asleep": True, "sim.world.b.dogs": 0, **zpatch([{"x": x, "y": y}])}


def lures(s):
    # a dark town: generators (sound) and floodlights (light) at night; a crowd that moans; the
    # dead scattered over the town at all distances
    b = occupied(s)
    cx, cy = bxy(s, b)
    g = np.random.default_rng(5)
    x, y = list(np.round(cx + g.uniform(-3000, 3000, 160), 1)), list(np.round(cy + g.uniform(-3000, 3000, 160), 1))
    mx, my = around(cx + 2500, cy - 2500, 45, 150, 6)
    return {**DARK_TOWN, **zpatch([{"x": x, "y": y}, {"x": mx, "y": my}])}


def pursuit(s):
    # someone outdoors on foot by day with the dead 8-30 m off: they give chase
    b = occupied(s)
    p = int(s.people_in(b)[0])
    px, py = bxy(s, b)
    px += 60.0
    x, y = around(px, py, 6, 30, 7)
    return {f"sim.H.mode@[{p}]": M_WALK, f"sim.H.b@[{p}]": -1, f"sim.H.x@[{p}]": px, f"sim.H.y@[{p}]": py,
            f"sim.H.moving@[{p}]": False, **zpatch([{"x": x, "y": y}])}


def press_breach(s):
    # 40 at the door of an occupied house that has just made a noise, its barricade nearly gone;
    # a brute among them: a breach at tick 0, the brute's credit, at most 25 in per tick
    b = occupied(s, 5)
    cx, cy = bxy(s, b)
    x, y = around(cx, cy, 40, 12, 8)
    kind = [1] + [0] * 39
    return {f"sim.b_noise_tick@[{b}]": 0, f"sim.b_hp@[{b}]": 1.0, "sim.specials.rec": rec(0, 1),
            **zpatch([{"x": x, "y": y, "state": Z_PRESS, "tb": b, "kind": kind}])}


def pressure(s):
    # an active house holding (high barricade), and a silent empty one they drift away from
    occ = np.flatnonzero((s.b_occ >= 3) & (s.world.b["x"] > 1500) & (s.world.b["y"] > 1500))
    a = int(occ[0])
    empty = np.flatnonzero((s.b_occ == 0) & (s.world.b["x"] > 1500) & (s.world.b["y"] > 1500))
    e = int(empty[0])
    ax, ay = bxy(s, a)
    ex_, ey = bxy(s, e)
    x1, y1 = around(ax, ay, 15, 10, 9)
    x2, y2 = around(ex_, ey, 15, 10, 10)
    return {f"sim.b_noise_tick@[{a}]": 0, f"sim.b_hp@[{a}]": 1e6, f"sim.b_noise_tick@[{e}]": -100,
            **zpatch([{"x": x1, "y": y1, "state": Z_PRESS, "tb": a}, {"x": x2, "y": y2, "state": Z_PRESS, "tb": e}])}


def howler(s):
    b = occupied(s, 5)
    cx, cy = bxy(s, b)
    x, y = around(cx, cy, 3, 10, 11)
    return {f"sim.b_noise_tick@[{b}]": 0, f"sim.b_hp@[{b}]": 1e6, "sim.specials.rec": rec(0, 2),
            **zpatch([{"x": x, "y": y, "state": Z_PRESS, "tb": b, "kind": [2, 0, 0]}])}


def inside(s):
    # the dead inside a house whose people are upstairs climb; those in an empty open building by a
    # loud generator walk out (a dark town)
    b = occupied(s, 3, floors=3)
    ppl = [int(p) for p in s.people_in(b)]
    cx, cy = bxy(s, b)
    gen = np.flatnonzero(s.world.b["gen"] & (s.b_occ == 0)) if "gen" in s.world.b else np.array([], int)
    e = int(gen[0]) if len(gen) else int(np.flatnonzero(s.b_occ == 0)[0])
    exx, eyy = bxy(s, e)
    return {**DARK_TOWN, f"sim.H.floor@{json.dumps(ppl)}": 2, f"sim.b_open@[{e}]": True,
            **zpatch([{"x": [cx] * 4, "y": [cy] * 4, "state": Z_INSIDE, "b": b},
                      {"x": [exx] * 30, "y": [eyy] * 30, "state": Z_INSIDE, "b": e}])}


def scent(s):
    occ = np.flatnonzero(s.b_occ >= 1)[:30]
    x = [float(s.world.b["x"][b]) + 12.0 for b in occ]
    y = [float(s.world.b["y"][b]) + 5.0 for b in occ]
    # by day, all asleep, no dogs: nothing to hear or see, only the scent of who is inside
    return {"sim.world.b.dogs": 0, "sim.H.asleep": True, **zpatch([{"x": x, "y": y}])}


def hordes(s):
    # 150 of the dead around an occupied house, 40 of them at its walls for good (it holds): a
    # crowd counted at tick 0, a horde announced at tick 36, its siege logged. No dogs: a barking
    # dog draws the dead off the door (the scent scenario has none either)
    b = occupied(s, 5)
    cx, cy = bxy(s, b)
    x1, y1 = around(cx, cy, 40, 12, 12)
    x2, y2 = around(cx, cy, 150, 350, 13)
    return {f"sim.b_noise_tick@[{b}]": 40, f"sim.b_hp@[{b}]": 1e9, "sim.world.b.dogs": 0,
            **zpatch([{"x": x1, "y": y1, "state": Z_PRESS, "tb": b}, {"x": x2, "y": y2}])}


def moan_field(s, crowd: int):
    """A listener (zombie 0) 450 m west of a crowd, by day, everyone asleep, no dogs, no scent:
    nothing to hear or see but the crowd's moan. A crowd of 400 moans (range ~700 m, its own
    members ignore it out to ~350 m); 15 is under moan_min_crowd and is silent (the control)."""
    b = occupied(s)
    cx, cy = bxy(s, b)
    cx += 1200.0
    x, y = around(cx, cy, crowd, 150, 51)
    return {"sim.world.b.dogs": 0, "sim.H.asleep": True,
            **zpatch([{"x": [cx - 450.0], "y": [cy]}, {"x": x, "y": y}])}


def moan(s):
    return moan_field(s, 400)


def moan_none(s):
    return moan_field(s, 15)


PURSUIT_NEAR_M, PURSUIT_FAR_M, PURSUIT_CUE_M, PURSUIT_CUE_TICK = 40.0, 1000.0, 250.0, 6


def pursuit_indoors(s, dist: float, house=None, extra=None):
    """C3 re-review P2: one of the dead pursuing someone (th) who is already indoors, `dist` m east
    of their house, having last seen them 5 m nearer it. By day, everyone asleep, no dogs, no scent:
    no sound, light or smell to go by. Within 3 x sight_m_day (105 m) it could have seen them go
    in and goes to the building; farther off it walks to where it last saw them."""
    b = occupied(s, 3) if house is None else house
    p = int(s.people_in(b)[0])
    cx, cy = bxy(s, b)
    zx = cx + dist
    return {"sim.world.b.dogs": 0, "sim.H.asleep": True, "sim.Z.th": [p], **(extra or {}),
            **zpatch([{"x": [zx], "y": [cy], "state": Z_PURSUE, "tx": [zx - 5.0], "ty": [cy], "interest": [0.6]}])}


def pursuit_near(s):
    return pursuit_indoors(s, PURSUIT_NEAR_M)


def pursuit_far(s):
    return pursuit_indoors(s, PURSUIT_FAR_M)


def pursuit_cue(s):
    # the distant case, then a real cue: the town's power fails at tick 6 and the house's own
    # generator starts, audible from where the pursuer gave up; that sound (not the pursuit) brings
    # it to the house
    # (only that house has a generator: no neighbour's draws it elsewhere)
    b = story_house(s)
    return pursuit_indoors(s, PURSUIT_CUE_M, b, {"sim.power_fail_tick": PURSUIT_CUE_TICK,
                                                 "sim.water_fail_tick": 100000, "sim.world.b.generator": 0,
                                                 f"sim.world.b.generator@[{b}]": 1})


ENTRY_HOLD, ENTRY_CAP = 2, 2


def entry(s):
    # C3 review P1: an occupied house, breached, its door held until tick 2, silent for 100 ticks
    # (stale: each presser gives up with chance 0.08 a tick), 20 pressing at it; at most
    # ENTRY_CAP get in a tick once the hold expires. Those who give up stay idle outside where
    # they stood; nobody "enters" building -1. Everyone asleep, no dogs, no scent: nothing else
    # makes it active.
    b = occupied(s, 5)
    cx, cy = bxy(s, b)
    x, y = around(cx, cy, 20, 12, 61)
    return {"sim.world.b.dogs": 0, "sim.H.asleep": True, f"sim.b_breached@[{b}]": True,
            f"sim.b_open@[{b}]": True, f"sim.b_hp@[{b}]": 0.0, f"sim.b_noise_tick@[{b}]": -100,
            f"sim.b_hold_until@[{b}]": ENTRY_HOLD,
            **zpatch([{"x": x, "y": y, "state": Z_PRESS, "tb": b}])}


def story_house(s) -> int:
    """An occupied house with a generator of its own, away from the map's edge (the story's)."""
    wb = s.world.b
    ok = (s.b_occ >= 3) & (wb["generator"] > 0) & (wb["x"] > 2000) & (wb["y"] > 2000) & \
        (wb["x"] < s.world.width - 2000) & (wb["y"] < s.world.height - 2000)
    return int(np.flatnonzero(ok)[0])


def story(s):
    # one dark night, no dogs: six of the dead 500-650 m east of a house whose generator is the
    # loudest thing for blocks. Follow zombie 0 from the sound to the door (zsim --trace-zombie 0)
    b = story_house(s)
    cx, cy = bxy(s, b)
    x, y = around(cx + 560.0, cy, 6, 60, 41)
    return {**DARK_TOWN, "sim.world.b.dogs": 0, **zpatch([{"x": x, "y": y}])}


def dog_building(s) -> int:
    dogs = np.flatnonzero((s.world.b["dogs"] > 0) & (s.world.b["x"] > 1500) & (s.world.b["y"] > 1500)
                          & (s.world.b["x"] < s.world.width - 3000))
    # one whose 7x7 neighbourhood holds no other dog's cell (so its own count is the one read)
    return int(dogs[0])


def znear(s):
    # one of the dead two sound cells east of a dog's house: outside the 3x3 (z_cnt3) but inside
    # the 7x7 (z_near). At tick 0 z_near is still z_cnt3 (nobody counted): no bark. The undead
    # stage's first full recount gives z_near its own count: the dog barks at tick 1. It walks
    # east (seeking a point 3 km off, too taken with it to turn for a barking dog) and is out of the
    # 7x7 within a few ticks: the barking stops.
    b = dog_building(s)
    cx, cy = bxy(s, b)
    return zpatch([{"x": [cx + 200.0], "y": [cy], "state": Z_SEEK, "tx": [cx + 3000.0], "ty": [cy], "interest": [50.0],
                    "lure_t": 0}])


def walls(s):
    # the dead standing on roofs (at building centres) and three people stopped on roofs
    wb = s.world.b
    bs = np.flatnonzero((wb["x"] > 1500) & (wb["y"] > 1500))[:30]
    x, y = [float(wb["x"][b]) for b in bs], [float(wb["y"][b]) for b in bs]
    out = list(np.flatnonzero((s.H.mode == M_INSIDE) & (s.H.b >= 0))[:3])
    p = {}
    for k, i in enumerate(out):
        b = int(bs[10 + k])
        p.update({f"sim.H.mode@[{i}]": M_WALK, f"sim.H.b@[{i}]": -1, f"sim.H.moving@[{i}]": False,
                  f"sim.H.x@[{i}]": float(wb["x"][b]), f"sim.H.y@[{i}]": float(wb["y"][b])})
    return {**p, **zpatch([{"x": x, "y": y}])}


def sparse(s):
    g = np.random.default_rng(21)
    n = min(1000, s.Z.cap)
    return zpatch([{"x": list(np.round(g.uniform(10, s.world.width - 10, n), 1)),
                    "y": list(np.round(g.uniform(10, s.world.height - 10, n), 1))}])


def crowded(s):
    b = occupied(s, 5)
    cx, cy = bxy(s, b)
    n = min(8000, s.Z.cap - 16)
    x, y = around(cx, cy, n, 1500, 22)
    return zpatch([{"x": x, "y": y}])


# how far from where it lost somebody one of the undead still looks for them, m
LOOKS_ABOUT_M = 150.0

# name: (sets, builder, ticks, expectations, maps (None = all))
SCENARIOS: dict[str, tuple] = {
    "silence": ([], silence, 24, [("breach", None), ("howl", None)], None),
    "lures": (COLLAPSE, lures, 24, [], None),
    "pursuit": (["run.start_hour=10"], pursuit, 6, [], None),
    "press_breach": ([], press_breach, 6, [("breach", [0]), ("brute_breach", [0])], None),
    "pressure": ([], pressure, 12, [("breach", None)], None),
    "howler": ([], howler, 13, [("howl", [0])], None),
    "inside": (COLLAPSE, inside, 24, [], None),
    "scent": (["zombies.scent_prob=0.5", "run.start_hour=10"], scent, 13, [], None),
    "hordes": ([], hordes, 73, [("horde_formed", [36]), ("horde_siege", [36])], None),
    "story": (COLLAPSE, story, 96, [("breach", "any")], {"small"}),
    "znear": ([], znear, 3, [("dog_warning", "any")], None),
    "znear_gone": ([], znear, 12, [("dog_warning", "any")], None),
    "moan": (["run.start_hour=10", "zombies.scent_prob=0"], moan, 3, [], None),
    "moan_none": (["run.start_hour=10", "zombies.scent_prob=0"], moan_none, 3, [], None),
    "pursuit_near": (["zombies.scent_prob=0", "run.start_hour=10"], pursuit_near, 3, [], None),
    "pursuit_far": (["zombies.scent_prob=0", "run.start_hour=10"], pursuit_far, 3, [], None),
    "pursuit_cue": (["zombies.scent_prob=0", "run.start_hour=10"] + COLLAPSE, pursuit_cue, 36, [], {"small"}),
    "entry": (["zombies.scent_prob=0", f"zombies.enter_rate_per_tick={ENTRY_CAP}"], entry, 6, [], None),
    "walls8": ([], walls, 9, [], {"east"}),
    "walls9": ([], walls, 10, [], {"east"}),
    "walls10": ([], walls, 11, [], {"east"}),
    "sparse": ([], sparse, 37, [], None),
    "crowded": ([], crowded, 37, [], None),
}


def inside_footprint(s, x, y) -> np.ndarray:
    """Points standing inside some building's footprint (the walls' own test)."""
    w = s.walls
    out = np.zeros(len(x), bool)
    _, idx = w.tree.query(np.column_stack([x, y]), k=3, distance_upper_bound=w.rmax)
    for col in range(idx.shape[1]):
        bi = idx[:, col]
        ok = bi < w.n
        b = np.where(ok, bi, 0)
        u, v = w._local(np.asarray(x, float), np.asarray(y, float), b)
        out |= ok & (w.hw[b] - np.abs(u) > 0) & (w.hd[b] - np.abs(v) > 0)
    return out


def checks(name: str, rep: dict, inp: Path, rs: Path) -> list[str]:
    """Scenario-specific checks on the Rust result (in addition to matching Python)."""
    _, a = ex.restore(str(inp))
    _, s = ex.restore(str(rs))
    Z = s.Z
    n = Z.n
    bad = []
    if s.z_near is s.z_cnt3 and any(r["stage"] == "undead" for r in rep.get("reports", [])):
        bad.append("z_near still aliases z_cnt3 after an undead stage")
    if name == "silence":
        if (Z.lure_t[:n] != -10**6).any():
            bad.append("silence: something lured the dead")
        if (Z.state[:n] == Z_PURSUE).any():
            bad.append("silence: a pursuit")
    if name == "lures":
        k = set(int(v) for v in Z.lure_k[:n][Z.lure_k[:n] >= 0])
        if s.SND["generator"] not in k:
            bad.append(f"lures: no generator lure (kinds {k})")
        # (moan pursuit has its own controlled scenarios: moan, moan_none)
    if name == "pursuit" and not ((Z.th[:n] >= 0) | (Z.state[:n] == Z_PURSUE)).any() \
            and not any("pursue" in c for r in rep.get("reports", []) for c in r["changes"]):
        bad.append("pursuit: no chase")
    if name == "press_breach":
        b = int(a.Z.tb[0])
        if int(a.b_hp[b]) > 1 or not s.b_breached[b]:
            bad.append("press_breach: no breach")
        held = int(s.b_hold_until[b]) >= s.tick       # someone held the door to the end
        if (s.Z.b[:n] == b).sum() == 0 and not held:
            bad.append("press_breach: nobody got in, and nobody held the door")
    if name == "pressure":
        b = int(a.Z.tb[0])
        if not s.b_hp[b] < a.b_hp[b]:
            bad.append("pressure: the active house took no damage")
        e = int(a.Z.tb[20])
        if not (Z.tb[15:30] != e).any():
            bad.append(f"pressure: nobody gave up on the silent empty house {e}")
    if name == "inside" and not (Z.floor[:4] > 0).any():
        bad.append("inside: nobody climbed")
    if name == "scent":
        if getattr(s, "b_scent_tick", None) is None or not (s.b_scent_tick >= 0).any():
            bad.append("scent: no scent recorded")
    if name.startswith("znear"):
        t = sorted(set(json.loads(e)["t"] for e in rep["events"] if '"k":"dog_warning"' in e))
        if not t or t[0] != 1:
            bad.append(f"{name}: dogs first warned at ticks {t} (1 expected: z_near is z_cnt3 at tick 0)")
    if name == "znear_gone":
        b = dog_building(a)
        c = s.sound.cells(np.array([s.world.b["x"][b]]), np.array([s.world.b["y"][b]]))[0]
        if s.z_near[c] > 0:
            bad.append("znear_gone: the dead still near the dog")
    if name.startswith("moan"):
        # the listener (zombie 0) against the crowd's centre
        mx, my = float(a.Z.x[1:a.Z.n].mean()), float(a.Z.y[1:a.Z.n].mean())
        d0 = float(np.hypot(a.Z.x[0] - mx, a.Z.y[0] - my))
        d1 = float(np.hypot(Z.x[0] - mx, Z.y[0] - my))
        dt = float(np.hypot(Z.tx[0] - mx, Z.ty[0] - my))
        if name == "moan":
            if not (Z.state[0] == Z_SEEK and Z.tb[0] == -1 and Z.lure_t[0] == a.Z.lure_t[0]
                    and dt < 200.0 and d1 < d0 - 50.0):
                bad.append(f"moan: the listener did not walk to the moan (state {int(Z.state[0])}, tb {int(Z.tb[0])}, "
                           f"lure_t {int(Z.lure_t[0])}, target {dt:.0f} m from the crowd, {d0:.0f} -> {d1:.0f} m)")
            if s.moan.level.max() <= 0:
                bad.append("moan: no moan field")
        else:
            if not (Z.state[0] == Z_IDLE and Z.x[0] == a.Z.x[0] and Z.y[0] == a.Z.y[0]
                    and Z.tx[0] == a.Z.tx[0] and Z.ty[0] == a.Z.ty[0]):
                bad.append(f"moan_none: the listener moved without a moan (state {int(Z.state[0])}, {d0:.0f} -> {d1:.0f} m)")
            if s.moan.level.max() > 0:
                bad.append("moan_none: a crowd of 15 moaned")
    if name.startswith("pursuit_"):
        p = int(a.Z.th[0])
        b = int(a.H.b[p])
        far = float(np.hypot(Z.x[0] - s.world.b["x"][b], Z.y[0] - s.world.b["y"][b]))
        # (it goes on a little the way they went, and looks about there: Phase 3G)
        near_goal = np.hypot(Z.tx[0] - a.Z.tx[0], Z.ty[0] - a.Z.ty[0]) < LOOKS_ABOUT_M
        if name == "pursuit_near" and not (Z.tb[0] == b and Z.state[0] in (Z_SEEK, Z_PRESS) and Z.th[0] == -1):
            bad.append(f"pursuit_near: did not follow its quarry in (tb {int(Z.tb[0])}, state {int(Z.state[0])})")
        if name == "pursuit_far" and not (Z.tb[0] == -1 and Z.th[0] == -1 and near_goal
                                          and far > PURSUIT_FAR_M - LOOKS_ABOUT_M):
            bad.append(f"pursuit_far: learned the hiding place, or went on too far (tb {int(Z.tb[0])}, "
                       f"{far:.0f} m from it)")
        if name == "pursuit_cue" and not (Z.tb[0] == b and Z.lure_k[0] == s.SND["generator"] and Z.lure_b[0] == b
                                          and Z.lure_t[0] >= PURSUIT_CUE_TICK):
            bad.append(f"pursuit_cue: not drawn to the house by its generator (tb {int(Z.tb[0])}, lure "
                       f"{int(Z.lure_k[0])} at {int(Z.lure_t[0])}, b {int(Z.lure_b[0])})")
    if name == "entry":
        b = int(a.Z.tb[0])
        st, bb = Z.state[:n], Z.b[:n]
        if ((st == Z_INSIDE) & (bb < 0)).any():
            bad.append("entry: INSIDE with b = -1")
        k = int(((st == Z_INSIDE) & (bb == b)).sum())
        if not 0 < k <= ENTRY_CAP * (s.tick - ENTRY_HOLD):
            bad.append(f"entry: {k} inside after {s.tick - ENTRY_HOLD} ticks of entry at {ENTRY_CAP} a tick")
        if not ((st == Z_IDLE) & (bb < 0) & (Z.tb[:n] < 0)).any():
            bad.append("entry: nobody gave up on the stale house")
    if name.startswith("walls"):
        out = Z.alive[:n] & (Z.b[:n] < 0) & ((Z.state[:n] == Z_IDLE) | (Z.state[:n] == Z_PRESS))
        roof = inside_footprint(s, Z.x[:n][out], Z.y[:n][out])
        sw = getattr(s, "_swept", None)
        if name == "walls8" and (not roof.any() or sw is not None):
            bad.append(f"walls8: expected the dead still on roofs before the sweep (on roofs {int(roof.sum())}, "
                       f"swept {sw is not None})")
        if name in ("walls9", "walls10"):
            # every one still inside a footprint was swept where it stands (pushed out of one
            # building into an overlapping one: the sweep's limit, the same in both engines)
            ids = np.flatnonzero(out)[roof]
            if sw is None or ((Z.x[ids] != sw[0][ids]) | (Z.y[ids] != sw[1][ids])).any():
                bad.append(f"{name}: {len(ids)} of the dead on roofs, not all swept there")
    return bad


def run(name: str, zsim: str, out: Path, map_: str, seed: int | None, python: bool = True) -> dict:
    sets, build, ticks, expect, maps = SCENARIOS[name]
    if seed is not None:
        # the expectations are written for the default seed's town (which house, which crowd); on
        # another seed the same patch can play out otherwise (a crowd breaks into houses before it
        # is counted twice), so only the exact match with Python is required there
        expect = []
    pre = f"{map_}-{name}"
    start = out / f"{pre}-start0.zsfx"
    args = [zsim, "start", "--config", c1.MAPS[map_], "-o", str(start)]
    for x in sets + ([f"run.seed={seed}"] if seed is not None else []):
        args += ["--set", x]
    c1.sh(args)
    _, s = ex.restore(str(start))
    patch = build(s)
    x = c1.run(name, zsim, out, map_, seed, {name: (sets, patch, ticks, expect)}, "undead", python)
    rep = json.loads((out / f"{pre}-reports.json").read_text())
    x["patch"] = {k: (v if not isinstance(v, list) or len(v) <= 8 else f"[{len(v)} values]") for k, v in patch.items()}
    x["misses"] += checks(name, rep, out / f"{pre}-input.zsfx", out / f"{pre}-rs.zsfx")
    x["ok"] = x["identical"] and x["events_same"] and not x["misses"]
    start.unlink(missing_ok=True)
    return x


def main(argv=None) -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--zsim", default=str(ROOT / "rust/target/release/zsim"))
    ap.add_argument("--out", required=True)
    ap.add_argument("--only", default="")
    ap.add_argument("--map", default="small", choices=sorted(c1.MAPS))
    ap.add_argument("--seed", type=int)
    ap.add_argument("--json")
    a = ap.parse_args(argv)
    out = Path(a.out).resolve()
    out.mkdir(parents=True, exist_ok=True)
    names = [x for x in a.only.split(",") if x] or [k for k, v in SCENARIOS.items() if v[4] is None or a.map in v[4]]
    res, ok = [], True
    for n in names:
        x = run(n, a.zsim, out, a.map, a.seed)
        ok &= x["ok"]
        print(f"{'ok  ' if x['ok'] else 'FAIL'} {n:13s} ticks {x['ticks']:3d}  events {x['events_rs']:4d}  "
              f"{'identical' if x['identical'] else 'DIFFERENT: ' + x['compare']}  "
              f"py {x['python_s']:.1f}s rs {x['rust_step_s']:.2f}s ({x['rust_per_tick_ms']:.1f} ms/tick)  "
              f"{{{', '.join(f'{k}: {len(v)}' for k, v in x['kinds'].items())}}}  {'; '.join(x['misses'])}", flush=True)
        res.append(x)
    if a.json:
        Path(a.json).write_text(json.dumps(res, indent=1))
    return 0 if ok else 1


if __name__ == "__main__":
    raise SystemExit(main())
