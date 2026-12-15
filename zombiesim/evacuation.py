"""Fates beyond the map. No local bodies or actors are created by an outside turn."""
from __future__ import annotations

import heapq
import math
import numpy as np

from .constants import A_STAY, M_ESCAPED, M_WALK, D_TURNED


class Evacuation:
    def __init__(self, sim):
        self.sim = sim
        self.rng = np.random.default_rng([sim.seed, 89])
        self.queue = []
        self.closed = {}               # exit name -> earliest tick it can be used again
        self.screen_until = -1
        self.held = {}                 # traveller -> screening expiry
        self.returned = set()
        self.rest_until = {}
        self.incidents = 0
        self.pressure = 0.0
        self.departures = {}           # last departure tick, route and actual travelling party

    @property
    def cfg(self):
        return self.sim.cfg.get("evacuation", {})

    def ticks(self, hours):
        return max(1, round(hours * 60 / self.sim.dt_min))

    def ready(self, p):
        return max(self.held.get(p, 0), self.rest_until.get(p, 0)) <= self.sim.tick

    def blocked(self, name, party):
        """Checks affect the whole party. A vehicle waiting at the line rolls only once."""
        s = self.sim
        if self.closed.get(name, 0) > s.tick:
            return True
        if s.tick >= self.screen_until:
            return False
        for p in party:
            if not s.H.infected[p]:
                continue
            if abs(self.held.get(p, 0)) != self.screen_until:
                caught = self.rng.random() < self.cfg.get("screen_chance", .65)
                self.held[p] = self.screen_until if caught else -self.screen_until
                if caught:
                    s.log.ev("screened", a=int(p), exit=name, until=self.screen_until)
            if self.held[p] > 0:
                return True
        return False

    def leave(self, p, name, party):
        s = self.sim
        self.departures[p] = (s.tick, name, party)
        if s.H.infected[p]:
            heapq.heappush(self.queue, (max(s.tick, int(s.H.turn_tick[p])), "turn", p, s.tick))

    def step(self):
        s = self.sim
        H = s.H
        while self.queue and self.queue[0][0] <= s.tick:
            _, kind, p, left = heapq.heappop(self.queue)
            if self.departures.get(p, (None,))[0] != left:
                continue
            _, name, party = self.departures[p]
            if kind == "report":
                self._report(p, name, left)
            elif kind == "return":
                self._return(p, name, party, left)
            elif H.mode[p] == M_ESCAPED and H.alive[p] and H.infected[p]:
                H.alive[p] = False
                H.death[p] = D_TURNED
                H.death_tick[p] = s.tick
                travelling = s.tick - left < self.ticks(self.cfg.get("travel_hours", 3))
                s.log.ev("turned_outside", a=p, exit=name, travelling=travelling, left=left)
                if not self.cfg.get("consequences", True):
                    continue
                if travelling:
                    for q in party:
                        if H.mode[q] != M_ESCAPED or not H.alive[q] or H.infected[q]:
                            continue
                        if self.rng.random() < self.cfg.get("companion_chance", .25):
                            cfg = s.cfg.infection
                            minutes = np.clip(self.rng.lognormal(math.log(cfg.timer_median_min), cfg.timer_sigma),
                                              cfg.timer_min_min, cfg.timer_max_min)
                            H.infected[q] = True
                            H.bitten_tick[q] = s.tick
                            H.turn_tick[q] = s.tick + max(1, round(minutes / s.dt_min))
                            s.log.ev("bitten_outside", a=q, b=p, exit=name)
                            heapq.heappush(self.queue, (int(H.turn_tick[q]), "turn", q, left))
                if self.rng.random() < self.cfg.get("incident_chance", .45):
                    heapq.heappush(self.queue, (s.tick + self.ticks(self.cfg.get("report_hours", 6)),
                                                "report", p, left))

    def _report(self, p, name, left):
        s = self.sim
        self.incidents += 1
        self.pressure = min(1., self.pressure + self.cfg.get("stress_per_incident", .045))
        self.closed[name] = s.tick + self.ticks(self.cfg.get("closure_hours", 12))
        self.screen_until = s.tick + self.ticks(self.cfg.get("screen_hours", 24))
        s.log.ev("route_incident", a=p, exit=name, until=self.closed[name], screening=self.screen_until,
                 note=f"An evacuation center along {name} reports an outbreak. The route closes and other exits begin screening.")
        # One displaced travelling party per incident at most. Use real evacuees, never clones.
        if self.rng.random() >= self.cfg.get("return_chance", .35):
            return
        for q, (t, route, party) in reversed(self.departures.items()):
            if route != name or t < s.tick - 2 * s.ticks_per_day or q in self.returned:
                continue
            if self._can_return(party, t):
                heapq.heappush(self.queue, (s.tick + self.ticks(self.cfg.get("return_hours", 4)), "return", q, t))
                break

    def _can_return(self, party, left):
        H = self.sim.H
        return (all(H.mode[i] == M_ESCAPED and H.alive[i] and not H.infected[i]
                    and i not in self.returned and H.escaped_tick[i] == left for i in party)
                and any(not H.dependent[i] and H.age[i] >= 18 for i in party))

    def _return(self, p, name, party, left):
        if not self._can_return(party, left):
            return
        s = self.sim
        H = s.H
        leader = next(i for i in party if not H.dependent[i] and H.age[i] >= 18)
        for q in party:
            self.rest_until[q] = s.tick + s.ticks_per_day
            self.returned.add(q)
            H.mode[q] = M_WALK
            H.escaped_tick[q] = -1
            H.action[q] = A_STAY
            H.action_tick[q] = s.tick
            H.target_b[q] = -1
            H.moving[q] = False
            H.aware[q] = H.decide_now[q] = True
            H.asleep[q] = False
            H.x[q], H.y[q] = H.x[leader], H.y[leader]
            s.actions.tow[q] = leader if H.dependent[q] else -1
            s.actions.walked_out.discard(q)
            s.log.ev("returned", a=q, exit=name, x=round(float(H.x[q])), y=round(float(H.y[q])))

    def counts(self):
        H = self.sim.H
        away = H.mode == M_ESCAPED
        return dict(escaped=int(away.sum()), escaped_healthy=int((away & H.alive & ~H.infected).sum()),
                    escaped_infected=int((away & H.alive & H.infected).sum()),
                    turned_outside=int((away & ~H.alive).sum()), returned=len(self.returned),
                    outside_incidents=self.incidents)
