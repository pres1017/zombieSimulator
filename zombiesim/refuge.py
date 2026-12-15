"""Places the broadcast names as refuges, the crowds that gather there, and how they fall (the `refuge:` block).

A couple of hours after the alert the emergency broadcast names somewhere to go: "the injured
should go to the hospital", "an emergency shelter is open at the high school". Word spreads from
the broadcast, from whoever is in the same building, and from family on the phone. People go:
more the trusting, the frail, families with children, the hurt (to the hospital), and those
alone; fewer the independent-minded, those who know the rules, those with a full larder at home,
and anyone with the dead in the street. Once there they stay while it holds.

Crowds of people who don't know what a bite means, some of them bitten (know.py: hidden bites),
behind one set of doors: when one turns inside, or the dead get in, the place falls
(`refuge_fell`), and a day later the toll is counted (`refuge_toll`). One that never falls
just stops being on the air after `close_hours` (`refuge_closed`) and becomes a building full of
strangers. With refuge.enabled=false a run is exactly as before.
"""
from __future__ import annotations

import math

import numpy as np

from .constants import A_SEEK_SAFE, A_STAY, B_CHURCH, B_CLINIC, B_HOSPITAL, B_SCHOOL, M_ESCAPED, M_INSIDE


def _specialist(name: str) -> bool:
    n = name.lower()
    return any(w in n for w in ("dental", "dentist", "orthodont", "vision", "eye ", "optom", "veterinar", "animal",
                                "chiropract", "dermatolog", "hearing", "pediatric dent"))


