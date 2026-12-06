"""Encounters between the living and the dead, fought out in a few short rounds.

A fight is everyone in the scene against all the dead in it: outdoors, the
people within contact range of the same zombies (and anyone standing with them);
indoors, everyone on the floor. Each tick of contact is ROUNDS rounds. In each:

  1. Everyone fighting attacks. A shot hits or misses (skill, dark, fear); a
     hit to the body staggers the zombie (it loses its next lunge), a hit to the
     head takes off one point of its health. Hand to hand is one swing. People
     who have never faced one don't go for the head.
  2. Every zombie still standing and not staggered lunges at someone: the people
     not fighting first (the asleep, the slow, the children), the fighters after.
     A lunge that lands is a grab; a free fighter next to them may pull it off;
     otherwise it bites. Three or more on one person at once can kill outright.

Team fights fall out of this: more guns kill the dead before they reach
anyone, and a friend pulls them off you. Fighting in the dark, afraid, or alone
against many goes badly. The strain sets how hard they are to put down
(encounter.zombie_toughness) and how hard they go for you (encounter.bite_mult);
rot takes the edge off both.
"""
from __future__ import annotations

import math
from bisect import bisect_left, bisect_right

import numpy as np

from .constants import (A_FIGHT, A_FLEE, A_FREEZE, A_GUARD, A_HELP, A_HIDE, A_ROUTINE, D_KILLED,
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
                nm = zs[(d > cfg.contact_m) & (d <= sim.cfg.story.near_miss_m + cfg.contact_m)]
                if len(close) == 0:
                    if len(nm) and H.aware[i]:
                        sim.near_miss(i, len(nm))
                    continue
                # the people with them: within twice contact range, on foot, not already in a fight
                c = int(sim.sound.cells(H.x[i:i + 1], H.y[i:i + 1])[0])
                side = [i]
                for q in by_cell.get(c, ()):
                    if q != i and q not in in_fight and H.alive[q] and H.b[q] < 0 and \
                            math.hypot(float(H.x[q] - H.x[i]), float(H.y[q] - H.y[i])) <= 2 * cfg.contact_m:
                        side.append(q)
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


class _Side:
    """One person in a fight: what they do and how well, worked out once."""
    __slots__ = ("i", "fights", "gun", "shots", "p_hit", "p_head", "p_swing", "p_lunge", "pull", "out", "kills",
                 "was_aware", "awake", "fired")

    def __init__(self, sim, i: int, tough: float, vig: float):
        H = sim.H
        cfg = sim.cfg.encounter
        self.i = i
        act = int(H.action[i])
        nerve = H.nerve_eff(i)
        self.awake = not H.asleep[i]
        H.asleep[i] = False
        self.was_aware = bool(H.aware[i])
        fights = act in (A_FIGHT, A_GUARD) or (self.awake and self.was_aware and nerve >= 5
                                                and act not in (A_HIDE, A_FREEZE, A_FLEE))
        if H.dependent[i] or not H.mobile[i]:
            fights = False
        # people who have never faced one try to restrain it, or shoot it in the chest;
        # after living through one (or a day of everyone knowing) they go for the head
        known = sim.alert_tick >= 0 and sim.tick - sim.alert_tick > 24
        skill = 1.0 if known else min(1.0, cfg.first_contact_kill_mult + 0.2 * float(H.threats_survived[i]))
        fear = float(H.fear[i])
        shaky = 0.8 if fear > 6 else 1.0
        dark = 0.75 if sim.is_night else 1.0
        self.gun = fights and H.gun[i] > 0 and H.ammo[i] > 0
        fa, me = float(H.firearm[i]), float(H.melee[i])
        self.shots = 1 + int(fa // 4) if self.gun else 0
        self.p_hit = min(0.9, 0.3 + 0.06 * fa) * dark * shaky
        self.p_head = min(0.95, (0.35 + 0.06 * fa) * max(skill, 0.3) / tough)
        self.p_swing = min(0.9, (0.04 + 0.045 * me) * skill / tough) if fights else 0.0
        self.fights = fights and skill >= 0.5 or self.gun
        self.kills = 0
        self.fired = 0
        self.out = False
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
        p *= float(cfg.get("bite_mult", 1.0)) * vig
        p = min(0.95, max(0.01, p))
        self.p_lunge = 1.0 - (1.0 - p) ** (1.0 / ROUNDS)
        # a free fighter beside them pulls one off: strength and nerve
        self.pull = min(0.6, 0.08 + 0.04 * me + 0.02 * float(H.fitness[i])) if self.fights else 0.0


def fight(sim, people: list, attackers: np.ndarray, indoors: bool) -> None:
    H, Z = sim.H, sim.Z
    cfg = sim.cfg.encounter
    rng = sim.rng
    people = [int(p) for p in people if H.alive[p]]
    zs = [int(z) for z in attackers if Z.alive[z]]
    if not people or not zs:
        return
    vig_all = zvigor(Z, np.array(zs))
    vig = float(vig_all.mean())
    tough = float(cfg.get("zombie_toughness", 1.0)) * (0.4 + 0.6 * vig)
    sides = [_Side(sim, p, tough, vig) for p in people]
    # those who fight go first; the rest are who the dead reach first
    sides.sort(key=lambda s: (not s.fights, -float(H.melee[s.i])))
    hp = {z: float(Z.hp[z]) for z in zs}
    kind = {z: int(Z.kind[z]) for z in zs}
    brutes = [z for z in zs if kind[z] == BRUTE]
    hit_by = {}                                   # special -> who landed head hits on it
    broke = []
    if brutes:
        # the sight of one: people without much nerve drop what they're doing and run
        for s in sides:
            if s.fights and H.nerve_eff(s.i) < 6.5 and rng.random() < 0.5:
                s.fights = s.gun = False
                s.p_lunge = min(0.9, s.p_lunge * 1.3)
                broke.append(s.i)
    staggered = set()
    bitten, killed = [], []
    for _round in range(ROUNDS):
        standing = [z for z in zs if hp[z] > 0]
        if not standing:
            break
        # ---- the living attack
        for s in sides:
            if s.out or not s.fights:
                continue
            for _shot in range(s.shots if s.gun else 1):
                standing = [z for z in zs if hp[z] > 0]
                if not standing:
                    break
                z = standing[int(rng.integers(len(standing)))]
                if s.gun:
                    if H.ammo[s.i] <= 0:
                        s.gun = False
                        break
                    H.ammo[s.i] -= 1
                    s.fired += 1
                    if rng.random() < s.p_hit:
                        if rng.random() < s.p_head * (0.5 if kind[z] == BRUTE else 1.0):
                            hp[z] -= 1.0
                            hit_by.setdefault(z, []).append(s.i)
                        elif kind[z] != BRUTE:          # a body hit staggers anything but a brute
                            staggered.add(z)
                elif rng.random() < s.p_swing * (0.5 if kind[z] == BRUTE else 1.0):
                    hp[z] -= 1.0
                    hit_by.setdefault(z, []).append(s.i)
                if hp[z] <= 0:
                    s.kills += 1
        # ---- the dead attack
        standing = [z for z in zs if hp[z] > 0 and z not in staggered]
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
                if kind[z] == BRUTE:
                    p = max(p * 1.5, BRUTE_LUNGE)  # skill doesn't keep it off you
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
            if not grabs:
                continue
            biter = grabs[0]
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
            elif not was_bitten:
                sim.bite(s.i, biter)
                bitten.append(s.i)
            else:
                H.injury[s.i] = min(10.0, float(H.injury[s.i]) + 2.0)   # bitten already: torn up worse
            if kind[biter] in (BRUTE, HOWLER):
                sim.specials.struck(biter, s.i, s.i in killed)
    # ---- what's left
    dead_z = [z for z in zs if hp[z] <= 0]
    for z in zs:
        Z.hp[z] = max(0.0, hp[z])
    if dead_z:
        Z.alive[np.array(dead_z)] = False
        sim.counters["zombies_destroyed"] += len(dead_z)
    shots = sum(s.fired for s in sides)
    in_b = int(H.b[people[0]]) if indoors else -1
    for z in dead_z:
        if z in sim.specials.rec:
            sim.specials.down(z, list(dict.fromkeys(hit_by.get(z, []))), shots, in_b)
    shooters = [s for s in sides if s.fired]
    for s in shooters:
        sim.gunshot(float(H.x[s.i]), float(H.y[s.i]), int(H.b[s.i]), who=s.i)
    left = [z for z in zs if hp[z] > 0]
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
                H.injury[i] = min(10.0, float(H.injury[i]) + rng.uniform(0.5, 3.0))
            sim.near_miss(i, len(left))
        sim.survived_threat(i, len(zs))
    if left and not indoors:
        # the ones still standing keep after whoever got away
        free = [s.i for s in sides if H.alive[s.i] and not s.out]
        if free:
            la = np.array(left)
            Z.state[la] = Z_PURSUE
            Z.th[la] = free[0]
    # a fight worth a line of its own: several people standing together against a crowd, or a lot of the dead put down
    fought = sum(1 for s in sides if s.fights)
    sp = {}
    for z in zs:
        if kind[z]:
            sp[SP_NAMES[kind[z]]] = sp.get(SP_NAMES[kind[z]], 0) + 1
    if (fought >= 2 and len(zs) >= 6) or len(dead_z) >= 6 or brutes or (sp.get("lurker") and (bitten or killed)):
        sim.log.ev("fight", people=people[:12], n=len(zs), down=len(dead_z), shots=sum(s.fired for s in sides),
                   bitten=bitten or None, dead=killed or None, specials=sp or None, broke=broke or None,
                   kills={str(s.i): s.kills for s in sides if s.kills} or None,
                   bld=int(H.b[people[0]]) if indoors and H.b[people[0]] >= 0 else None,
                   x=round(float(H.x[people[0]])), y=round(float(H.y[people[0]])))
