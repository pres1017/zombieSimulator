"""Keeping watch with a rifle: shooting at range, from a roof, a window, a roadblock.

Every `watch.every_ticks`, the people keeping watch look out:

  - who keeps watch: anyone on guard (an enclave's patrol, the deputies at a roadblock), the
    rifle-owners of an enclave at its base, and a steady hand with a rifle in a house the dead
    have been around. A few to a building (`watch.per_building`); flat roofs get climbed.
  - at the dead: the ones coming for their building, the ones near, and a brute or a howler
    anywhere in range (kill the howler before it screams). Not the far-off wanderers: every
    shot is heard for kilometers (`sound`), and draws the rest. Line of sight first
    (sight.Sight: roofs, then trees and fences), then the usual dice (body.py), with the range
    band's penalty and a bonus for a braced, picked shot.
  - at people: a hard enclave's sentry warns off, or shoots, a stranger walking up to its gate; and
    at dusk, at night, at long range, a jumpy guard can take a limping, bloodied figure for one of
    the dead (`watch.mistake`).
"""
from __future__ import annotations

import numpy as np
from scipy.spatial import cKDTree

from .body import RIFLES
from .combat import Target, put_down, strike
from .constants import (A_FIGHT, A_FORTIFY, A_GUARD, A_STAY, M_ESCAPED, M_INSIDE, M_VEHICLE, M_WALK, RESIDENTIAL,
                        Z_CONTAINED, Z_PRESS)
from .gunfight import exchange
from .sight import EYE_M, Sight, eye_height
from .specials import BRUTE, HOWLER, NAMES as SP_NAMES


