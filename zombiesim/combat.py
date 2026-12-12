"""Encounters between the living and the dead, fought out in a few short rounds.

A fight is everyone in the scene against all the dead in it: outdoors, the
people within contact range of the same zombies (and anyone standing with them);
indoors, everyone on the floor. Each tick of contact is ROUNDS rounds. In each:

  1. Everyone fighting attacks, with the dice in body.py: d100 to hit (their
     skill with what's in their hands, the dark, their nerve, a long gun in close),
     where it lands (people who know to go for the head aim there), d100 plus the
     weapon's penetration against the armor on that part, and the weapon's damage
     off that part. A destroyed head or torso puts it down; a destroyed leg leaves
     it crawling; a destroyed arm loosens its grip. A round or a blunt blow that
     doesn't get through still rocks an ordinary one back (it loses its next lunge).
     Guns fire so many shots a round from a magazine and lose a round reloading.
     People who have never faced one don't go for the head.
  2. Every zombie still standing and not staggered lunges at someone: the people
     not fighting first (the asleep, the slow, the children), the fighters after.
     A lunge that lands is a grab; a free fighter next to them may pull it off;
     otherwise it bites or scratches (a bite nearly always carries it, a scratch
     about half the time, and a scratch goes bad more often). Three or more on one
     person at once can kill outright.

Before contact, out in the open, the armed shoot at the dead coming for them
(approach()): a round of fire for every ~40 m they still have to cover, with
each gun's range penalties.

A brute's armor is over 100: hands never get through, a pistol now and then, a
rifle or a shotgun most of the time. It takes a team: the steady and the
well-armed turn their fire on it, people hanging off it keep its teeth off
whoever it has, two or more together can drag one off someone, and people only
break and run at the sight of one when they are alone or unarmed.

The strain sets how hard they are to put down (encounter.zombie_toughness: their
armor and how much each part takes) and how hard they go for you
(encounter.bite_mult); rot takes the edge off both.
"""
from __future__ import annotations

import math
from bisect import bisect_left, bisect_right

import numpy as np

from .body import HEAD, LARM, LEGS, RARM, TORSO
from .constants import (A_APPROACH, A_FIGHT, A_FLEE, A_FREEZE, A_GUARD, A_HELP, A_HIDE, A_ROUTINE, D_KILLED,
                        M_INSIDE, M_VEHICLE, M_WALK, V_MOVING, Z_CONTAINED, Z_INSIDE, Z_PURSUE)
from .specials import BRUTE, HOWLER, LURKER, NAMES as SP_NAMES
from .zombies import vigor as zvigor


class ZombieIndex:
    """Outdoor zombies sorted by sound-grid cell, built lazily once per tick."""

    def __init__(self, sim):
        Z = sim.Z
        f = sim.sound
        n = Z.n
        self.ids = np.flatnonzero(Z.alive[:n] & (Z.b[:n] < 0) & (Z.state[:n] != Z_CONTAINED))
        cells = f.cells(Z.x[self.ids], Z.y[self.ids])
        order = np.argsort(cells, kind="stable")
        self.ids = self.ids[order]
        self.cells = cells[order]
        self.f = f
        self.cl = self.cells.tolist()     # plain list: bisect on it is far cheaper than np.searchsorted per call

    def near(self, x: float, y: float) -> np.ndarray:
        f = self.f
        cx, cy = int(x / f.cell), int(y / f.cell)
        out = []
        for dy in (-1, 0, 1):
            yy = cy + dy
            if yy < 0 or yy >= f.ny:
                continue
            lo_c = yy * f.nx + max(0, cx - 1)
            hi_c = yy * f.nx + min(f.nx - 1, cx + 1)
            lo = bisect_left(self.cl, lo_c)
            hi = bisect_right(self.cl, hi_c, lo)
            if hi > lo:
                out.append(self.ids[lo:hi])
        return np.concatenate(out) if out else np.zeros(0, np.int64)


ROUNDS = 4
BRUTE_LUNGE = 0.25          # the least chance, per round, that a brute gets hold of whoever it goes for


