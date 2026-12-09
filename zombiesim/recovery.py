"""After the outbreak: when the dead are nearly gone from the streets, the world comes back in.

Once a day (06:00) the state looks at the county. When the alert has been out at least
`min_days`, the rest of Texas is holding (utilities' stress below its strained mark), hardly
anyone is carrying a bite, and the dead walking free (not shut in a house, not locked away) number
no more than `free_dead_min`, or `free_dead_frac` of the people still in the county, for
`calm_days` running, it calls it: all clear. A county the dead still hold never gets one.

From then on, every day:

  - the county line is open (if the soldiers were still on it, they go);
  - relief trucks: shops restock `restock_mult` times as fast, and any building people are
    sheltering in (a school, a church, an enclave's store) draws food from them like a home;
  - the guard sweeps the streets: up to `sweep_per_day` of the dead walking free are put down, and
    `houses_per_day` of the ones shut inside buildings;
  - antibiotics reach people with infected wounds (`treat_p` a day; gangrene still needs a medic);
  - the enclaves stand down one by one (`stand_down_p` a day each): the gate opens, the group
    breaks up and people go home (ai.py), and fewer of them walk out of the county;
  - fear eases.
"""
from __future__ import annotations

import numpy as np

from .constants import M_ESCAPED, Z_CONTAINED


class Recovery:
    def __init__(self, sim):
        self.sim = sim
        self.rng = np.random.default_rng([int(sim.seed), 91])     # its own dice
        self.on_tick = -1
        self.calm_days = 0
        self.swept = 0
        self.houses = 0
        self.treated = 0
        self.stood_down = 0

    @property
    def cfg(self):
        return self.sim.cfg.get("recovery") or {}

    @property
    def active(self) -> bool:
        return self.on_tick >= 0

    def daily(self) -> None:
        if not self.cfg.get("enabled", True):
            return
        if not self.active:
            self._check()
        if self.active:
            self._relief()

    # ------------------------------------------------------------ is it over?
    def _free_dead(self) -> np.ndarray:
        Z = self.sim.Z
        n = Z.n
        return np.flatnonzero(Z.alive[:n] & (Z.b[:n] < 0) & (Z.state[:n] != Z_CONTAINED))

    def _check(self) -> None:
        sim = self.sim
        H = sim.H
        c = self.cfg
        u = sim.util
        if sim.alert_tick < 0 or (sim.tick - sim.alert_tick) < float(c.get("min_days", 5)) * sim.ticks_per_day:
            return
        if u.mode == "collapse" or float(u.stress) >= float(u.oc.strained_at):
            self.calm_days = 0
            return
        here = H.alive & (H.mode != M_ESCAPED)
        living = int(here.sum())
        bitten = int((here & H.infected).sum())
        free = len(self._free_dead())
        limit = max(float(c.get("free_dead_min", 30)), float(c.get("free_dead_frac", 0.002)) * living)
        if free <= limit and bitten <= int(c.get("bitten_max", 5)):
            self.calm_days += 1
        else:
            self.calm_days = 0
        if self.calm_days < int(c.get("calm_days", 3)):
            return
        self.on_tick = sim.tick
        sim.log.ev("all_clear", free=free, living=living,
                   note="the state calls the outbreak contained: the Guard and the relief trucks come in")
        if sim.traffic.cordon:
            sim.traffic.cordon = False
            sim.cordon_end_tick = sim.tick
            sim.log.ev("cordon_lifted", note="the soldiers on the county line stand down")
        for g in sim.social.groups.values():
            if g.kind == "enclave":
                g.gate_skill = 0.0
        # everyone with a radio, a phone or a neighbor hears it within the day
        H.fear[here] = np.minimum(H.fear[here], 4.0)
        H.decide_now[here] = True

    # ------------------------------------------------------------ the world comes back in
    def _relief(self) -> None:
        sim = self.sim
        H, Z = sim.H, sim.Z
        c = self.cfg
        rng = self.rng
        # the guard: the streets first, then the houses
        free = self._free_dead()
        k = min(len(free), int(c.get("sweep_per_day", 40)))
        if k:
            gone = rng.choice(free, k, replace=False).tolist()
            self._put_down(gone)
            self.swept += k
        n = Z.n
        shut = np.flatnonzero(Z.alive[:n] & ((Z.b[:n] >= 0) | (Z.state[:n] == Z_CONTAINED)))
        k2 = min(len(shut), int(c.get("houses_per_day", 10)))
        if k2:
            self._put_down(rng.choice(shut, k2, replace=False).tolist())
            self.houses += k2
        if k or k2:
            sim.log.ev("sweep", streets=k or None, houses=k2 or None, left=int(Z.alive[:n].sum()))
        # antibiotics
        here = H.alive & (H.mode != M_ESCAPED)
        sick = np.flatnonzero(here & H.wound_inf)
        for p in sick[rng.random(len(sick)) < float(c.get("treat_p", 0.5))].tolist():
            st = H.pstage[p]
            st[st == 2] = 1
            sim.wounds.sync(p)
            self.treated += 1
        # fear eases
        H.fear[here] *= float(c.get("fear_ease", 0.85))
        # the enclaves stand down
        p = float(c.get("stand_down_p", 0.15))
        for g in [g for g in sim.social.groups.values() if g.kind == "enclave"]:
            if rng.random() < p:
                members = [m for m in g.members if H.alive[m]]
                sim.log.ev("stand_down", g=g.gid, a=g.leader if H.alive[g.leader] else None, bld=g.base_b if g.base_b >= 0 else None,
                           n=len(members))
                sim.social.dissolve(g)
                self.stood_down += 1

    def _put_down(self, zs: list) -> None:
        from .combat import put_down
        put_down(self.sim, zs, {}, [])

    def summary(self) -> dict:
        sim = self.sim
        return {"all_clear_day": round(self.on_tick / sim.ticks_per_day, 1) if self.active else None,
                "swept": self.swept, "houses": self.houses, "treated": self.treated, "stood_down": self.stood_down}
