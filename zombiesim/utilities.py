"""The rest of Texas, the power grid and the town's water.

Nobody in the sim lives outside the county, so the outside is one number:
how hard the rest of the state is struggling (`stress`, 0 to 1). It follows
the county's own losses, the best evidence of what this strain does to a
place, scaled by how far the virus has got beyond the county line
(`presence`, drawn per seed). A strain the county beats, or one that never
left it, leaves Texas working: the grid stays up, and line crews and fuel
trucks come in under escort, a COVID-style response to a hot zone. A strain
that guts the county while it is loose across the state takes Texas down
with it: rolling blackouts, then no grid at all.

Power reaches buildings through feeders (squares of `power.feeder_km`).
Feeders fault (storms, wear, a car into a pole) and stay dark until a crew
can get in, which needs crews to be coming at all and the dead to be thin
on the ground there.

The water plant treats the town's water while it has power (or diesel for
its generator) and an operator who still comes in. Its operators are people
from the county, with the job "water plant operator". The water towers hold
about a day and a half once it stops. Wells in the country need power for
their pumps; hand pumps and farm wells don't (sim.water_ok).

`outside.mode: collapse` keeps the old fixed timers instead: the grid goes on
a random day in `time.power_fail_day`, the water a few days later.
"""
from __future__ import annotations

import math

import numpy as np

from .constants import (B_BUNKER, B_DOCK, B_FACTORY, B_OFFICE, B_SHED, B_STORE, J_CLERK, J_FACTORY, J_NONE,
                        J_OFFICE, J_WATER, M_ESCAPED)

PHASES = ["contained", "strained", "emergency", "collapse"]


