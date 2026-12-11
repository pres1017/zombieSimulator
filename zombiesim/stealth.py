"""Stealth: how close the undead have to be to notice someone outside (the `stealth:` block).

Without it, noticing is all or nothing: any of the undead within sight (35 m by day, 12 by
night) of someone walking gives chase, and any within `contact_m` closes for a fight, whoever
the person is and however they move.

With it, someone who moves carefully outdoors (they know the dead follow sound, they are aware,
and they aren't running for their lives; a scout always is) is noticed only closer in:

    reach = range x m,   m = 1.15 - 0.06 x stealth      (0.55 for the stealthiest, 1.15 for the clumsiest)
        + wound_w x injury / 10 + panic_w x panic + load_w if they carry a load + company_w per other person

Within half the reach the undead always notice; from there out to the reach the chance falls to
nothing, a draw for each of the undead each tick. So the careful can slip past a crowd that would
catch anyone else, and the wounded, the terrified, the laden and the crowd do worse.

Each person's stealth (0-10) comes from fitness, age, nerve, their eye with a rifle (the deer
hunters) and their work (deputies, farmers), with some noise of its own, drawn from a separate
stream so the rest of the run is unchanged; each trip out that they come back from adds to it.
With stealth.enabled=false a run is exactly as before.
"""
from __future__ import annotations

import numpy as np

from .constants import A_FLEE, J_DEPUTY, J_FARMER, M_WALK


class Stealth:
    def __init__(self, sim):
        self.sim = sim
        H = sim.H
        c = self.cfg
        self.on = bool(c.get("enabled", False))
        self.scouting = np.zeros(H.n, bool)       # out on a scouting trip: always careful (scout.py)
        self.trips = np.zeros(H.n, np.int16)      # trips out they came back from
        self.slipped_t = {}                       # person -> tick they last slipped past (for the log)
        rng = np.random.default_rng([int(sim.cfg.run.seed), 4242])
        age = H.age.astype(float)
        s = (1.0 + 0.35 * H.fitness + 0.2 * H.nerve + 0.15 * H.firearm
             + np.where(H.job == J_DEPUTY, 1.5, np.where(H.job == J_FARMER, 0.8, 0.0))
             - np.clip(age - 55, 0, None) * 0.08 - np.where(age < 10, 1.5, 0.0)
             + rng.normal(0.0, 1.0, H.n))
        self.base = np.clip(s, 0.0, 10.0).astype(np.float32)

    @property
    def cfg(self):
        return self.sim.cfg.get("stealth") or {}

    def level(self, i) -> np.ndarray:
        """Stealth now (0-10): what they were born with, and what their trips out have taught them."""
        return np.minimum(10.0, self.base[i] + float(self.cfg.get("per_trip", 0.4)) *
                          np.minimum(self.trips[i], int(self.cfg.get("max_trips", 8))))

    def careful(self, i) -> np.ndarray:
        """Moving carefully: on a scouting trip, or aware, knowing the dead follow sound, on foot and not running."""
        H = self.sim.H
        i = np.asarray(i)
        act = H.action[i]
        return self.scouting[i] | (H.aware[i] & H.knows_sound_rule[i] & (H.mode[i] == M_WALK) & (act != A_FLEE))

    def mult(self, i, company=None) -> np.ndarray:
        """How far out the undead notice each of i, as a share of the usual range (1 for the careless)."""
        H = self.sim.H
        c = self.cfg
        i = np.asarray(i)
        m = 1.15 - 0.06 * self.level(i)
        m = m + float(c.get("wound_w", 0.3)) * np.minimum(10.0, H.injury[i]) / 10.0
        m = m + float(c.get("panic_w", 0.3)) * np.clip((H.fear[i] - 6.0) / 4.0, 0.0, 1.0)
        m = m + np.where(H.food[i] + H.water[i] > float(c.get("load_days", 6.0)), float(c.get("load_w", 0.1)), 0.0)
        if company is not None:
            m = m + float(c.get("company_w", 0.12)) * np.minimum(np.maximum(company, 0), 4)
        m = np.clip(m, 0.35, 1.5)
        return np.where(self.careful(i), m, 1.0)

    def notices(self, d, reach, graded) -> np.ndarray:
        """Does each of the undead at distance d notice: certain within half the reach, fading to none
        at the reach; the hard cut at the reach where not graded (the careless)."""
        d = np.asarray(d, float)
        reach = np.asarray(reach, float)
        hard = d <= reach
        if not np.any(graded):
            return hard
        p = np.clip((reach - d) / np.maximum(0.5 * reach, 1e-6), 0.0, 1.0)
        out = hard.copy()
        g = np.flatnonzero(graded & hard)
        if len(g):
            out[g] = self.sim.rng.random(len(g)) < p[g]
        return out

    def slipped(self, i: int, n: int) -> None:
        """Log a careful person getting past the undead unseen (once in a few hours each)."""
        sim = self.sim
        t = self.slipped_t.get(i, -10 ** 9)
        if sim.tick - t < int(self.cfg.get("log_gap_ticks", 36)):
            return
        self.slipped_t[i] = sim.tick
        H = sim.H
        sim.counters["slipped_past"] = sim.counters.get("slipped_past", 0) + 1
        sim.log.ev("slipped_past", a=int(i), n=int(n), x=round(float(H.x[i])), y=round(float(H.y[i])),
                   scout=bool(self.scouting[i]) or None, night=bool(sim.is_night) or None)

    def back(self, i: int) -> None:
        """A trip out they came back from teaches them something."""
        self.trips[i] = min(int(self.trips[i]) + 1, 100)