class Watch:
    def __init__(self, sim):
        self.sim = sim
        self.sight = Sight(sim.world, sim.cfg)
        self._seen: dict = {}            # (watcher's group or building, person) -> tick they were last dealt with
        self._last_dead: dict = {}       # watcher -> tick they last had one of the dead in their sights
        self._mistakes: dict = {}        # watcher -> how many of the living they have fired on for the dead
        self._benched: dict = {}         # watcher -> tick they may keep watch again (taken off it after a death)

    @property
    def cfg(self):
        return self.sim.cfg.get("watch") or {}

    def step(self) -> None:
        sim = self.sim
        c = self.cfg
        if not c.get("enabled", True) or sim.tick % int(c.get("every_ticks", 3)):
            return
        if sim.alert_tick < 0:
            return
        watchers = self._watchers()
        if not watchers:
            return
        Z = sim.Z
        n = Z.n
        zid = np.flatnonzero(Z.alive[:n] & (Z.b[:n] < 0) & (Z.state[:n] != Z_CONTAINED))
        tree = cKDTree(np.column_stack([Z.x[zid], Z.y[zid]])) if len(zid) else None
        vis = sim.visible_humans()
        ptree = cKDTree(np.column_stack([sim.H.x[vis], sim.H.y[vis]])) if len(vis) else None
        for i, b, eye in watchers:
            if tree is not None:
                self._at_the_dead(i, b, eye, tree, zid)
            if ptree is not None and sim.H.alive[i]:
                self._at_people(i, b, eye, ptree, vis)

    # ------------------------------------------------------------ who
    def _watchers(self) -> list:
        sim = self.sim
        H = sim.H
        wb = sim.world.b
        c = self.cfg
        reserve = int(c.get("ammo_reserve", 10))
        cand = np.flatnonzero(H.alive & H.aware & ~H.asleep & (H.gun > 0) & (H.ammo > reserve)
                              & (H.mode != M_VEHICLE) & (H.mode != M_ESCAPED) & ~H.dependent)
        if self._benched:
            cand = np.array([p for p in cand.tolist() if self._benched.get(p, -1) < sim.tick], np.int64)
        if not len(cand):
            return []
        act = H.action[cand]
        inside = H.mode[cand] == M_INSIDE
        rifle = np.isin(H.gun[cand], RIFLES)
        guard = act == A_GUARD
        bb = np.where(inside, H.b[cand], -1)
        enclave = np.array([b >= 0 and b in sim.social.safe_places and
                            sim.social.safe_places[b].get("gid") == int(H.group[p]) for p, b in zip(cand.tolist(), bb.tolist())], bool)
        steady = np.array([H.nerve_eff(int(p)) >= 6.0 for p in cand.tolist()], bool) & (H.fear[cand] < 7)
        cells = sim.sound.cells(H.x[cand], H.y[cand])
        dead_about = sim.z_cnt3[cells] > 0
        home_watch = inside & rifle & steady & dead_about & np.isin(act, (A_STAY, A_FORTIFY, A_FIGHT, A_GUARD))
        keep = guard | (inside & enclave & rifle & steady) | home_watch
        cand = cand[keep]
        if not len(cand):
            return []
        # a few to a building: the best shots
        per = int(c.get("per_building", 2))
        order = cand[np.argsort(-H.firearm[cand], kind="stable")]
        count, out = {}, []
        for p in order.tolist():
            b = int(H.b[p]) if H.mode[p] == M_INSIDE else -1
            key = b if b >= 0 else -1 - p
            if count.get(key, 0) >= per:
                continue
            count[key] = count.get(key, 0) + 1
            roof = b >= 0 and int(wb["type"][b]) not in RESIDENTIAL      # flat roofs: up top
            out.append((p, b, eye_height(sim, p, roof=roof)))
        return out

    # ------------------------------------------------------------ the dead
    def _at_the_dead(self, i: int, b: int, eye: float, tree, zid) -> None:
        sim = self.sim
        H, Z, A = sim.H, sim.Z, sim.arms
        c = self.cfg
        rng = sim.rng
        w = A.gun(int(H.gun[i]))
        if w is None:
            return
        x, y = float(H.x[i]), float(H.y[i])
        far = min(w.max_m, float(c.get("night_m", 40.0)) if sim.is_night else w.max_m)
        idx = tree.query_ball_point((x, y), far)
        if not idx:
            return
        zs = zid[np.array(idx, np.int64)]
        zs = zs[Z.alive[zs]]
        if not len(zs):
            return
        self._last_dead[i] = sim.tick
        d = np.hypot(Z.x[zs] - x, Z.y[zs] - y)
        kind = Z.kind[zs]
        coming = ((Z.tb[zs] == b) & (b >= 0)) | (Z.state[zs] == Z_PRESS) & (Z.tb[zs] == b)
        near = d <= float(c.get("engage_m", 150.0))
        special = np.isin(kind, (BRUTE, HOWLER))
        mark = coming | near | special
        if not mark.any():
            return
        zs, d, kind, coming = zs[mark], d[mark], kind[mark], coming[mark]
        # the specials, then the ones coming, then the nearest
        order = np.lexsort((d, ~coming, ~np.isin(kind, (BRUTE, HOWLER))))
        budget = min(int(c.get("shots", 4)), int(H.ammo[i]) - int(c.get("ammo_reserve", 10)))
        if budget <= 0:
            return
        fa = float(H.firearm[i])
        tough = float(sim.cfg.encounter.get("zombie_toughness", 1.0))
        light = 0.7 if sim.is_night else 1.0
        hm, am = A.steady(H, i) if A.nerves else (1.0, 1.0)
        down, by, fired = [], {}, 0
        longest = 0.0
        for k in order.tolist():
            if budget <= 0:
                break
            z = int(zs[k])
            dz = float(d[k])
            h1 = 0.5 if Z.crawl[z] else EYE_M
            if rng.random() >= self.sight.p_clear(x, y, eye, float(Z.x[z]), float(Z.y[z]), h1):
                continue                       # no line on it: a roof, a tree line in the way
            t = Target(sim, z, tough)
            p_hit = A.to_hit(w, fa, dz) * light * (1.0 - 0.3 * sim.wounds.limbs_out(i)[0]) * hm
            aim = A.aim(w, fa, 1.0, dz, sim.is_night) * am
            for _ in range(2):
                if budget <= 0:
                    break
                budget -= 1
                fired += 1
                H.ammo[i] -= 1
                sim.fired("watch")
                if rng.random() >= p_hit:
                    continue
                dn, _st, crip, thr = strike(sim, t, w, aim, A.pen_at(w, dz))
                if thr:
                    by.setdefault(z, []).append(i)
                if crip and not Z.crawl[z]:
                    Z.crawl[z] = True
                if dn:
                    down.append(z)
                    if dz >= float(c.get("log_m", 120.0)):
                        sim.log.ev("sniped", a=i, z=z, d=round(dz), kind=SP_NAMES[int(kind[k])] if kind[k] else None,
                                   bld=b if b >= 0 else None, gun=w.name, x=round(x), y=round(y), h=round(eye, 1),
                                   tx=round(float(Z.x[z])), ty=round(float(Z.y[z])))
                    longest = max(longest, dz)
                    break
        if not fired:
            return
        sim.gunshot(x, y, b, who=i)
        sim.counters["watch_shots"] = sim.counters.get("watch_shots", 0) + fired
        if down:
            put_down(sim, down, by, [i], b)
            H.kills[i] += len(down)
            H.recent_kills[i] += len(down)
            sim.counters["sniped"] = sim.counters.get("sniped", 0) + len(down)
            sim.on_zombies_destroyed(i, [0] * len(down))
            H.firearm[i] = min(10.0, float(H.firearm[i]) + 0.002 * len(down))

    # ------------------------------------------------------------ the living
    def _at_people(self, i: int, b: int, eye: float, ptree, vis) -> None:
        sim = self.sim
        H, A = sim.H, sim.arms
        c = self.cfg
        rng = sim.rng
        x, y = float(H.x[i]), float(H.y[i])
        far = float(c.get("night_m", 40.0)) if sim.is_night else float(c.get("people_m", 300.0))
        idx = ptree.query_ball_point((x, y), far)
        if not idx:
            return
        soc = sim.social
        g = soc.groups.get(int(H.group[i]))
        hard = g is not None and g.kind == "enclave" and b == g.base_b and H.alive[g.leader] and \
            (float(H.violence[g.leader]) >= float(c.get("hard_violence", 6.5)) or getattr(g, "style", "") == "fear")
        for j in vis[np.array(idx, np.int64)].tolist():
            if j == i or not H.alive[j] or H.mode[j] != M_WALK:
                continue
            if g is not None and (j in g.members or H.group[j] == g.gid):
                continue
            if H.hh[j] == H.hh[i] or soc.get(i, j) >= 4.0:
                continue                       # someone they know: they'd know them anywhere
            key = (g.gid if g is not None else -1 - i, j)
            if sim.tick - self._seen.get(key, -10**9) < sim.ticks_per_day:
                continue
            d = float(np.hypot(H.x[j] - x, H.y[j] - y))
            if hard and int(H.target_b[j]) == b and d <= float(c.get("gate_m", 250.0)):
                self._seen[key] = sim.tick
                self._stranger(i, j, b, eye, d, g)
                continue
            self._maybe_mistake(i, j, b, eye, d, key)

    def _stranger(self, i: int, j: int, b: int, eye: float, d: float, g) -> None:
        """A hard enclave's sentry and someone walking up to the gate: a shot over their head, or not over it."""
        sim = self.sim
        H = sim.H
        rng = sim.rng
        c = self.cfg
        warn = rng.random() < float(c.get("warn", 0.65)) + float(H.compassion[i]) / 30.0
        if rng.random() >= self.sight.p_clear(float(H.x[i]), float(H.y[i]), eye, float(H.x[j]), float(H.y[j])):
            return
        H.ammo[i] -= 1
        sim.fired("people")
        sim.gunshot(float(H.x[i]), float(H.y[i]), b, who=i)
        if warn:
            sim._shun.setdefault(j, {})[b] = sim.tick + 3 * sim.ticks_per_day
            H.moving[j] = False
            H.path.pop(j, None)
            H.target_b[j] = -1
            H.decide_now[j] = True
            H.fear[j] = min(10.0, float(H.fear[j]) + 3.0)
            sim.social.adjust(j, i, -2.0, "shot at me", quiet=True)
            sim.counters["warned_off"] = sim.counters.get("warned_off", 0) + 1
            sim.log.ev("warned_off", a=i, b=j, g=g.gid, bld=b, d=round(d))
            return
        st = exchange(sim, i, j, 3, d)
        sim.counters["strangers_shot"] = sim.counters.get("strangers_shot", 0) + 1
        sim.log.ev("shot_stranger", a=i, b=j, g=g.gid, bld=b, d=round(d), outcome=st or "missed", h=round(eye, 1),
                   x=round(float(H.x[i])), y=round(float(H.y[i])), tx=round(float(H.x[j])), ty=round(float(H.y[j])))
        if H.alive[j]:
            sim.social.set(j, i, 0.0, "shot me")
            H.moving[j] = False
            H.target_b[j] = -1
            H.decide_now[j] = True
            sim._shun.setdefault(j, {})[b] = sim.tick + 30 * sim.ticks_per_day
        for m in g.members:
            if m != i and H.alive[m] and float(H.compassion[m]) >= 7:
                sim.social.adjust(m, i, -1.5, "shot a stranger at the gate")

    def _maybe_mistake(self, i: int, j: int, b: int, eye: float, d: float, key) -> None:
        """At a distance, in bad light, a limping, bloodied figure walking alone looks like one of them."""
        sim = self.sim
        H = sim.H
        rng = sim.rng
        c = self.cfg
        p = float(c.get("mistake", 0.004))
        if p <= 0:
            return
        hour = sim.minute_of_day / 60.0
        dusk = 19.0 <= hour < 21.0 or 5.0 <= hour < 7.0
        p *= 3.0 if sim.is_night else 2.0 if dusk else max(0.3, min(3.0, d / 150.0))
        legs = sim.wounds.limbs_out(j)[1]
        p *= 3.0 if (legs or float(H.injury[j]) >= 4.0) else 1.0
        p *= max(0.3, float(H.fear[i]) / 5.0) * max(0.2, 1.5 - H.nerve_eff(i) / 10.0)
        cells = sim.sound.cells(H.x[i:i + 1], H.y[i:i + 1])
        if sim.z_cnt3[cells[0]] <= 0:
            # nothing about tonight to make them jumpy, and less every day since they last saw one of the dead
            since = (sim.tick - self._last_dead.get(i, sim.alert_tick)) / sim.ticks_per_day
            p *= 0.3 * max(0.02, float(np.exp(-max(0.0, since) / 2.0)))
        p *= 0.25 ** self._mistakes.get(i, 0)  # after the first one, they look twice
        if rng.random() >= p:
            return
        if rng.random() >= self.sight.p_clear(float(H.x[i]), float(H.y[i]), eye, float(H.x[j]), float(H.y[j])):
            return
        self._seen[key] = sim.tick
        st = exchange(sim, i, j, 2, d)
        sim.gunshot(float(H.x[i]), float(H.y[i]), b, who=i)
        sim.counters["mistaken"] = sim.counters.get("mistaken", 0) + 1
        sim.log.ev("mistaken", a=i, b=j, d=round(d), outcome=st or "missed", bld=b if b >= 0 else None,
                   night=bool(sim.is_night) or None, h=round(eye, 1),
                   x=round(float(H.x[i])), y=round(float(H.y[i])), tx=round(float(H.x[j])), ty=round(float(H.y[j])))
        self._mistakes[i] = self._mistakes.get(i, 0) + 1
        if H.alive[j]:
            sim.social.adjust(j, i, -3.0, "shot me for one of them")
            H.fear[j] = min(10.0, float(H.fear[j]) + 3.0)
            H.decide_now[j] = True
        elif hasattr(sim, "mood"):
            sim.mood.shock[i] = min(10.0, float(sim.mood.shock[i]) + 5.0)
        # their own people hear of it; a death, and whoever leads them takes them off the watch
        g = sim.social.groups.get(int(H.group[i])) if H.group[i] >= 0 else None
        if g is not None and g.kind != "raid":
            hurt = 2.0 if not H.alive[j] else 0.8
            for m in g.members:
                if m != i and H.alive[m] and (float(H.compassion[m]) >= 6 or not H.alive[j]):
                    sim.social.adjust(m, i, -hurt, "shot one of the living", quiet=True)
            L = g.leader
            if not H.alive[j] and L != i and H.alive[L]:
                self._benched[i] = sim.tick + 10 * sim.ticks_per_day
                sim.log.ev("off_watch", a=L, b=i, g=g.gid, bld=b if b >= 0 else None, victim=j)