class Utilities:
    def __init__(self, sim):
        self.sim = sim
        cfg = sim.cfg
        w = sim.world
        self.oc, self.pc, self.wc = cfg.outside, cfg.power, cfg.water
        self.rng = np.random.default_rng([sim.seed, 55])
        self.tph = max(1, int(round(60 / sim.dt_min)))          # ticks per hour
        self.mode = str(self.oc.mode)
        self.phase_at = [0.0, float(self.oc.strained_at), float(self.oc.blackouts_at), float(self.oc.grid_fails_at)]

        # how far the virus is loose beyond the county
        pres = self.oc.presence
        if pres == "auto":
            odds = np.array(self.oc.presence_odds, float)
            k = int(self.rng.choice(len(odds), p=odds[:, 1] / odds[:, 1].sum()))
            pres = odds[k, 0]
        self.presence = float(pres)
        self.stress = 0.0
        self.phase = 0
        self.grid_up = True
        self.grid_down_tick = None
        self._over_since = None
        self._blackouts_logged = False
        self._announced = False

        # feeders: squares of the map; every building hangs off one
        cell = float(self.pc.feeder_km) * 1000.0
        self.cell = cell
        self.nxc = int(w.width // cell) + 1
        key = (w.b["y"] // cell).astype(np.int64) * self.nxc + (w.b["x"] // cell).astype(np.int64)
        self.keys, self.b_feeder = np.unique(key, return_inverse=True)
        self.nf = len(self.keys)
        self.f_x = ((self.keys % self.nxc) + 0.5) * cell
        self.f_y = ((self.keys // self.nxc) + 0.5) * cell
        self.f_nb = np.bincount(self.b_feeder, minlength=self.nf)
        self.f_on = np.ones(self.nf, bool)          # line intact
        self.f_shed = np.zeros(self.nf, bool)       # rolling blackout this hour
        self.f_ready = np.zeros(self.nf, np.int64)  # earliest tick a crew can have it fixed
        self.f_cause = [""] * self.nf
        self.f_zombies = np.zeros(self.nf, np.int32)
        self.b_power = np.ones(w.n_b, bool)
        self.outages: list = []                     # [feeder, t0, t1, cause] for the viewer
        self._open: dict = {}                        # feeder -> (t0, cause)
        self.next_storm = self._storm_after(0)
        self.repairs = 0
        self.faults = 0

        # the water plant
        self.plant = self._find_plant()
        self.f_critical = np.zeros(self.nf, bool)
        for role in ("water_plant", "hospital"):
            b = w.pois.get(role, -1)
            if b >= 0:
                self.f_critical[self.b_feeder[b]] = True
        self.operators = self._hire_operators()
        self.op_quit = np.zeros(len(self.operators), bool)
        self.plant_fuel = float(self.wc.plant_gen_hours)
        self.plant_on_gen = False
        self.plant_running = True
        self.plant_why = ""
        self.outside_staff = False
        self.last_delivery = 0
        self.deliveries = 0
        self.storage = float(self.wc.storage_hours)
        self.water_on = True
        self.water_fail_tick = None
        self.water_back = 0
        self.water_off: list = []                   # [t0, t1] while the town's taps are dry
        self.daily: list = []

    # ------------------------------------------------------------ setup
    def _storm_after(self, t: int) -> int:
        days = self.rng.exponential(float(self.pc.storm_every_days))
        return t + max(1, int(days * self.sim.ticks_per_day))

    def _find_plant(self) -> int:
        """The water treatment plant: tagged on the map, or the likeliest building by the
        lake nearest the county seat."""
        w = self.sim.world
        if w.pois.get("water_plant", -1) >= 0:
            return int(w.pois["water_plant"])
        seat = next((t for t in w.towns if t.get("seat") or t["name"] == w.seat), w.towns[0])
        deep = getattr(w, "deep", w.water)
        iy, ix = np.nonzero(deep)
        if len(ix):
            dx = (ix + 0.5) * w.water_cell - seat["x"]
            dy = (iy + 0.5) * w.water_cell - seat["y"]
            k = int(np.argmin(dx * dx + dy * dy))
            lx, ly = (ix[k] + 0.5) * w.water_cell, (iy[k] + 0.5) * w.water_cell
            if math.hypot(lx - seat["x"], ly - seat["y"]) > 20000:
                lx, ly = seat["x"], seat["y"]
        else:
            lx, ly = seat["x"], seat["y"]
        taken = set(int(v) for v in w.pois.values())
        cand = np.flatnonzero(np.isin(w.b["type"], (B_FACTORY, B_OFFICE, B_STORE)))
        cand = cand[[int(c) not in taken for c in cand]]
        if len(cand) == 0:
            cand = np.flatnonzero(~np.isin(w.b["type"], (B_BUNKER, B_DOCK, B_SHED)))
        d = np.hypot(w.b["x"][cand] - lx, w.b["y"][cand] - ly)
        b = int(cand[int(np.argmin(d))])
        w.pois["water_plant"] = b
        w.b_names[b] = f"the {seat['name']} water treatment plant"
        return b

    def _hire_operators(self) -> np.ndarray:
        """A handful of people from the county run the plant, in shifts."""
        sim = self.sim
        H, w = sim.H, sim.world
        px, py = w.b["x"][self.plant], w.b["y"][self.plant]
        home_d = np.hypot(w.b["x"][H.home] - px, w.b["y"][H.home] - py)
        ok = (H.age >= 22) & (H.age <= 63) & np.isin(H.job, (J_NONE, J_FACTORY, J_OFFICE, J_CLERK)) & (home_d < 12000)
        cand = np.flatnonzero(ok)
        n = min(int(self.wc.operators), len(cand))
        ops = np.sort(self.rng.choice(cand, n, replace=False)) if n else np.zeros(0, np.int64)
        for k, i in enumerate(ops):
            H.job[i] = J_WATER
            H.work[i] = self.plant
            H.shift[i] = k % 3
        return ops.astype(np.int64)

    # ------------------------------------------------------------ queries
    def phones_ok(self) -> bool:
        # cell towers ride out a local outage on batteries; once the grid is gone they follow it
        return self.grid_down_tick is None or self.sim.tick < self.grid_down_tick + 6

    def power_at(self, b) -> np.ndarray | bool:
        return self.b_power[b]

    def all_on(self) -> bool:
        return self.grid_up and bool(self.f_on.all()) and not self.f_shed.any()

    # ------------------------------------------------------------ each tick
    def tick(self) -> None:
        sim = self.sim
        t = sim.tick
        if t % self.tph == 0:
            self._hourly()
        # the plant's generator burns while the plant runs without the grid
        if self.plant_running and self.plant_on_gen:
            self.plant_fuel = max(0.0, self.plant_fuel - sim.dt_min / 60.0)

    def emit(self) -> None:
        """The plant's generator is loud (called while the sim builds its sounds)."""
        sim = self.sim
        if self.plant_running and self.plant_on_gen:
            r, loud = sim.cfg.sound.generator
            w = sim.world
            b = self.plant
            sim.sound.emit_many(w.b["x"][b:b + 1], w.b["y"][b:b + 1], r, loud, sim.SND["generator"], np.array([b]))

    def on_crash(self, x: float, y: float) -> None:
        if self.mode != "model" or self.rng.random() >= float(self.pc.crash_fault):
            return
        key = int(y // self.cell) * self.nxc + int(x // self.cell)
        f = int(np.searchsorted(self.keys, key))
        if f < self.nf and self.keys[f] == key and self.f_on[f]:
            self._fault(np.array([f]), "a car hit a power pole")

    # ------------------------------------------------------------ hourly
    def _hourly(self) -> None:
        sim = self.sim
        t = sim.tick
        if self.mode == "collapse":
            self._timers()
        else:
            self._outside()
            self._zombies_per_feeder()
            self._faults()
            self._repairs()
            self._rolling()
        self.b_power = self.grid_up & (self.f_on & ~self.f_shed)[self.b_feeder]
        self._plant()
        if t % sim.ticks_per_day == 0:
            self.daily.append({"day": sim.day, "stress": round(self.stress, 3), "grid": self.grid_up,
                               "powered": round(float(self.b_power.mean()), 3), "water": self.water_on,
                               "plant": self.plant_running, "fuel": round(self.plant_fuel, 1),
                               "operators": int(self._operators_left().sum())})

    def _timers(self) -> None:
        """outside.mode: collapse -- the old fixed days."""
        sim = self.sim
        if self.grid_up and sim.tick >= sim.power_fail_tick:
            self.stress = 1.0
            self._grid_down("the power goes off across the county")

    def _outside(self) -> None:
        """Texas follows the county: its losses, scaled by how far the virus has spread."""
        sim = self.sim
        H = sim.H
        oc = self.oc
        gone = int(((~H.alive) & (H.mode != M_ESCAPED)).sum() + (H.alive & H.infected & (H.mode != M_ESCAPED)).sum())
        loss = gone / max(1, H.n)
        severity = min(1.0, loss / float(oc.loss_for_collapse))
        # Outside incidents can keep the state under pressure even after a local recovery.
        target = min(1.0, self.presence * severity + sim.evacuation.pressure)
        days = float(oc.follow_days_up if target > self.stress else oc.follow_days_down)
        self.stress += (target - self.stress) * min(1.0, 1.0 / (24.0 * max(0.05, days)))
        if sim.alert_tick >= 0 and not self._announced:
            self._announced = True
            if self.presence <= 0.05 and not sim.evacuation.incidents:
                note = "the radio says it is only here: the rest of Texas is fine and watching Navarro"
            elif self.presence < 0.5:
                note = "the radio says there are cases in a few other counties, all of them being dealt with"
            else:
                note = "the radio says it is in Dallas, Waco and Houston too; the governor calls out the Guard"
            sim.log.ev("outside", presence=round(self.presence, 2), stress=round(self.stress, 3), note=note)
        ph = max(k for k, a in enumerate(self.phase_at) if self.stress >= a)
        if ph != self.phase:
            up = ph > self.phase
            notes = {
                (1, True): "the news from outside gets worse: hospitals in other counties are filling up",
                (2, True): "outside the county, the state is in a full emergency: the National Guard is everywhere and stretched thin",
                (3, True): "the radio goes quiet about the rest of Texas; the cities are going the way of the county",
                (0, False): "the news from outside is calmer: the state says it has things in hand",
                (1, False): "the state says the worst is past, outside the county",
                (2, False): "the state is pulling itself together, outside the county",
            }
            sim.log.ev("outside", phase=PHASES[ph], stress=round(self.stress, 3), note=notes.get((ph, up), ""))
            self.phase = ph
        # the grid: it holds unless the state as a whole is going under
        if self.grid_up:
            if self.stress >= float(oc.grid_fails_at):
                self._over_since = sim.tick if self._over_since is None else self._over_since
                if sim.tick - self._over_since >= float(oc.grid_fail_hold_days) * sim.ticks_per_day:
                    self._grid_down("the grid goes down: the power is off across the county, and across most of Texas")
            else:
                self._over_since = None

    def _grid_down(self, note: str) -> None:
        sim = self.sim
        self.grid_up = False
        self.grid_down_tick = sim.tick
        for f in list(self._open):
            self._close(f)
        self.outages.append([-1, sim.tick, None, "grid"])
        sim.log.ev("power_out", note=note)

    def _zombies_per_feeder(self) -> None:
        Z = self.sim.Z
        a = np.flatnonzero(Z.alive)
        self.f_zombies[:] = 0
        if len(a) == 0:
            return
        key = (Z.y[a] // self.cell).astype(np.int64) * self.nxc + (Z.x[a] // self.cell).astype(np.int64)
        f = np.searchsorted(self.keys, key)
        f = np.minimum(f, self.nf - 1)
        hit = self.keys[f] == key
        np.add.at(self.f_zombies, f[hit], 1)

    def _fault(self, fs: np.ndarray, cause: str) -> None:
        sim = self.sim
        lo, hi = self.pc.repair_hours
        for f in fs:
            f = int(f)
            if not self.f_on[f]:
                continue
            self.f_on[f] = False
            self.f_cause[f] = cause
            self.f_ready[f] = sim.tick + int(self.rng.uniform(lo, hi) * self.tph)
            self._open[f] = (sim.tick, cause)
            self.faults += 1
            if sim.alert_tick >= 0 and self.f_nb[f] >= 20:
                sim.log.ev("power_fault", feeder=f, x=round(float(self.f_x[f])), y=round(float(self.f_y[f])),
                           n=int(self.f_nb[f]), cause=cause)

    def _close(self, f: int) -> None:
        t0, cause = self._open.pop(f)
        self.outages.append([f, t0, self.sim.tick, cause])

    def _faults(self) -> None:
        sim = self.sim
        if not self.grid_up:
            return
        on = np.flatnonzero(self.f_on)
        p = float(self.pc.fault_per_day) / 24.0
        self._fault(on[self.rng.random(len(on)) < p], "a line came down")
        if sim.tick >= self.next_storm:
            self.next_storm = self._storm_after(sim.tick)
            lo, hi = self.pc.storm_fault
            share = float(self.rng.uniform(lo, hi))
            hit = on[self.rng.random(len(on)) < share]
            self._fault(hit, "a thunderstorm")
            sim.log.ev("storm", n=int(len(hit)), share=round(share, 2),
                       note=f"a line of thunderstorms crosses the county; the power goes out in {len(hit)} places")

    def crews_coming(self) -> float:
        """Share of the usual line crews that can still be sent in."""
        if not self.grid_up:
            return 0.0
        return max(0.0, 1.0 - self.stress / float(self.oc.crews_until))

    def _repairs(self) -> None:
        sim = self.sim
        down = np.flatnonzero(~self.f_on)
        if len(down) == 0:
            return
        cap = self.crews_coming()
        if cap <= 0:
            return
        safe_n = np.where(self.f_critical[down], 3, 1) * int(self.pc.crew_safe_zombies)
        ok = (sim.tick >= self.f_ready[down]) & (self.f_zombies[down] <= safe_n) & (self.rng.random(len(down)) < cap)
        for f in down[ok]:
            f = int(f)
            self.f_on[f] = True
            self._close(f)
            self.repairs += 1
            if sim.alert_tick >= 0 and self.f_nb[f] >= 20:
                sim.log.ev("power_restored", feeder=f, x=round(float(self.f_x[f])), y=round(float(self.f_y[f])),
                           n=int(self.f_nb[f]), note="a line crew under escort gets the power back on")

    def _rolling(self) -> None:
        """Rolling blackouts in the evening peak while the state grid is strained."""
        sim = self.sim
        lo, hi = float(self.oc.blackouts_at), float(self.oc.grid_fails_at)
        h = sim.hour
        was = self.f_shed.copy()
        self.f_shed[:] = False
        if self.grid_up and lo <= self.stress and 16.5 <= h < 22.5:
            share = 0.15 + 0.45 * min(1.0, (self.stress - lo) / max(0.01, hi - lo))
            self.f_shed[self.rng.random(self.nf) < share] = True
            if not self._blackouts_logged:
                self._blackouts_logged = True
                sim.log.ev("blackouts", note="rolling blackouts: the state grid can't carry the evening load")
        for f in np.flatnonzero(self.f_shed & ~was):
            if self.f_on[f] and int(f) not in self._open:
                self._open[int(f)] = (sim.tick, "rolling blackout")
        for f in np.flatnonzero(was & ~self.f_shed):
            if int(f) in self._open and self._open[int(f)][1] == "rolling blackout":
                self._close(int(f))

    # ------------------------------------------------------------ the water plant
    def _operators_left(self) -> np.ndarray:
        H = self.sim.H
        ops = self.operators
        return H.alive[ops] & (H.mode[ops] != M_ESCAPED) & ~self.op_quit

    def _plant(self) -> None:
        sim = self.sim
        H, w = sim.H, sim.world
        wc = self.wc
        b = self.plant
        if b < 0:
            return
        px, py = float(w.b["x"][b]), float(w.b["y"][b])
        z_near = float(sim.z_cnt3[sim.sound.cells(px, py)]) if sim.tick else 0.0
        overrun = z_near >= float(wc.plant_overrun_zombies)
        # operators: alive, still around, not cornered where they are, and still willing
        ops = self.operators
        if sim.tick % sim.ticks_per_day == 0 and sim.alert_tick >= 0 and len(ops):
            lo, hi = wc.operator_quit_per_day
            q = float(lo) + (float(hi) - float(lo)) * self.stress
            quit_ = self._operators_left() & (self.rng.random(len(ops)) < q)
            self.op_quit |= quit_
            for i in ops[quit_]:
                sim.log.ev("quit_post", a=int(i), bld=b, note="stops going in to the water plant")
        left = self._operators_left()
        if len(ops):
            d = np.hypot(H.x[ops] - px, H.y[ops] - py)
            cornered = (H.b[ops] >= 0) & ((sim.z_in_b[np.maximum(H.b[ops], 0)] > 0) | (sim.b_pressure[np.maximum(H.b[ops], 0)] > 0))
            can = left & (d < 20000) & ~cornered
        else:
            can = np.zeros(0, bool)
        staffed = bool(can.any())
        # with its own people gone, a working state sends operators in under escort
        outside = not staffed and self.crews_coming() > 0.5 and self.mode == "model"
        if outside != self.outside_staff and sim.alert_tick >= 0:
            if outside:
                sim.log.ev("outside_staff", bld=b, note="the state sends operators in under escort to keep the water plant going")
            self.outside_staff = outside
        staffed = (staffed or outside) and not overrun
        grid = bool(self.b_power[b])
        # fuel trucks for the generator while the state still sends them
        if self.mode == "model" and self.crews_coming() > 0.3 and not overrun and \
                sim.tick - self.last_delivery >= float(wc.delivery_every_hours) * self.tph and \
                self.plant_fuel < float(wc.plant_gen_hours) * 0.75:
            self.plant_fuel = float(wc.plant_gen_hours)
            self.last_delivery = sim.tick
            self.deliveries += 1
            if self.deliveries == 1:
                sim.log.ev("fuel_delivery", bld=b, note="an escorted tanker tops up the water plant's generator")
        powered = grid or self.plant_fuel > 0
        self.plant_on_gen = staffed and not grid and self.plant_fuel > 0
        running = staffed and powered
        if self.mode == "collapse" and sim.tick >= sim.water_fail_tick:
            running = False
            self.storage = 0.0
        why = "" if running else ("the undead are all around it" if overrun else
                                  "nobody is left to run it" if not staffed else "no power and no diesel")
        if running != self.plant_running:
            if running:
                sim.log.ev("plant_on", bld=b, note="the water plant is running again")
            else:
                sim.log.ev("plant_off", bld=b, why=why, note=f"the water plant stops: {why}")
            self.plant_running = running
        self.plant_why = why
        # the water towers carry the town for a while after the plant stops
        if running:
            self.storage = min(float(wc.storage_hours), self.storage + 3.0)
        else:
            self.storage = max(0.0, self.storage - 1.0)
        on = self.storage > 0
        if on != self.water_on:
            self.water_on = on
            if not on:
                if self.water_fail_tick is None:
                    self.water_fail_tick = sim.tick
                self.water_off.append([sim.tick, None])
                sim.log.ev("water_out", note=f"water pressure in town fails ({why})")
            else:
                self.water_back += 1
                if self.water_off:
                    self.water_off[-1][1] = sim.tick
                sim.log.ev("water_back", note="water comes back on in town")

    # ------------------------------------------------------------ output
    def summary(self, final: bool = True) -> dict:
        """The utilities' story. `final` (the end of the run) also closes the outages still open;
        mid-run (progress.json) it only reads."""
        sim = self.sim
        if final:
            for f in list(self._open):
                t0, cause = self._open.pop(f)
                self.outages.append([f, t0, None, cause])
        tpd = sim.ticks_per_day
        return {
            "mode": self.mode, "presence": round(self.presence, 2), "stress_end": round(self.stress, 3), "incident_pressure": round(self.sim.evacuation.pressure, 3),
            "grid_down_day": None if self.grid_down_tick is None else round(self.grid_down_tick / tpd, 1),
            "water_fail_day": None if self.water_fail_tick is None else round(self.water_fail_tick / tpd, 1),
            "water_back": self.water_back, "plant": int(self.plant), "operators": [int(i) for i in self.operators],
            "faults": self.faults, "repairs": self.repairs, "deliveries": self.deliveries,
            "daily": self.daily,
        }

    def power_json(self) -> dict:
        """For the viewer: the feeder grid and every outage."""
        return {"cell": self.cell, "nxc": self.nxc, "keys": [int(k) for k in self.keys],
                "outages": [[int(f), int(t0), None if t1 is None else int(t1), c] for f, t0, t1, c in self.outages],
                "grid_down_tick": self.grid_down_tick, "water_off": self.water_off,
                "plant": int(self.plant)}
