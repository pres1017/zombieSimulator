"""What each person understands about the dead, and how it spreads (the `know:` block).

Without this, understanding was a switch: half an hour after the emergency alert everyone in
the county knew that a bite turns you, and two hours after it everyone went for the head. Now
each person has a level of their own:

  0  hasn't noticed anything yet
  1  something is wrong: sick people, a riot, a man gone mad and biting people. They go to
     help the hurt, try to hold one down, don't think to run, don't know what a bite means
  2  they're dangerous, and the bitten get sick and turn: keep away, run, lock the door
  3  the rules: only the head stops them

and learns it from what happens to them, from the people around them, and from the news:

  - seeing someone die and get up (2); living through a fight with one (2; a second time, or
    putting one down, 3)
  - talk with whoever is in the same building, a step at a time; family on the phone
  - the emergency broadcast on a TV or radio with power: at first only "violent disturbances, stay
    indoors"; after `confirm_hours`, that the sick are dangerous and a bite spreads it (2); later
    still, the advice to aim for the head (3). Believed less by the independent-minded (`belief`)

Two more ways the first days are deadly:

  - turned loved ones: someone who sees a husband, a wife, a child or a parent who has turned
    may go to them, whatever they know (more if they don't), and it usually ends with a bite
  - the frail (70 and over, or very unfit) are easier to get hold of (`frail_mult`)

All of it is off with know.enabled=false, which leaves a run exactly as it was.
"""
from __future__ import annotations

import math

import numpy as np

from .constants import A_APPROACH, M_ESCAPED, M_INSIDE, M_VEHICLE, Z_CONTAINED


