"""Encounters between the living and the dead: a dice roll, not a fight scene.

Outdoors, anyone within contact range of a zombie is attacked. Indoors,
zombies and people on the same floor of the same building meet. Each person
attacked may shoot (loud), fight hand to hand, or just try to get away, then
the remaining attackers roll to bite. A bite starts the hidden timer; a lot of
attackers at once can kill outright.
"""
from __future__ import annotations

from bisect import bisect_left, bisect_right

import numpy as np

from .constants import (A_FIGHT, A_FLEE, A_FREEZE, A_GUARD, A_HELP, A_HIDE, A_ROUTINE, D_KILLED,
                        M_INSIDE, M_VEHICLE, M_WALK, V_MOVING, Z_CONTAINED, Z_INSIDE, Z_PURSUE)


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


def encounters(sim) -> None:
    H, Z = sim.H, sim.Z
    cfg = sim.cfg.encounter
    Z.bites_this_tick[:Z.n] = 0
    used = sim.scratch_used
    used_list = []

    # ------------------------------------------------------------ outdoors
    vis = sim.visible_humans()
    if len(vis):
        cnt3 = sim.z_cnt3
        cells = sim.sound.cells(H.x[vis], H.y[vis])
        cand = vis[cnt3[cells] > 0]
        if len(cand):
            zi = ZombieIndex(sim)
            sim.rng.shuffle(cand)
            for i in cand:
                if not H.alive[i] or H.b[i] >= 0:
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
                close = close[: cfg.max_attackers]
                used[close] = True
                used_list.append(close)
                resolve(sim, i, close, indoors=False)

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
                people = sim.people_in(b, fl)
                if not people:
                    continue
                zs = zin[s:e]
                zs = zs[Z.alive[zs]]
                # people who are fighting go first and take the attackers on
                people.sort(key=lambda p: -10.0 * int(H.action[p] == A_FIGHT) - float(H.melee[p]))
                share = max(1, int(np.ceil(len(zs) / len(people))))
                pos = 0
                for p in people:
                    if pos >= len(zs):
                        # unengaged zombies still wander the floor; people may slip past
                        break
                    if not H.alive[p]:
                        continue
                    att = zs[pos:pos + share]
                    att = att[Z.alive[att]]
                    pos += share
                    if len(att):
                        resolve(sim, p, att, indoors=True)
    for u in used_list:
        used[u] = False


def resolve(sim, i: int, attackers: np.ndarray, indoors: bool) -> None:
    H, Z = sim.H, sim.Z
    cfg = sim.cfg.encounter
    rng = sim.rng
    k = len(attackers)
    act = int(H.action[i])
    nerve = H.nerve_eff(i)
    awake = not H.asleep[i]
    H.asleep[i] = False
    was_aware = bool(H.aware[i])
    # ---- what does the person do in the moment?
    fighting = act in (A_FIGHT, A_GUARD) or (awake and was_aware and nerve >= 5 and act not in (A_HIDE, A_FREEZE, A_FLEE))
    if H.dependent[i] or not H.mobile[i]:
        fighting = False
    kills = 0
    # Someone who has never faced one tries to restrain it, or shoots it in the chest.
    # Only after living through an encounter (or once everyone knows) do they go for the head.
    # learning to fight them takes a few encounters, or a day of everyone knowing
    known = sim.alert_tick >= 0 and sim.tick - sim.alert_tick > 24
    skill_mult = 1.0 if known else min(1.0, cfg.first_contact_kill_mult + 0.2 * float(H.threats_survived[i]))
    experienced = skill_mult >= 0.5
    if fighting and H.gun[i] > 0 and H.ammo[i] > 0:
        shots = int(min(H.ammo[i], 2 + H.firearm[i] * 0.6 + k))
        p_hit = min(0.85, 0.18 + 0.065 * float(H.firearm[i])) * (0.75 if sim.is_night else 1.0) * max(skill_mult, 0.4)
        kills = min(k, int(rng.binomial(shots, p_hit)))
        H.ammo[i] -= shots
        sim.gunshot(float(H.x[i]), float(H.y[i]), int(H.b[i]), who=i)
    elif fighting:
        p_k = (0.03 + 0.035 * float(H.melee[i])) * skill_mult
        kills = min(k, 3, int(rng.binomial(k, p_k)))
    if fighting and not experienced:
        # wrestling with it is how most people get bitten the first time
        fighting = False
    if kills:
        dead = attackers[:kills]
        Z.alive[dead] = False
        H.kills[i] += kills
        H.recent_kills[i] += kills
        sim.counters["zombies_destroyed"] += kills
        sim.on_zombies_destroyed(i, dead)
    r = k - kills
    if r <= 0:
        sim.survived_threat(i, k)
        return
    # ---- the remaining attackers try to bite
    if H.asleep[i] and not awake:
        p = cfg.bite_asleep
    elif H.mode[i] == M_VEHICLE and sim.V.state[H.veh[i]] == V_MOVING:
        p = cfg.bite_vehicle
    elif H.mode[i] == M_VEHICLE:
        p = cfg.bite_vehicle * 3
    elif not was_aware:
        p = cfg.bite_unaware
    elif fighting:
        p = cfg.bite_fight * (1.35 - float(H.melee[i]) / 12)
    elif act == A_FLEE or H.mode[i] == M_WALK:
        p = cfg.bite_flee * (1.45 - float(H.fitness[i]) / 9)
    elif act in (A_HIDE, A_FREEZE):
        p = cfg.bite_flee * 1.6 if act == A_FREEZE else cfg.bite_flee
    else:
        p = cfg.bite_flee * 1.2
    if not awake:
        p = cfg.bite_asleep
    if not H.mobile[i] or H.dependent[i]:
        p = max(p, 0.5)
    if indoors and sim.is_night:
        p *= 1.1
    p = min(0.95, max(0.01, p))
    p_any = 1.0 - (1.0 - p) ** r
    if rng.random() < p_any:
        biter = int(attackers[kills + rng.integers(r)])
        Z.kills[biter] += 1
        sim.scream(float(H.x[i]), float(H.y[i]), int(H.b[i]), who=i)
        extra = max(0, r - 2)
        p_dead = 1.0 - (1.0 - cfg.kill_outright_per_extra) ** extra
        if not H.mobile[i] or not awake:
            p_dead = max(p_dead, 0.35)
        if rng.random() < p_dead:
            sim.kill(i, D_KILLED, by_zombie=biter)
        else:
            sim.bite(i, biter)
    else:
        if rng.random() < 0.15:
            H.injury[i] = min(10.0, float(H.injury[i]) + rng.uniform(0.5, 3.0))
        sim.survived_threat(i, k)
        if not indoors:
            # escaped this time: the pursuers keep coming
            Z.state[attackers[kills:]] = Z_PURSUE
            Z.th[attackers[kills:]] = i
        sim.near_miss(i, r)
