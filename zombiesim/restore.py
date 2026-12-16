"""Making a broken-into building whole again (story task 12, opt-in: `restore.on`, off by default).

Once the undead have broken into a building it stays broken in the base sim: it is never a refuge,
an enclave or a safe home again, and anyone who goes back in finds the door gone. With this on, people
who are back inside such a building can rehang and board the door, if they are able to:

  eligible   the building was breached; no undead inside it or at its walls; it is daytime; at least
             `min_hands` grown-ups able to work (not badly hurt) are inside, the handiest with mechanic
             skill of at least `min_skill`; there is food there for them for `min_food_days`; and it
             has not been tried in the last `cooldown_days`
  cost       the crew's `hours` of work, hammering the whole time (the noise carries, and can draw the
             undead), and a day's wait before another try if it fails
  failure    the undead come in or to the walls while they work, or everyone leaves (interrupted); or the
             work does not hold (a chance that falls with the lead's mechanic skill)
  success    the building is no longer breached: its door shut, its walls at `hp_frac` of their first
             strength, so it can be held, taken in at, and chosen as a refuge again

Events: restore_start (a = the lead, bld, people = the crew), restored (a, bld, people, hours) and
restore_failed (a, bld, why). Draws come from its own random stream, so turning it on does not shift
anyone else's, and with it off nothing here runs at all."""
from __future__ import annotations

import numpy as np

from .constants import M_INSIDE


class Restore:
    def __init__(self, sim):
        self.sim = sim
        c = sim.cfg.get("restore") or {}
        self.on = bool(c.get("on", False))
        self.min_hands = int(c.get("min_hands", 2))
        self.min_skill = float(c.get("min_skill", 4.0))
        self.min_food_days = float(c.get("min_food_days", 2.0))
        self.hours = int(c.get("hours", 4))
        self.cooldown = int(float(c.get("cooldown_days", 1.0)) * 288)
        self.p_base = float(c.get("p_base", 0.55))
        self.p_per_skill = float(c.get("p_per_skill", 0.07))
        self.hp_frac = float(c.get("hp_frac", 0.7))
        self.jobs: dict[int, dict] = {}          # building -> {t0, lead, crew}
        self.tried: dict[int, int] = {}          # building -> tick of the last try that failed
        self.rng = np.random.default_rng([int(sim.seed), 41])
        self.done = 0
        self.failed = 0

    # ---------------------------------------------------------------- who could do it
    def crew(self, b: int):
        """(lead, crew, why-not): the grown-ups able to work in b, or the reason nobody can start."""
        sim, H = self.sim, self.sim.H
        if not sim.b_breached[b]:
            return None, [], "not broken into"
        if sim.z_in_b[b] > 0 or sim.b_pressure[b] > 0:
            return None, [], "the undead are there"
        ppl = [p for p in sim.people_in(b) if H.age[p] >= 16 and float(H.injury[p]) < 6]
        if len(ppl) < self.min_hands:
            return None, ppl, "not enough hands"
        lead = max(ppl, key=lambda p: (float(H.mechanic[p]), -p))
        if float(H.mechanic[lead]) < self.min_skill:
            return None, ppl, "nobody handy enough"
        if float(sim.world.b["food"][b]) < self.min_food_days * len(sim.people_in(b)):
            return None, ppl, "not enough food to stay and work"
        return int(lead), [int(p) for p in ppl], None

    # ---------------------------------------------------------------- once an hour
    def hourly(self) -> None:
        sim = self.sim
        if not self.on or sim.is_night:
            return
        for b in list(self.jobs):
            self._work(b)
        cand = np.flatnonzero(sim.b_breached & (sim.b_occ >= self.min_hands) & (sim.z_in_b == 0) & (sim.b_pressure == 0))
        for b in cand.tolist():
            if b in self.jobs or sim.tick - self.tried.get(b, -10 ** 9) < self.cooldown:
                continue
            lead, crew, why = self.crew(b)
            if why is None:
                self.jobs[b] = {"t0": sim.tick, "lead": lead, "crew": crew}
                sim.log.ev("restore_start", a=lead, bld=int(b), people=crew)

    def _work(self, b: int) -> None:
        sim, H, J = self.sim, self.sim.H, self.jobs[b]
        here = [p for p in J["crew"] if H.alive[p] and H.b[p] == b and H.mode[p] == M_INSIDE]
        if sim.z_in_b[b] > 0 or sim.b_pressure[b] > 0 or len(here) < self.min_hands:
            why = "the undead came" if sim.z_in_b[b] > 0 or sim.b_pressure[b] > 0 else "the crew left"
            return self._fail(b, J, why)
        wb = sim.world.b
        r, loud = sim.cfg.sound.hammering
        sim.sound.emit(wb["x"][b], wb["y"][b], r, loud, sim.SND["hammering"], b)
        sim.note_noise("hammering", wb["x"][b], wb["y"][b], J["lead"], b)
        sim.b_noise_tick[b] = sim.tick
        if sim.tick - J["t0"] < self.hours * 12:
            return
        lead = J["lead"] if J["lead"] in here else max(here, key=lambda p: (float(H.mechanic[p]), -p))
        p = min(0.95, max(0.1, self.p_base + self.p_per_skill * (float(H.mechanic[lead]) - self.min_skill)))
        if self.rng.random() >= p:
            return self._fail(b, J, "the work did not hold")
        sim.b_breached[b] = False
        sim.b_open[b] = False
        sim.b_hp[b] = max(float(sim.b_hp[b]), float(wb["hp"][b]) * self.hp_frac)
        self.done += 1
        sim.log.ev("restored", a=int(lead), bld=int(b), people=[int(p) for p in here], hours=round((sim.tick - J["t0"]) / 12, 1))
        del self.jobs[b]

    def _fail(self, b: int, J: dict, why: str) -> None:
        self.failed += 1
        self.tried[b] = self.sim.tick
        self.sim.log.ev("restore_failed", a=int(J["lead"]), bld=int(b), why=why)
        del self.jobs[b]

    def summary(self) -> dict:
        return {"restored": self.done, "failed": self.failed}