class Know:
    def __init__(self, sim):
        self.sim = sim
        n = sim.H.n
        self.level = np.zeros(n, np.int8)
        self.target_z = {}            # person -> the zombie they are going to (approach)
        self.rolled: set = set()      # (person, zombie) pairs already weighed: a turned loved one in sight
        self._frail = None

    @property
    def on(self) -> bool:
        return bool(self.sim.cfg.get("know", {}).get("enabled", False))

    @property
    def cfg(self):
        return self.sim.cfg.know

    # ------------------------------------------------------------ who believes what
    def belief(self, idx):
        """How readily they take someone else's word for it (the independent-minded less so)."""
        return 0.35 + 0.6 * (1.0 - self.sim.H.independence[idx] / 10.0)

    def frail(self) -> np.ndarray:
        if self._frail is None:
            H = self.sim.H
            self._frail = (H.age >= int(self.cfg.frail_age)) | (H.fitness < float(self.cfg.frail_fitness))
        return self._frail

    def head(self, i: int) -> bool:
        return self.level[i] >= 3

    def fatal_known(self, i: int) -> bool:
        return bool(self.sim.saw_turn[i]) or self.level[i] >= 2

    def confused(self, i: int) -> bool:
        return self.level[i] <= 1

    def raise_to(self, i: int, lv: int, via: str, log: bool = False) -> None:
        if self.level[i] < lv:
            self.level[i] = lv
            if log:
                self.sim.log.ev("understands", a=int(i), level=int(lv), via=via)

    # ------------------------------------------------------------ hooks
    def on_aware(self, i: int, how: str) -> None:
        sim = self.sim
        confirmed = sim.alert_tick >= 0 and sim.tick - sim.alert_tick >= float(self.cfg.confirm_hours) * 60 / sim.dt_min
        if how == "alert" and confirmed and sim.rng.random() < self.belief(i):
            self.raise_to(i, 2, "alert")
        else:
            self.raise_to(i, 1, how)
        if sim.saw_turn[i]:
            self.raise_to(i, 2, "saw_turn")

    def saw_turn(self, i: int) -> None:
        self.raise_to(i, 2, "saw_turn", log=True)

    def survived(self, i: int) -> None:
        H = self.sim.H
        self.raise_to(i, 3 if (H.threats_survived[i] >= 2 or H.kills[i] > 0) else 2, "fight", log=True)

    # ------------------------------------------------------------ every tick
    def tick(self) -> None:
        sim = self.sim
        if sim.tick % 2:
            return
        H = sim.H
        c = self.cfg
        rng = sim.rng
        lv = self.level
        alive = H.alive & (H.mode != M_ESCAPED)
        awake = alive & H.aware & ~H.asleep
        # putting one down teaches you where to hit them
        lv[alive & (H.kills > 0) & (lv < 3)] = 3
        bel = self.belief(np.arange(H.n))
        # talk: anyone in the same building who knows more, a step at a time
        inside = awake & (H.b >= 0) & (H.mode == M_INSIDE)
        if inside.any():
            bmax = np.zeros(sim.world.n_b, np.int8)
            np.maximum.at(bmax, H.b[inside], lv[inside])
            here = np.where(inside, bmax[np.maximum(H.b, 0)], 0)
            learn = inside & (lv < here) & (rng.random(H.n) < float(c.talk_p) * bel)
            lv[learn] += 1
        # family on the phone, while the phones work
        if sim.phones_ok():
            hh = H.hh
            hmax = np.zeros(int(hh.max()) + 1, np.int8)
            np.maximum.at(hmax, hh[awake], lv[awake])
            learn = awake & (lv < hmax[hh]) & (rng.random(H.n) < float(c.phone_p) * bel)
            lv[learn] += 1
        # the emergency broadcast, for anyone with a TV or radio and the power on (or batteries)
        if sim.alert_tick >= 0:
            tv = np.zeros(H.n, bool)
            ins = H.b >= 0
            tv[ins] = sim.util.b_power[H.b[ins]]
            tv |= (H.radio > 0) & (sim.tick < sim.radio_off_tick)
            hear = awake & tv & (rng.random(H.n) < float(c.broadcast_p) * bel)
            # at first it is "violent disturbances, stay indoors": only later do they say what it is
            if sim.tick - sim.alert_tick >= float(c.confirm_hours) * 60 / sim.dt_min:
                lv[hear & (lv < 2)] = 2
            if sim.tick - sim.alert_tick >= float(c.head_broadcast_hours) * 60 / sim.dt_min:
                head = hear & (lv == 2) & (rng.random(H.n) < float(c.head_broadcast_share))
                lv[head] = 3
        self._loved_ones()

    def _loved_ones(self) -> None:
        """Someone who sees a husband, a wife, a child, a parent who has turned may go to them."""
        sim = self.sim
        H, Z = sim.H, sim.Z
        c = self.cfg
        n = Z.n
        recent = np.flatnonzero(Z.alive[:n] & (Z.person[:n] >= 0) & (Z.state[:n] != Z_CONTAINED)
                                & (sim.tick - Z.turned_tick[:n] < int(float(c.loved_days) * sim.ticks_per_day)))
        if not len(recent):
            return
        partner = sim.mood.partner if hasattr(sim, "mood") else None
        reach = float(c.loved_m)
        for z in recent.tolist():
            p = int(Z.person[z])
            kin = [int(q) for q in H.hh_members[H.hh[p]] if q != p]
            if partner is not None and partner[p] >= 0 and int(partner[p]) not in kin:
                kin.append(int(partner[p]))
            zb, zf = int(Z.b[z]), int(Z.floor[z])
            for q in kin:
                if (q, z) in self.rolled or not H.alive[q] or H.asleep[q] or not H.aware[q] or H.dependent[q] \
                        or not H.mobile[q] or H.mode[q] == M_VEHICLE or H.mode[q] == M_ESCAPED:
                    continue
                if zb >= 0:
                    seen = H.b[q] == zb and H.floor[q] == zf and H.mode[q] == M_INSIDE
                else:
                    seen = H.b[q] < 0 and math.hypot(float(H.x[q] - Z.x[z]), float(H.y[q] - Z.y[z])) < reach
                if not seen:
                    continue
                self.rolled.add((q, z))
                pr = float(c.loved_p) * float(H.attachment[q]) / 10 * (1.6 if self.level[q] < 3 else 0.6)
                if sim.rng.random() >= pr:
                    continue
                self.go_to(q, z)
                sim.log.ev("went_to_turned", a=q, b=p, z=z, bld=zb if zb >= 0 else None,
                           knew=int(self.level[q]) >= 2 or None)

    def go_to(self, i: int, z: int) -> None:
        sim = self.sim
        H = sim.H
        self.target_z[i] = z
        sim.actions.start(i, A_APPROACH, -1)
        H.next_decide[i] = sim.tick + 3

    # ------------------------------------------------------------ the approach itself (actions.start)
    def approach(self, i: int) -> None:
        """Go to them: the one they mean (a turned loved one), or the nearest of the dead."""
        sim = self.sim
        H, Z = sim.H, sim.Z
        z = self.target_z.pop(i, -1)
        if z >= 0 and not Z.alive[z]:
            z = -1
        b = int(H.b[i])
        if z >= 0 and Z.b[z] >= 0 and Z.b[z] == b:
            sim.move_inside(i, b, int(Z.floor[z]))
            return
        if z >= 0 and Z.b[z] < 0:
            sim.actions.travel(i, -1, dest_xy=(float(Z.x[z]), float(Z.y[z])))
            return
        if b >= 0:
            return                       # the one on their floor: they are already in it
        cen = sim.zombie_centroid(float(H.x[i]), float(H.y[i]), 150.0)
        if cen is not None:
            sim.actions.travel(i, -1, dest_xy=cen)

    # ------------------------------------------------------------ a day's tally (for the sweep)
    def daily(self) -> None:
        sim = self.sim
        H = sim.H
        live = H.alive & (H.mode != M_ESCAPED)
        counts = np.bincount(self.level[live], minlength=4)
        sim.log.ev("understanding", n=[int(x) for x in counts])
