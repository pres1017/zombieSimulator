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

  - seeing someone die and get up (2, `saw_turn_p` of the times they see it); living through a fight with one (2; a second time, or
    putting one down, 3)
  - talk with whoever is in the same building, a step at a time; family on the phone
  - the emergency broadcast on a TV or radio with power: at first only "violent disturbances, stay
    indoors"; after `confirm_hours`, that the sick are dangerous and a bite spreads it (2); later
    still, the advice to aim for the head (3). Believed less by the independent-minded (`belief`)

Two more ways the first days are deadly:

  - turned loved ones: someone who sees a husband, a wife, a child or a parent who has turned
    may go to them, whatever they know (more if they don't), and it usually ends with a bite
  - the frail (70 and over, or very unfit) are easier to get hold of (`frail_mult`)
  - hidden bites: bitten before they understand, most brush it off (`shrug_p`): they get it
    cleaned up at a clinic or the hospital, or go home to their family. When the fever comes
    (`fever_at`) they lie down wherever they are, and the one who loves them most sits with
    them. Someone who knows what a bite means, seeing the fever, recognises it; and if they
    come to understand it themselves, they know what is coming (and hide it, or ask to be shut away)

All of it is off with know.enabled=false, which leaves a run exactly as it was.
"""
from __future__ import annotations

import math

import numpy as np

from .constants import A_APPROACH, A_SEEK_MEDICAL, A_SEEK_SAFE, A_STAY, M_ESCAPED, M_INSIDE, M_VEHICLE, Z_CONTAINED


class Know:
    def __init__(self, sim):
        self.sim = sim
        n = sim.H.n
        self.level = np.zeros(n, np.int8)
        self.fight_only = np.zeros(n, bool)   # level 2 only from getting away from one: dangerous, yes; the bite, no
        self.target_z = {}            # person -> the zombie they are going to (approach)
        self.rolled: set = set()      # (person, zombie) pairs already weighed: a turned loved one in sight
        self._frail = None
        self.shrugged = {}            # person -> tick: bitten, and thinks it's only a bite
        self.fever: set = set()       # ...and now lying down with a fever
        self.carer = {}               # person sitting with them -> the one with the fever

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
        """Do they know a bite turns you? Fighting them teaches you they're dangerous, and even where to hit
        them, but not that: someone has to tell you, or you see it happen."""
        return self.level[i] >= 2 and not self.fight_only[i]

    def confused(self, i: int) -> bool:
        return self.level[i] <= 1

    def raise_to(self, i: int, lv: int, via: str, log: bool = False) -> None:
        if lv >= 2 and via != "fight":
            self.fight_only[i] = False
        if self.level[i] < lv:
            if via == "fight" and self.level[i] < 2:
                self.fight_only[i] = True      # where to hit them, maybe; what a bite does, not from this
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

    def saw_turn(self, i: int) -> None:
        """Someone died and got up: it may only look like a sick man gone wild (each time they see it, a chance it clicks)."""
        if self.sim.rng.random() < float(self.cfg.saw_turn_p):
            self.raise_to(i, 2, "saw_turn", log=True)

    def survived(self, i: int) -> None:
        H = self.sim.H
        self.raise_to(i, 3 if (H.threats_survived[i] >= 2 or H.kills[i] > 0) else 2, "fight", log=True)

    def on_bitten(self, p: int) -> None:
        """A bite, before they know what a bite means: most tell themselves it's only a bite."""
        sim = self.sim
        if self.fatal_known(p) or sim.rng.random() >= float(self.cfg.shrug_p):
            return
        self.shrugged[p] = sim.tick
        H = sim.H
        sim.log.ev("shrugs_off", a=int(p), bld=int(H.b[p]) if H.b[p] >= 0 else None)

    def feverish(self, p: int) -> bool:
        H = self.sim.H
        t0 = self.shrugged.get(p, -1)
        if t0 < 0:
            return False
        return self.sim.tick - t0 >= float(self.cfg.fever_at) * max(1, int(H.turn_tick[p]) - t0)

    def bite_options(self, i: int, c, add) -> None:
        """What someone does with a bite they think is only a bite (ai.options)."""
        sim = self.sim
        H = sim.H
        cf = self.cfg
        if i in self.fever:
            if c.inside:
                add(A_STAY, 9.0, 0)                      # lie down, it'll pass
            elif c.home >= 0 and not sim.b_breached[c.home] and sim.z_in_b[c.home] == 0:
                add(A_SEEK_SAFE, 7.0, 0.5, c.home)       # get home to bed
            return
        t0 = self.shrugged[i]
        if int(sim.last_treated[i]) < t0 and not (c.inside and sim.medic_present(c.b, exclude=i)):
            add(A_SEEK_MEDICAL, float(cf.bite_medical) * (1.2 - float(H.independence[i]) / 12),
                1.0, lambda: sim.find_medical(i))
        if c.home >= 0 and not c.at_home and not sim.b_breached[c.home] and sim.z_in_b[c.home] == 0:
            add(A_SEEK_SAFE, float(cf.bite_home) * (0.5 + float(H.attachment[i]) / 10), 1.0, c.home)

    def sitting(self, i: int) -> bool:
        """Sitting with someone who has the fever, in the same building: they stay (ai.options)."""
        p = self.carer.get(i, -1)
        H = self.sim.H
        return p >= 0 and bool(H.alive[p]) and H.b[p] >= 0 and H.b[p] == H.b[i]

    def _bites(self) -> None:
        """The ones who think it's only a bite: the fever, who sits with them, and who sees it for what it is."""
        sim = self.sim
        H = sim.H
        for i in [q for q, p in self.carer.items() if not H.alive[p] or not H.alive[q] or H.b[q] != H.b[p]]:
            del self.carer[i]
        if not self.shrugged:
            return
        partner = sim.mood.partner if hasattr(sim, "mood") else None
        for p in list(self.shrugged):
            if not H.alive[p] or H.mode[p] == M_ESCAPED or not H.infected[p]:
                self.shrugged.pop(p, None)
                self.fever.discard(p)
                continue
            b = int(H.b[p])
            kin = [int(q) for q in H.hh_members[H.hh[p]] if q != p]
            if partner is not None and partner[p] >= 0 and int(partner[p]) not in kin:
                kin.append(int(partner[p]))
            here = [q for q in kin if b >= 0 and H.b[q] == b and H.alive[q] and H.mode[q] == M_INSIDE
                    and not H.asleep[q] and H.aware[q] and not H.dependent[q]] if H.mode[p] == M_INSIDE else []
            if p in self.fever:
                # someone who knows what a bite means sees the fever for what it is
                knows = [q for q in here if self.fatal_known(q)]
                if knows:
                    self._realise(p, by=knows[0])
                    continue
                if H.mode[p] == M_INSIDE and sim.threat[p] == 0:
                    H.asleep[p] = True                    # drifting in and out
            if self.fatal_known(p):
                self._realise(p)
                continue
            if p not in self.fever and self.feverish(p):
                self.fever.add(p)
                rm = None
                if sim.interiors.on and b >= 0 and H.mode[p] == M_INSIDE:
                    rs = sim.interiors.rooms(b, int(H.floor[p]))
                    k = sim.interiors._bedroom(p, b, rs)
                    rm = rs[k]["name"] if k >= 0 else None
                sim.log.ev("fever", a=int(p), bld=b if b >= 0 else None, home=bool(b >= 0 and b == H.home[p]) or None, room=rm)
                free = [q for q in here if q not in self.carer and not self.fatal_known(q)]
                if free:
                    q = max(free, key=lambda q: float(H.attachment[q]) + float(H.compassion[q]))
                    self.carer[q] = p
                    if H.floor[q] != H.floor[p]:
                        sim.move_inside(q, b, int(H.floor[p]))
                    sim.actions.start(q, A_STAY, -1)
                    H.next_decide[q] = sim.tick + 24
                    sim.log.ev("sat_with", a=int(q), b=int(p), bld=b, room=rm)

    def _realise(self, p: int, by: int = -1) -> None:
        """Now they know what the bite means: what follows is the old story (hide it, or ask to be shut away)."""
        sim = self.sim
        H = sim.H
        self.shrugged.pop(p, None)
        self.fever.discard(p)
        H.knows_bitten[p] = True
        H.asleep[p] = False
        H.decide_now[p] = True
        if by >= 0:
            self.raise_to(p, 2, "told")
            sim.log.ev("recognised_bite", a=int(by), b=int(p), bld=int(H.b[p]) if H.b[p] >= 0 else None)
        else:
            sim.log.ev("realises_bite", a=int(p), bld=int(H.b[p]) if H.b[p] >= 0 else None)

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
        killed = alive & (H.kills > 0) & (lv < 3)
        self.fight_only[killed & (lv < 2)] = True
        lv[killed] = 3
        bel = self.belief(np.arange(H.n))
        # talk: anyone in the same building who knows more, a step at a time
        inside = awake & (H.b >= 0) & (H.mode == M_INSIDE)
        if inside.any():
            bmax = np.zeros(sim.world.n_b, np.int8)
            np.maximum.at(bmax, H.b[inside], lv[inside])
            here = np.where(inside, bmax[np.maximum(H.b, 0)], 0)
            learn = inside & (lv < here) & (rng.random(H.n) < float(c.talk_p) * bel)
            lv[learn] += 1
            self.fight_only[learn] = False
        # family on the phone, while the phones work
        if sim.phones_ok():
            hh = H.hh
            hmax = np.zeros(int(hh.max()) + 1, np.int8)
            np.maximum.at(hmax, hh[awake], lv[awake])
            learn = awake & (lv < hmax[hh]) & (rng.random(H.n) < float(c.phone_p) * bel)
            lv[learn] += 1
            self.fight_only[learn] = False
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
                self.fight_only[hear] = False
            if sim.tick - sim.alert_tick >= float(c.head_broadcast_hours) * 60 / sim.dt_min:
                head = hear & (lv == 2) & (rng.random(H.n) < float(c.head_broadcast_share))
                lv[head] = 3
        self._loved_ones()
        self._bites()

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
                # not knowing, they go to help; knowing a bite turns you, only the most attached, and rarely
                lv = int(self.level[q])
                pr = float(c.loved_p) * float(H.attachment[q]) / 10 * \
                    (1.6 if lv < 2 else float(c.get("loved_knows_danger", 0.6)) if lv == 2 else float(c.get("loved_knows_rules", 0.6)))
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