def encounters(sim) -> None:
    H, Z = sim.H, sim.Z
    cfg = sim.cfg.encounter
    Z.bites_this_tick[:Z.n] = 0
    used = sim.scratch_used
    used_list = []
    in_fight = set()
    reach = float(cfg.get("approach_m", 150.0))
    stealth_on = sim.stealth.on

    # ------------------------------------------------------------ outdoors
    vis = sim.visible_humans()
    if len(vis):
        cnt3 = sim.z_cnt3
        cells = sim.sound.cells(H.x[vis], H.y[vis])
        cand = vis[cnt3[cells] > 0]
        if len(cand):
            zi = ZombieIndex(sim)
            sim.rng.shuffle(cand)
            # who else is standing nearby: people in the same cell can join a fight
            by_cell = {}
            for i, c in zip(vis.tolist(), cells.tolist()):
                by_cell.setdefault(c, []).append(i)
            for i in cand:
                i = int(i)
                if not H.alive[i] or H.b[i] >= 0 or i in in_fight:
                    continue
                zs = zi.near(float(H.x[i]), float(H.y[i]))
                if len(zs) == 0:
                    continue
                zs = zs[Z.alive[zs] & ~used[zs]]
                d = np.hypot(Z.x[zs] - H.x[i], Z.y[zs] - H.y[i])
                close = zs[d <= cfg.contact_m]
                # the people with them: within twice contact range, on foot, not already in a fight
                c = int(sim.sound.cells(H.x[i:i + 1], H.y[i:i + 1])[0])
                side = [i]
                for q in by_cell.get(c, ()):
                    if q != i and q not in in_fight and H.alive[q] and H.b[q] < 0 and \
                            math.hypot(float(H.x[q] - H.x[i]), float(H.y[q] - H.y[i])) <= 2 * cfg.contact_m:
                        side.append(q)
                # moving carefully, they may get past the undead that haven't seen them (stealth.py)
                slipped = 0
                if stealth_on:
                    zs, d, slipped = _unseen(sim, side, zs, d, float(cfg.contact_m))
                    if slipped:
                        close = zs[d <= cfg.contact_m]
                        if len(zs) == 0:
                            sim.stealth.slipped(i, slipped)
                            continue
                # one or two of the slow undead, and someone careful and able simply walks away (stealth.evade)
                if stealth_on and len(close):
                    if sim.stealth.break_away(side, zs[d <= 2 * cfg.contact_m]):
                        in_fight.update(side)
                        continue
                # the dead coming at them across open ground: the armed get to shoot first
                far = (d > cfg.contact_m) & (d <= reach)
                if far.any():
                    coming = zs[far]
                    after = (Z.th[coming] >= 0) & np.isin(Z.th[coming], side) | (Z.state[coming] == Z_PURSUE)
                    if after.any() or len(close):
                        approach(sim, side, coming, d[far])
                        if len(close) == 0:
                            in_fight.update(side)
                            continue
                close = close[Z.alive[close]]
                nm = zs[(d > cfg.contact_m) & (d <= sim.cfg.story.near_miss_m + cfg.contact_m)]
                if len(close) == 0:
                    if slipped:
                        sim.stealth.slipped(i, slipped)
                    elif len(nm) and H.aware[i]:
                        sim.near_miss(i, len(nm))
                    continue
                close = close[: cfg.max_attackers * len(side)]
                used[close] = True
                used_list.append(close)
                in_fight.update(side)
                fight(sim, side, close, indoors=False)

    # ------------------------------------------------------------ indoors, per floor
    n = Z.n
    zin = np.flatnonzero(Z.alive[:n] & (Z.b[:n] >= 0) & (Z.state[:n] == Z_INSIDE))
    if len(zin):
        zb = Z.b[zin]
        occ = sim.b_occ[zb] > 0
        zin = zin[occ]
        if len(zin):
            keys = Z.b[zin].astype(np.int64) * 8 + Z.floor[zin]
            order = np.argsort(keys, kind="stable")
            zin, keys = zin[order], keys[order]
            uk, start = np.unique(keys, return_index=True)
            ends = np.append(start[1:], len(keys))
            for k, s, e in zip(uk, start, ends):
                b, fl = int(k // 8), int(k % 8)
                people = [p for p in sim.people_in(b, fl) if p not in in_fight]
                if not people:
                    continue
                zs = zin[s:e]
                zs = zs[Z.alive[zs]][: cfg.max_attackers * len(people)]
                if len(zs):
                    in_fight.update(people)
                    fight(sim, people, zs, indoors=True)
    for u in used_list:
        used[u] = False


def resolve(sim, i: int, attackers: np.ndarray, indoors: bool) -> None:
    """One person and the dead on them (stepping out of a door, a car, a turn in the room)."""
    fight(sim, [int(i)], attackers, indoors)


class Target:
    """The dice against one of the dead: its armor and how much each part can take, worked out once."""
    __slots__ = ("z", "brute", "armor", "cap", "out")

    def __init__(self, sim, z: int, tough: float):
        A, Z = sim.arms, sim.Z
        self.z = z
        self.brute = int(Z.kind[z]) == BRUTE
        self.armor = [A.z_armor_of(Z, z, k, self.brute, tough) for k in range(6)]
        self.cap = [A.z_part_max(Z, z, k, self.brute, tough) for k in range(6)]
        self.out = [float(Z.dmg[z, k]) >= self.cap[k] for k in range(6)]

    def arms_gone(self) -> int:
        return int(self.out[LARM]) + int(self.out[RARM])


def strike(sim, t: Target, w, aim: float, pen: float, dmg_mult: float = 1.0):
    """A hit has landed on t. Returns (down, staggered, crippled, through)."""
    A, Z, rng = sim.arms, sim.Z, sim.rng
    z = t.z
    down = stag = crip = through = False
    for j in range(max(1, w.spread)):
        part = A.locate(rng, aim if j == 0 else 0.0)
        if not A.through(rng, pen, t.armor[part]):
            # it doesn't get through: a round or a blunt blow still rocks an ordinary one back
            if (w.gun or w.blunt) and (not t.brute or w.knock):
                stag = True
            continue
        through = True
        dmg = A.damage(rng, w) * dmg_mult * (1.0 if j == 0 else 0.5)
        Z.dmg[z, part] += dmg
        if not t.brute or w.knock:
            stag = True
        if not t.out[part] and float(Z.dmg[z, part]) >= t.cap[part]:
            t.out[part] = True
            if part == HEAD or (part == TORSO and A.torso_downs):
                down = True
            elif part == TORSO:
                crip = True             # the spine gone: it drags itself on, still biting
            elif part in LEGS:
                crip = True
    return down, stag, crip, through


def _unseen(sim, side: list, zs: np.ndarray, d: np.ndarray, contact: float):
    """Stealth: if everyone in `side` is moving carefully, the undead within contact range that aren't
    already after them may not notice them at all (stealth.notices, with the side's worst multiplier:
    company counts against them). Returns the undead left, their distances, and how many missed them."""
    st = sim.stealth
    sd = np.asarray(side)
    if not st.careful(sd).all():
        return zs, d, 0
    Z = sim.Z
    m = float(st.mult(sd, company=np.full(len(sd), len(sd) - 1)).max())
    near = d <= contact
    if not near.any() or int(near.sum()) >= int(st.cfg.get("crowd_n", 5)):
        return zs, d, 0                          # a crowd that close: some of them see you
    after = np.isin(Z.th[zs], sd) & (Z.state[zs] == Z_PURSUE)
    cand = near & ~after
    if not cand.any():
        return zs, d, 0
    sees = st.notices(d[cand], np.full(int(cand.sum()), contact * m), np.ones(int(cand.sum()), bool))
    miss = np.flatnonzero(cand)[~sees]
    if len(miss) == 0:
        return zs, d, 0
    keep = np.ones(len(zs), bool)
    keep[miss] = False
    return zs[keep], d[keep], len(miss)


def put_down(sim, zs: list, by: dict, shooters: list, in_b: int = -1) -> None:
    """The dead in zs are down for good: count them, and close a special's story."""
    Z = sim.Z
    if not zs:
        return
    Z.alive[np.array(zs)] = False
    sim.counters["zombies_destroyed"] += len(zs)
    for z in zs:
        if z in sim.specials.rec:
            sim.specials.down(z, list(dict.fromkeys(by.get(z, []))), len(shooters), in_b)


def approach(sim, people: list, zs: np.ndarray, dist: np.ndarray) -> None:
    """The dead are coming across open ground: whoever has a gun and the nerve shoots while they
    close, a round of fire for every ~40 m they still have to cover (fewer at night, and not past
    what they can see). The rest are met up close."""
    H, Z = sim.H, sim.Z
    A = sim.arms
    rng = sim.rng
    cfg = sim.cfg.encounter
    see = float(cfg.get("approach_see_night_m", 40.0)) if sim.is_night else 1e9
    shooters = []
    for i in people:
        if not (H.alive[i] and H.gun[i] > 0 and H.ammo[i] > 0 and H.aware[i] and not H.asleep[i]):
            continue
        if H.action[i] in (A_HIDE, A_FREEZE) or H.nerve_eff(i) < 4.5:
            continue
        w = A.gun(int(H.gun[i]))
        if w is not None:
            shooters.append((i, w))
    if not shooters:
        return
    tough = float(cfg.get("zombie_toughness", 1.0))
    order = np.argsort(dist)
    zs, dist = zs[order], dist[order]
    targets = {}
    down, by, fired, got = [], {}, set(), {}
    n_shot, n_thr = {}, {}                    # for the combat log: shots and hits that got through, per shooter
    per_round = float(cfg.get("approach_m_per_round", 40.0))
    known = sim.alert_tick >= 0 and sim.tick - sim.alert_tick > 24
    kn = sim.know if sim.know.on else None
    for i, w in shooters:
        if kn is not None:
            known = kn.head(i)
        fa = float(H.firearm[i])
        shaky, steady_aim = A.steady(H, i) if A.nerves else (0.8 if float(H.fear[i]) > 6 else 1.0, 1.0)
        arms_out = sim.wounds.limbs_out(i)[0]
        mag = min(w.mag or 999, int(H.ammo[i]))
        for k in range(len(zs)):
            z = int(zs[k])
            d = float(dist[k])
            if not Z.alive[z] or z in down or d > min(see, w.max_m):
                continue
            aim = A.aim(w, fa, 1.0 if known else 0.3, d, sim.is_night) * steady_aim
            rounds = max(1, min(4, int((d - float(cfg.contact_m)) / per_round) + 1))
            p_hit = A.to_hit(w, fa, d) * shaky * (1.0 - 0.3 * arms_out)
            t = targets.get(z) or targets.setdefault(z, Target(sim, z, tough))
            shots = w.shots + (int(fa // w.per_skill) if w.per_skill > 0 else 0)
            for _r in range(rounds):
                for _s in range(shots):
                    if H.ammo[i] <= 0 or mag <= 0:
                        break
                    H.ammo[i] -= 1
                    sim.fired("approach")
                    mag -= 1
                    fired.add(i)
                    n_shot[i] = n_shot.get(i, 0) + 1
                    if rng.random() < p_hit:
                        dn, _st, crip, thr = strike(sim, t, w, aim, A.pen_at(w, d))
                        if thr:
                            by.setdefault(z, []).append(i)
                            n_thr[i] = n_thr.get(i, 0) + 1
                        if crip and not Z.crawl[z]:
                            Z.crawl[z] = True
                            sim.counters["crippled"] = sim.counters.get("crippled", 0) + 1
                        if dn:
                            down.append(z)
                            got[i] = got.get(i, 0) + 1
                            break
                if z in down or mag <= 0 or H.ammo[i] <= 0:
                    break
            if mag <= 0 or H.ammo[i] <= 0:
                break
    for i in fired:
        sim.gunshot(float(H.x[i]), float(H.y[i]), int(H.b[i]), who=i)
    put_down(sim, down, by, list(fired))
    for i, k in got.items():
        H.kills[i] += k
        H.recent_kills[i] += k
        sim.on_zombies_destroyed(i, [0] * k)
    if fired:
        guns = {i: w.name for i, w in shooters}
        sim.log.ev("combat", ph="shoot", people=sorted(fired),
                   p=[[i, guns[i], n_shot.get(i, 0), n_thr.get(i, 0), got.get(i, 0), None, int(H.gear[i]) or None]
                      for i in sorted(fired)],
                   z=[[z, SP_NAMES[int(Z.kind[z])] if int(Z.kind[z]) else None, "down" if z in down else
                       ("crippled" if Z.crawl[z] else None), sorted(set(by.get(z, []))) or None, None, int(Z.gear[z]) or None] for z in targets],
                   night=bool(sim.is_night) or None, x=round(float(H.x[people[0]])), y=round(float(H.y[people[0]])))
    if down and (len(down) >= 3 or any(int(Z.kind[z]) for z in down)):
        sim.log.ev("held_off", people=[int(p) for p in people][:8], down=len(down), n=len(zs),
                   shots=None, x=round(float(H.x[people[0]])), y=round(float(H.y[people[0]])))


class _Side:
    """One person in a fight: what they do and how well, worked out once."""
    __slots__ = ("i", "fights", "gun", "w", "shots", "p_hit", "aim", "p_lunge", "pull", "out", "kills",
                 "was_aware", "awake", "fired", "focus", "mag", "reloading", "skill", "dark", "shaky", "arms_out",
                 "hits", "how", "used")

    def __init__(self, sim, i: int, vig: float):
        H = sim.H
        cfg = sim.cfg.encounter
        self.i = i
        act = int(H.action[i])
        nerve = H.nerve_eff(i)
        self.awake = not H.asleep[i]
        H.asleep[i] = False
        self.was_aware = bool(H.aware[i])
        fights = act in (A_FIGHT, A_GUARD, A_APPROACH) or (self.awake and self.was_aware and nerve >= 5
                                                            and act not in (A_HIDE, A_FREEZE, A_FLEE))
        if H.dependent[i] or not H.mobile[i]:
            fights = False
        # people who have never faced one try to restrain it, or shoot it in the chest;
        # after living through one (or a day of everyone knowing) they go for the head
        kn = sim.know if sim.know.on else None
        known = kn.head(i) if kn is not None else (sim.alert_tick >= 0 and sim.tick - sim.alert_tick > 24)
        self.skill = 1.0 if known else min(1.0, cfg.first_contact_kill_mult + 0.2 * float(H.threats_survived[i]))
        self.shaky = 0.8 if float(H.fear[i]) > 6 else 1.0
        self.dark = 0.75 if sim.is_night else 1.0
        self.arms_out = sim.wounds.limbs_out(i)[0]
        self.gun = fights and H.gun[i] > 0 and H.ammo[i] > 0
        self.fights = fights and self.skill >= 0.5 or self.gun
        self.arm(sim)
        # who turns on the brute when there is one: the steady, and anyone holding a heavy gun
        self.focus = nerve >= 5 or (self.gun and self.w.pen >= 50)
        self.kills = 0
        self.fired = 0
        self.hits = 0                 # blows and rounds that got through (the combat log)
        self.how = ""                 # how it ended for them (the combat log)
        self.used = self.w.name if self.fights else None
        self.reloading = 0
        self.out = False
        me = float(H.melee[i])
        # how likely a lunge at them lands: the same situations as always, per round now
        if not self.awake:
            p = cfg.bite_asleep
        elif H.mode[i] == M_VEHICLE and sim.V.state[H.veh[i]] == V_MOVING:
            p = cfg.bite_vehicle
        elif H.mode[i] == M_VEHICLE:
            p = cfg.bite_vehicle * 3
        elif not self.was_aware:
            p = cfg.bite_unaware
        elif self.fights:
            p = cfg.bite_fight * (1.35 - me / 12)
        elif act == A_FLEE or H.mode[i] == M_WALK:
            p = cfg.bite_flee * (1.45 - float(H.fitness[i]) / 9)
        elif act in (A_HIDE, A_FREEZE):
            p = cfg.bite_flee * 1.6 if act == A_FREEZE else cfg.bite_flee
        else:
            p = cfg.bite_flee * 1.2
        if not H.mobile[i] or H.dependent[i]:
            p = max(p, 0.5)
        if kn is not None:
            if act == A_APPROACH:
                p = max(p, float(sim.cfg.know.restrain_bite))     # arms around one, trying to hold it down
            if kn.frail()[i]:
                p *= float(sim.cfg.know.frail_mult)
        p *= float(cfg.get("bite_mult", 1.0)) * vig
        # weeks of it: they keep something between them and it, never turn their back in a doorway, don't let it
        # get a hand on them. Not when asleep, or caught unaware.
        k = float(cfg.get("seasoned_k", 0.0))
        if k > 0 and self.awake and self.was_aware and H.aware_tick[i] >= 0:
            days = min(float(cfg.get("seasoned_cap_days", 60)), (sim.tick - int(H.aware_tick[i])) / sim.ticks_per_day)
            p /= 1.0 + k * days / 10.0
        p = min(0.95, max(0.01, p))
        self.p_lunge = 1.0 - (1.0 - p) ** (1.0 / ROUNDS)
        # a free fighter beside them pulls one off: strength and nerve
        self.pull = min(0.6, 0.08 + 0.04 * me + 0.02 * float(H.fitness[i])) if self.fights else 0.0
        if self.arms_out:
            self.pull *= 0.5 ** self.arms_out

    def arm(self, sim) -> None:
        """What's in their hands, and how well they use it up close."""
        H, A = sim.H, sim.arms
        i = self.i
        if self.gun:
            self.w = A.gun(int(H.gun[i]))
            sk = float(H.firearm[i])
            self.shots = self.w.shots + (int(sk // self.w.per_skill) if self.w.per_skill > 0 else 0)
            self.mag = min(self.w.mag or 999, int(H.ammo[i]))
        else:
            # the unaware fight with whatever is in their hands: nothing
            self.w = A.melee(int(H.melee_w[i]) if self.was_aware else 0)
            sk = float(H.melee[i])
            self.shots = 1
            self.mag = 0
        shaky, steady_aim = self.shaky, 1.0
        if self.gun and A.nerves:                 # a gun in shaking hands (arms.nerves)
            shaky, steady_aim = A.steady(H, i)
        self.p_hit = A.to_hit(self.w, sk, 0.0, close_quarters=True) * self.dark * shaky * (1.0 - 0.3 * self.arms_out)
        self.aim = A.aim(self.w, sk, self.skill, 0.0, sim.is_night) * steady_aim


def fight(sim, people: list, attackers: np.ndarray, indoors: bool) -> None:
    H, Z = sim.H, sim.Z
    cfg = sim.cfg.encounter
    rng = sim.rng
    people = [int(p) for p in people if H.alive[p]]
    zs = [int(z) for z in attackers if Z.alive[z]]
    if not people or not zs:
        return
    if indoors and sim.interiors.on:
        sim.interiors.gather(people, zs)
    za = np.array(zs)
    vig_all = zvigor(Z, za)
    vig = float(vig_all.mean())
    tough = float(cfg.get("zombie_toughness", 1.0))
    sides = [_Side(sim, p, vig) for p in people]
    # those who fight go first; the rest are who the dead reach first
    sides.sort(key=lambda s: (not s.fights, -float(H.melee[s.i])))
    tg = {z: Target(sim, z, tough) for z in zs}
    gone = set()                                  # put down in this fight
    kind = {z: int(Z.kind[z]) for z in zs}
    brutes = [z for z in zs if kind[z] == BRUTE]
    hit_by = {}                                   # special -> who got through to it
    broke = []
    if brutes:
        # the sight of one: people without much nerve drop what they're doing and run, unless they have
        # a gun in their hands and people beside them
        company = sum(1 for s in sides if s.fights) >= 3
        for s in sides:
            ne = H.nerve_eff(s.i)
            if not s.fights or ne >= 6.5:
                continue
            p_break = (0.15 if company and s.gun else 0.5) + (0.2 if ne < 4 else 0.0)
            if rng.random() < p_break:
                s.fights = s.gun = False
                s.p_lunge = min(0.9, s.p_lunge * 1.3)
                broke.append(s.i)
    focus_p = float(cfg.get("focus_brute", 0.75))
    brute_pin = float(cfg.get("brute_pin", 0.3))
    bite_share = float(cfg.get("bite_share", 0.6))
    on_brute = {}

    def pick(s, standing):
        if brutes and s.focus:
            bs = [z for z in standing if kind[z] == BRUTE]
            if bs and rng.random() < focus_p:
                return bs[0]
        return standing[int(rng.integers(len(standing)))]
    staggered = set()
    crippled = set()
    bitten, scratched, killed = [], [], []
    got_hold = {}                                 # one of the dead -> who it got hold of (the combat log)
    for _round in range(ROUNDS):
        standing = [z for z in zs if z not in gone]
        if not standing:
            break
        # ---- the living attack
        # hand to hand: everyone picks who to go for first, so the ones on the same brute can help each other
        swing_at = {}
        for s in sides:
            if not s.out and s.fights and not s.gun and standing:
                swing_at[s.i] = pick(s, standing)
        on_brute = {}
        for z in swing_at.values():
            if kind[z] == BRUTE:
                on_brute[z] = on_brute.get(z, 0) + 1
        for s in sides:
            if s.out or not s.fights:
                continue
            if s.gun and s.reloading > 0:
                s.reloading -= 1                # thumbing rounds in while they come
                continue
            for _shot in range(s.shots):
                standing = [z for z in zs if z not in gone]
                if not standing:
                    break
                if s.gun:
                    if H.ammo[s.i] <= 0:
                        s.gun = False           # dry: club them with it, or whatever's to hand
                        s.arm(sim)
                        break
                    if s.mag <= 0:
                        s.mag = min(s.w.mag or 999, int(H.ammo[s.i]))
                        s.reloading = max(0, s.w.reload - 1)
                        break
                    z = pick(s, standing)
                    H.ammo[s.i] -= 1
                    sim.fired("close")
                    s.mag -= 1
                    s.fired += 1
                else:
                    z = swing_at.get(s.i, -1)
                    if z < 0 or z in gone:
                        z = pick(s, standing)
                if rng.random() >= s.p_hit:
                    continue
                dn, st, crip, thr = strike(sim, tg[z], s.w, s.aim, s.w.pen)
                if thr:
                    hit_by.setdefault(z, []).append(s.i)
                    s.hits += 1
                if st:
                    staggered.add(z)
                if crip:
                    crippled.add(z)
                if dn:
                    gone.add(z)
                    s.kills += 1
        # ---- the dead attack
        standing = [z for z in zs if z not in gone and z not in staggered]
        staggered.clear()
        targets = [s for s in sides if not s.out]
        if not standing or not targets:
            continue
        # the dead go for whoever is easiest to reach first, then spread out over the rest
        targets.sort(key=lambda s: -s.p_lunge)
        on = {}
        for k, z in enumerate(standing):
            on.setdefault(targets[k % len(targets)].i, []).append(z)
        for s in targets:
            def lunge(z):
                p = s.p_lunge
                if Z.crawl[z] or z in crippled:
                    p *= 0.6                    # from the floor: ankles, if you're careless
                ag = tg[z].arms_gone()
                if ag:
                    p *= 1.0 - 0.3 * ag         # fewer hands to get hold of you with
                if kind[z] == BRUTE:
                    p = max(p * 1.5, BRUTE_LUNGE)  # skill doesn't keep it off you...
                    if on_brute.get(z, 0) >= 2:    # ...but several people hanging off it do
                        p *= max(0.3, 1.0 - brute_pin * (on_brute[z] - 1))
                elif kind[z] == LURKER and _round == 0:
                    p *= 3.0                    # nobody saw it there
                return rng.random() < min(0.9, p)
            grabs = [z for z in on.get(s.i, ()) if lunge(z)]
            if not grabs:
                continue
            grabs.sort(key=lambda z: kind[z] != BRUTE)     # a brute first; nobody pulls one of those off
            # someone beside them pulls it off
            helpers = [h for h in sides if h is not s and not h.out and h.fights and h.i not in on]
            for h in helpers:
                if grabs and kind[grabs[-1]] != BRUTE and rng.random() < h.pull:
                    grabs.pop()
            if grabs and len(helpers) >= 2 and all(kind[g] == BRUTE for g in grabs):
                # nobody pulls one of those off alone; two or three together might
                team = float(cfg.get("brute_team_pull", 0.7))
                miss = 1.0
                for h in helpers[:4]:
                    miss *= 1.0 - team * h.pull
                if rng.random() < 1.0 - miss:
                    grabs.pop()
            if not grabs:
                continue
            biter = grabs[0]
            got_hold[biter] = s.i
            Z.kills[biter] += 1
            n_on = len(on.get(s.i, ()))
            s.out = True
            was_bitten = bool(H.infected[s.i])
            sim.scream(float(H.x[s.i]), float(H.y[s.i]), int(H.b[s.i]), who=s.i)
            p_dead = 1.0 - (1.0 - cfg.kill_outright_per_extra) ** max(0, n_on - 2)
            if not H.mobile[s.i] or not s.awake:
                p_dead = max(p_dead, 0.35)
            if kind[biter] == BRUTE:
                p_dead = max(p_dead, 0.85)      # what it gets hold of, it crushes
            if rng.random() < p_dead:
                sim.kill(s.i, D_KILLED, by_zombie=biter)
                killed.append(s.i)
                s.how = "killed"
            else:
                # teeth or nails: the more of them on you, the more it holds you still, the likelier the teeth;
                # one with no arms left can only bite
                p_bite = bite_share + 0.12 * max(0, n_on - 1) + (0.3 if not s.awake or not H.mobile[s.i] else 0.0) \
                    - 0.03 * (float(H.melee[s.i]) - 5.0)
                if tg[biter].arms_gone() >= 2:
                    p_bite = 1.0
                scratch = rng.random() >= min(0.97, max(0.2, p_bite))
                if not was_bitten:
                    sim.bite(s.i, biter, scratch=scratch)
                    if not scratch and any(o is not s and not o.out and o.awake and H.alive[o.i] for o in sides):
                        sim.bite_seen[s.i] = True      # the others saw the teeth go in (watch_turn)
                    (scratched if scratch else bitten).append(s.i)
                    s.how = "scratched" if scratch else "bitten"
                else:
                    s.how = "torn"
                    sim.wounds.hurt(s.i, 2.0 if not scratch else 0.8, dirty=0.2)   # bitten already: torn up worse
            if kind[biter] in (BRUTE, HOWLER):
                sim.specials.struck(biter, s.i, s.i in killed)
    # ---- what's left
    dead_z = [z for z in zs if z in gone]
    new_crawl = [z for z in crippled if z not in gone and not Z.crawl[z]]
    if new_crawl:
        Z.crawl[np.array(new_crawl)] = True
        sim.counters["crippled"] = sim.counters.get("crippled", 0) + len(new_crawl)
    shooters = [s for s in sides if s.fired]
    in_b = int(H.b[people[0]]) if indoors else -1
    put_down(sim, dead_z, hit_by, [s.i for s in shooters], in_b)
    shots = sum(s.fired for s in sides)
    for s in shooters:
        sim.gunshot(float(H.x[s.i]), float(H.y[s.i]), int(H.b[s.i]), who=s.i)
    left = [z for z in zs if z not in gone]
    for s in sides:
        i = s.i
        if s.kills:
            H.kills[i] += s.kills
            H.recent_kills[i] += s.kills
            sim.on_zombies_destroyed(i, [0] * s.kills)
        if not H.alive[i] or s.out:
            continue
        if left:
            if rng.random() < 0.15:
                sim.wounds.hurt(i, float(rng.uniform(0.5, 3.0)), dirty=0.05)
            sim.near_miss(i, len(left))
        sim.survived_threat(i, len(zs))
    if left and not indoors:
        # the ones still standing keep after whoever got away
        free = [s.i for s in sides if H.alive[s.i] and not s.out]
        if free:
            la = np.array(left)
            Z.state[la] = Z_PURSUE
            Z.th[la] = free[0]
    # every fight, blow by blow in sum, for the combat histories (logging rolls no dice)
    for s in sides:
        if not s.how and s.i in broke:
            s.how = "broke"
    sim.log.ev("combat", ph="close", people=[s.i for s in sides],
               p=[[s.i, s.used, s.fired or None, s.hits or None, s.kills or None, s.how or None, int(H.gear[s.i]) or None]
                  for s in sides],
               z=[[z, SP_NAMES[kind[z]] if kind[z] else None, "down" if z in gone else ("crippled" if z in crippled else None),
                   sorted(set(hit_by.get(z, []))) or None, got_hold.get(z), int(Z.gear[z]) or None] for z in zs],
               bld=in_b if in_b >= 0 else None, fl=int(H.floor[people[0]]) if in_b >= 0 else None,
               night=bool(sim.is_night) or None, x=round(float(H.x[people[0]])), y=round(float(H.y[people[0]])))
    # a fight worth a line of its own: several people standing together against a crowd, or a lot of the dead put down
    fought = sum(1 for s in sides if s.fights)
    sp = {}
    for z in zs:
        if kind[z]:
            sp[SP_NAMES[kind[z]]] = sp.get(SP_NAMES[kind[z]], 0) + 1
    if (fought >= 2 and len(zs) >= 6) or len(dead_z) >= 6 or brutes or (sp.get("lurker") and (bitten or killed)):
        arms = {}
        for s in sides:
            if s.fights:
                arms[s.w.name] = arms.get(s.w.name, 0) + 1
        sim.log.ev("fight", people=people[:12], n=len(zs), down=len(dead_z), shots=shots,
                   bitten=bitten or None, scratched=scratched or None, dead=killed or None, specials=sp or None,
                   broke=broke or None, arms=arms or None,
                   kills={str(s.i): s.kills for s in sides if s.kills} or None,
                   bld=int(H.b[people[0]]) if indoors and H.b[people[0]] >= 0 else None,
                   x=round(float(H.x[people[0]])), y=round(float(H.y[people[0]])))