class Refuge:
    def __init__(self, sim):
        self.sim = sim
        self.places: dict = {}                    # building -> its record
        self.heard = np.zeros(sim.H.n, bool)      # has heard where to go
        self.named = False

    @property
    def on(self) -> bool:
        return bool(self.sim.cfg.get("refuge", {}).get("enabled", False))

    @property
    def cfg(self):
        return self.sim.cfg.refuge

    # ------------------------------------------------------------ the broadcast names them
    def _name(self) -> None:
        sim = self.sim
        wb = sim.world.b
        c = self.cfg
        self.named = True
        t = wb["type"]
        cap = wb["cap"].astype(float)
        picks = []
        for kinds, label in (((B_HOSPITAL,), "hospital"), ((B_CLINIC,), "hospital")):
            if picks:
                break
            cand = np.flatnonzero(np.isin(t, kinds) & ~sim.b_breached & (sim.z_in_b == 0))
            # a dentist's or an eye doctor's is no place to send the hurt
            cand = np.array([b for b in cand if not _specialist(sim.world.b_names.get(int(b), ""))], dtype=np.int64)
            if len(cand):
                picks.append((int(cand[np.argmax(cap[cand])]), label))
        # shelters where the people are: each time, the school or church with the most people within
        # `cover_m` of it who aren't already that close to one named (the hospital is for the hurt)
        H = sim.H
        live = H.alive & (H.mode != M_ESCAPED)
        px, py = H.x[live].astype(float), H.y[live].astype(float)
        r = float(c.cover_m)
        covered = np.zeros(len(px), bool)
        cand = np.flatnonzero(np.isin(t, (B_SCHOOL, B_CHURCH)) & ~sim.b_breached & (sim.z_in_b == 0))
        for _ in range(int(c.shelters)):
            if not len(cand):
                break
            gain = np.array([int((~covered & (np.hypot(px - wb["x"][b], py - wb["y"][b]) < r)).sum()) for b in cand])
            gain = gain + cap[cand] / 1000.0             # a tie goes to the bigger building
            k = int(np.argmax(gain))
            if gain[k] < float(c.min_people):
                break
            b = int(cand[k])
            picks.append((b, "shelter"))
            covered |= np.hypot(px - wb["x"][b], py - wb["y"][b]) < r
            cand = np.delete(cand, k)
        for b, kind in picks:
            self.places[b] = {"kind": kind, "name": sim.world.building_label(b), "t": sim.tick, "open": True,
                              "fell": -1, "before": set(sim.people_in(b)), "arrived": set(), "turned": [],
                              "peak": 0, "toll": False}
            sim.log.ev("refuge_named", bld=b, kind=kind, name=self.places[b]["name"])

    # ------------------------------------------------------------ every other tick
    def tick(self) -> None:
        sim = self.sim
        if sim.tick % 2:
            return
        c = self.cfg
        if not self.named:
            if sim.alert_tick >= 0 and sim.tick - sim.alert_tick >= float(c.announce_hours) * 60 / sim.dt_min:
                self._name()
            return
        if not self.places:
            return
        H = sim.H
        rng = sim.rng
        live = any(p["open"] for p in self.places.values())
        if live:
            self._spread()
        for b, p in self.places.items():
            ppl = sim.people_in(b)
            if p["open"]:
                for q in ppl:
                    if q not in p["arrived"] and q not in p["before"] and H.home[q] != b and H.work[q] != b \
                            and H.mode[q] == M_INSIDE:
                        p["arrived"].add(q)
                        sim.log.ev("reached_refuge", a=int(q), bld=b)
                p["peak"] = max(p["peak"], len(ppl))
                if sim.z_in_b[b] >= int(c.fall_z) or (sim.b_breached[b] and sim.z_in_b[b] > 0):
                    p["open"] = False
                    p["fell"] = sim.tick
                    p["at_fall"] = set(ppl)
                    active = {int(sim.Z.person[z]) for z in sim.zombies_in(b)}
                    source = next((q for q in reversed(p["turned"]) if q in active), None)
                    how = "turned_inside" if source is not None else "overrun"
                    sim.log.ev("refuge_fell", bld=b, name=p["name"], kind=p["kind"], how=how, n_inside=len(ppl),
                               peak=p["peak"], a=source, occupants=ppl[:30])
                elif sim.tick - p["t"] >= float(c.close_hours) * 60 / sim.dt_min:
                    p["open"] = False
                    sim.log.ev("refuge_closed", bld=b, name=p["name"], kind=p["kind"], n_inside=len(ppl), peak=p["peak"])
            if p["fell"] >= 0 and not p["toll"] and (p["arrived"] or p.get("at_fall")) and sim.tick - p["fell"] >= float(c.toll_hours) * 60 / sim.dt_min:
                p["toll"] = True
                came = sorted(p["arrived"] | p.get("at_fall", set()))
                dead = [q for q in came if not H.alive[q]]
                sim.log.ev("refuge_toll", bld=b, name=p["name"], came=len(came), dead=len(dead),
                           alive=len(came) - len(dead), lost=dead[:30])

    def _spread(self) -> None:
        """The broadcast, the people in the same building, and family on the phone."""
        sim = self.sim
        H = sim.H
        c = self.cfg
        rng = sim.rng
        heard = self.heard
        awake = H.alive & H.aware & ~H.asleep & (H.mode != M_ESCAPED)
        tv = np.zeros(H.n, bool)
        ins = H.b >= 0
        tv[ins] = sim.util.b_power[H.b[ins]]
        tv |= (H.radio > 0) & (sim.tick < sim.radio_off_tick)
        heard |= awake & tv & (rng.random(H.n) < float(c.broadcast_p))
        inside = awake & ins & (H.mode == M_INSIDE)
        if inside.any():
            has = np.zeros(sim.world.n_b, bool)
            has[H.b[inside & heard]] = True
            heard |= inside & has[np.maximum(H.b, 0)] & (rng.random(H.n) < float(c.talk_p))
        if sim.phones_ok():
            hh = H.hh
            hk = np.zeros(int(hh.max()) + 1, bool)
            hk[hh[awake & heard]] = True
            heard |= awake & hk[hh] & (rng.random(H.n) < float(c.phone_p))

    def on_turned(self, p: int, b: int) -> None:
        r = self.places.get(b)
        if r is not None and r["open"]:
            r["turned"].append(int(p))

    # ------------------------------------------------------------ the pull of it (ai.options)
    def options(self, i: int, c, add, req_out: float) -> None:
        if not self.heard[i] or not self.places:
            return
        sim = self.sim
        H = sim.H
        cf = self.cfg
        wb = sim.world.b
        here = self.places.get(c.b) if c.inside else None
        if here is not None and here["open"]:
            add(A_STAY, float(cf.stay), 0)          # they said to come here and wait
            return
        kn = sim.know
        best, bs = -1, 0.0
        for b, p in self.places.items():
            if not p["open"] or sim.b_occ[b] >= float(cf.cap_mult) * float(wb["cap"][b]):
                continue
            d = math.hypot(float(wb["x"][b] - H.x[i]), float(wb["y"][b] - H.y[i]))
            s = 1.0 / (1.0 + d / float(cf.reach_m))
            if p["kind"] == "hospital":
                hurt = float(H.injury[i]) > 1.0 or (kn.on and i in kn.shrugged) or bool(H.wound_inf[i])
                s *= 2.0 if hurt else 0.6
            if s > bs:
                best, bs = b, s
        if best < 0:
            return
        s = float(cf.pull) * bs * max(0.2, 1.3 - float(H.independence[i]) / 10)
        if kn.on and kn.frail()[i]:
            s *= 1.4
        if c.family_apart:
            s *= 0.6                       # not without the rest of the family
        if any(H.dependent[m] or H.age[m] < 13 for m in H.hh_members[H.hh[i]] if m != i and H.alive[m]):
            s *= 1.3                       # somewhere official, for the children
        if c.gsize <= 1 and c.people_here <= 1:
            s *= 1.3                       # alone
        if kn.on and kn.level[i] >= 3:
            s *= 0.4                       # they know what a crowd of the frightened and the bitten comes to
        if c.inside and c.food_days > 3 and c.water_days > 2:
            s *= 0.6
        if c.danger >= 3:
            s *= 0.4
        add(A_SEEK_SAFE, s, max(0.5, req_out - 0.5), best)
