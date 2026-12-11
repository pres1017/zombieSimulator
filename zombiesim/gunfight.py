"""The living against the living: a raid met at the door, a sentry and a stranger, two men settling it.

The same dice as a fight with the dead (body.py), aimed at people: d100 to hit (their skill, the
range, the light, shooting at a window), where it lands (people shoot center mass; only the very good
aim higher), d100 + penetration against what they have on there (a vest), and the weapon's damage on
that part (Wounds.strike). A head or torso wound past the worst is death; a bad one puts them down,
out of the fight, to live or die of it later (their wounds go on from there: infection, necrosis).

A skirmish closes from where it starts: while they are apart only guns speak, a round for every
~40 m; up close, everyone fights with what's in their hands. A side breaks when it has lost half its
people, or its leader; anyone without much nerve who takes a hit runs.
"""
from __future__ import annotations

from .body import HEAD, TORSO
from .constants import D_HUMAN


class _Fighter:
    __slots__ = ("i", "w", "skill", "mag", "reloading", "shots", "out", "fired", "side")

    def __init__(self, sim, i: int, side: int, close: bool):
        H, A = sim.H, sim.arms
        self.i = i
        self.side = side
        self.out = False
        self.fired = 0
        self.reloading = 0
        self.pick(sim, close)

    def pick(self, sim, close: bool) -> None:
        H, A = sim.H, sim.arms
        i = self.i
        if H.gun[i] > 0 and H.ammo[i] > 0:
            self.w = A.gun(int(H.gun[i]))
            self.skill = float(H.firearm[i])
            self.shots = self.w.shots + (int(self.skill // self.w.per_skill) if self.w.per_skill > 0 else 0)
            self.mag = min(self.w.mag or 999, int(H.ammo[i]))
        else:
            self.w = A.melee(int(H.melee_w[i]))
            self.skill = float(H.melee[i])
            self.shots = 1
            self.mag = 0


def exchange(sim, a: int, v: int, n: int, d: float = 2.0, cover: float = 1.0, lethal: bool = True) -> str:
    """a gets n attacks at v (a fight already decided, played out on the body). Returns v's worst state.
    Not `lethal`: it marks them, it doesn't decide the fight."""
    H, A, rng = sim.H, sim.arms, sim.rng
    f = _Fighter(sim, a, 0, d <= 30)
    worst = ""
    for _ in range(n):
        if not H.alive[v]:
            break
        if f.w.gun:
            if H.ammo[a] <= 0:
                f.pick(sim, True)
            else:
                H.ammo[a] -= 1
                sim.fired("people")
        st = _attack(sim, f, v, d, cover, lethal=lethal)
        if st == "dead":
            return "dead"
        if st and not worst:
            worst = st
    return worst


def _attack(sim, f: _Fighter, v: int, d: float, cover: float = 1.0, indoors: bool = False, lethal: bool = True) -> str:
    """One shot or blow from f at v. Returns '', 'hit', 'maimed', 'down' or 'dead'."""
    H, A, rng = sim.H, sim.arms, sim.rng
    w = f.w
    if not w.gun and d > 3.0:
        return ""
    p = A.to_hit(w, f.skill, d, close_quarters=indoors) * cover
    if sim.is_night and d > 20:
        p *= 0.5
    steady_aim = 1.0
    if w.gun and A.nerves:
        hm, steady_aim = A.steady(H, f.i)
        p *= hm
    elif float(H.fear[f.i]) > 6:
        p *= 0.8
    if rng.random() >= p:
        return ""
    aim = max(0.0, (f.skill - 7.0) * 0.04) * steady_aim if w.gun else 0.05
    part = A.locate(rng, aim)
    if not A.through(rng, A.pen_at(w, d), A.h_armor_of(H, v, part)):
        return "hit"                    # the vest stopped it: a cracked rib and a bruise
    dmg = A.damage(rng, w)
    if not lethal and part in (HEAD, TORSO):
        dmg = min(dmg, max(0.0, (0.9 - float(H.part[v, part])) * A.h_part_max(H, v, part)))
    st = sim.wounds.strike(v, part, dmg)
    if st == "dead":
        sim.kill(v, D_HUMAN)
    return st or "hit"


def skirmish(sim, side_a: list, side_b: list, d0: float = 0.0, b: int = -1, a_cover: float = 1.0,
             b_cover: float = 1.0, max_rounds: int = 8, leaders=(-1, -1)) -> dict:
    """side_a against side_b, starting d0 m apart (side_a closing on side_b, who may be behind walls:
    `b_cover` is what the walls leave of side_a's odds of hitting them). Returns who died, who went
    down, who was hit, who broke, and the shots fired."""
    H, rng = sim.H, sim.rng
    a = [_Fighter(sim, i, 0, d0 <= 30) for i in side_a if H.alive[i]]
    bb = [_Fighter(sim, i, 1, d0 <= 30) for i in side_b if H.alive[i]]
    n0 = (len(a), len(bb))
    res = {"dead": [], "down": [], "hit": [], "ran": [], "broke": None, "shots": 0, "rounds": 0}
    d = float(d0)
    close_per_round = float((sim.cfg.get("arms") or {}).get("close_m_per_round", 40.0))
    indoors = b >= 0 and d0 <= 5.0
    for rnd in range(max_rounds):
        res["rounds"] = rnd + 1
        fighters = [f for f in a + bb if not f.out and H.alive[f.i]]
        rng.shuffle(fighters)
        for f in fighters:
            if f.out or not H.alive[f.i]:
                continue
            foes = [g for g in (bb if f.side == 0 else a) if not g.out and H.alive[g.i]]
            if not foes:
                break
            if f.w.gun and f.reloading > 0:
                f.reloading -= 1
                continue
            cover = b_cover if f.side == 0 else a_cover
            for _ in range(f.shots):
                foes = [g for g in foes if not g.out and H.alive[g.i]]
                if not foes:
                    break
                if f.w.gun:
                    if H.ammo[f.i] <= 0:
                        f.pick(sim, d <= 3)
                        break
                    if f.mag <= 0:
                        f.mag = min(f.w.mag or 999, int(H.ammo[f.i]))
                        f.reloading = max(0, f.w.reload - 1)
                        break
                    H.ammo[f.i] -= 1
                    sim.fired("people")
                    f.mag -= 1
                    f.fired += 1
                    res["shots"] += 1
                g = foes[int(rng.integers(len(foes)))]
                st = _attack(sim, f, g.i, d, cover, indoors)
                if not st:
                    continue
                if st == "dead":
                    g.out = True
                    res["dead"].append(g.i)
                elif st == "down":
                    g.out = True
                    res["down"].append(g.i)
                else:
                    res["hit"].append(g.i)
                    if H.nerve_eff(g.i) < 4.5 or st == "maimed":
                        g.out = True
                        res["ran"].append(g.i)
        # does a side break
        for k, side in ((0, a), (1, bb)):
            lost = sum(1 for f in side if f.out or not H.alive[f.i])
            ldr = leaders[k]
            lead_down = ldr >= 0 and any(f.i == ldr and (f.out or not H.alive[f.i]) for f in side)
            if side and (lost * 2 >= len(side) or lead_down) and rng.random() < 0.7:
                res["broke"] = "a" if k == 0 else "b"
                break
        if res["broke"] or not any(not f.out for f in a) or not any(not f.out for f in bb):
            break
        d = max(2.0, d - close_per_round)
        if d < 15.0:
            d = 2.0                     # through the door, hand to hand
    if res["broke"] is None:
        if not any(not f.out and H.alive[f.i] for f in a):
            res["broke"] = "a"
        elif not any(not f.out and H.alive[f.i] for f in bb):
            res["broke"] = "b"
    res["fired"] = [f.i for f in a + bb if f.fired]
    res["n"] = n0
    return res
