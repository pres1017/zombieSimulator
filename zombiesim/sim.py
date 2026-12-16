"""The simulation: one county, one bite, 100 days.

Each tick runs five steps in a fixed order, so the same seed and config
always produce the same log:

  1. World      clock, utilities failing, official alerts, cordon, generators
  2. Sound      collect every emitter and build the sound and light fields
  3. Dead       zombies hear, see, move, drown, press on and break buildings
  4. Living     perceive, follow routines or decide, act, drive, walk
  5. Outcomes   encounters, bites and turning, needs, social, logging
"""
from __future__ import annotations

import gzip
import json
import math
import time
from pathlib import Path

import numpy as np
from scipy.spatial import cKDTree

from . import combat, population, zombies
from . import strain as strain_mod
from .hordes import Hordes
from .specials import Specials
from .intents import Intents
from .actions import Actions
from .body import Arms, Wounds, PARTS, ARMS, LEGS, TORSO, HEAD
from .ai import AI
from .constants import *  # noqa: F403
from .events import EventLog, Snapshots, write_json
from .humans import STAT_NAMES, Humans
from .social import Social
from .scarcity import Scarcity
from .know import Know
from .refuge import Refuge
from .rooms import Interiors
from .mood import Mood
from .walls import Walls
from .rule import Rule
from .sound import Field
from .traffic import Traffic, Vehicles
from .recovery import Recovery
from .restore import Restore
from .supplies import Supplies
from .utilities import Utilities
from .world import Router
from .worldgen import generate


def _union(a: np.ndarray, b: np.ndarray) -> np.ndarray:
    """np.unique(np.concatenate([a, b])) for small id arrays, by sorting (several times faster)."""
    c = np.sort(np.concatenate([a, b]))
    return c[np.r_[True, c[1:] != c[:-1]]] if len(c) else c


# how good a place to wait out the dead, from what the building is: walls, doors that lock, room, water
SHELTER_Q = {B_HOUSE: 1.0, B_FARMHOUSE: 1.0, B_APARTMENT: 0.95, B_SHERIFF: 1.0, B_GUNSHOP: 1.0, B_BUNKER: 1.0,
             B_CABIN: 0.85, B_MOTEL: 0.85, B_NURSING: 0.85, B_FIRE: 0.9, B_CHURCH: 0.8, B_SCHOOL: 0.8,
             B_OFFICE: 0.8, B_HOSPITAL: 0.8, B_CLINIC: 0.8, B_RADIO: 0.8, B_DEPOT: 0.8, B_FACTORY: 0.7,
             B_PHARMACY: 0.7, B_GROCERY: 0.65, B_STORE: 0.65, B_RESTAURANT: 0.65, B_GAS: 0.5, B_DOCK: 0.05}


def shelter_quality(btype: np.ndarray, cap: np.ndarray) -> np.ndarray:
    """0..1 per building. Outbuildings go by size (capacity is footprint / 12 m2): a garden shed, a carport
    or a greenhouse is next to useless; a garage is poor; a barn, with a door that bars and a loft, is
    somewhere a desperate family might hole up."""
    q = np.ones(len(btype), np.float32)
    for t, v in SHELTER_Q.items():
        q[btype == t] = v
    shed = btype == B_SHED
    c = cap[shed]
    q[shed] = np.where(c <= 2, 0.1, np.where(c <= 6, 0.3, np.where(c <= 20, 0.45, 0.55)))
    return q


def _drop(cand: np.ndarray, ids) -> np.ndarray:
    """cand without any of ids (a short set: compared one by one, faster than np.isin)."""
    if len(ids) > 32:
        return cand[~np.isin(cand, np.fromiter(ids, np.int64))]
    keep = np.ones(len(cand), bool)
    for q in ids:
        keep &= cand != q
    return cand[keep]


class Sim:
    def __init__(self, cfg, out_dir: str | Path | None = None, verbose: bool = True):
        t0 = time.time()
        self.cfg = cfg
        self.verbose = verbose
        seed = int(cfg.run.seed)
        self.seed = seed
        # what kind of dead this run has: written into cfg before anything reads it (strain.py)
        self.strain = strain_mod.draw(cfg, seed)
        self.rng = np.random.default_rng([seed, 7])
        if cfg.county.get("source") == "map":
            # a real county, built once by `zombiesim build-map`
            from .world import World
            self.world = World.load(cfg.county.map)
            if cfg.county.get("lake_refuge", True):
                self.world.add_lake_refuge()
        else:
            world_seed = int(cfg.county.get("world_seed", 1))
            self.world = generate(cfg, np.random.default_rng([world_seed, 11]))
        self.H, vspecs, self.hosp = population.generate(self.world, cfg, np.random.default_rng([seed, 22]))
        H = self.H
        # people who live by the lake know about the boats, and where you can tie up out on the water
        w0 = self.world
        isl, mar = w0.pois.get("island_cabin", -1), w0.pois.get("marina", -1)
        if isl >= 0 and mar >= 0:
            near = np.flatnonzero(np.hypot(w0.b["x"][H.home] - w0.b["x"][mar], w0.b["y"][H.home] - w0.b["y"][mar]) < 8000)
            for p in near.tolist():
                H.known.setdefault(p, set()).update((isl, mar))
        self.V = Vehicles(vspecs, self.world, np.random.default_rng([seed, 33]))
        self.Z = zombies.Zombies(H.n + 16, np.random.default_rng([seed, 44]))
        self.specials = Specials(self)
        self.arms = Arms(cfg)                    # the weapon table and the dice (body.py)
        self.wounds = Wounds(self)               # people's wounds, part by part
        self.router = Router(self.world, cfg.run.get("routing_cache_trees", 2500))
        self.traffic = Traffic(self)
        w = self.world
        record = 300.0 if (out_dir and int(cfg.run.snapshot_every_ticks) > 0) else 0.0
        self.sound = Field(w.width, w.height, cfg.world.sound_cell_m, record_min_range=record)
        self.walls = Walls(w)
        from .watch import Watch
        self.watch = Watch(self)                 # rifles on the roofs and at the windows (watch.py, sight.py)
        self.light = Field(w.width, w.height, cfg.world.sound_cell_m)
        # moans barely fade within their range, so each place hears the *biggest* crowd in earshot
        self.moan = Field(w.width, w.height, cfg.world.sound_cell_m, falloff=0.1)
        self.SND = {k: n for n, k in enumerate(cfg.sound.keys())}
        self.scratch_cells = np.zeros(self.sound.nx * self.sound.ny, bool)
        self.scratch_used = np.zeros(self.Z.cap, bool)

        # time
        self.tick = 0
        self.dt_min = float(cfg.run.tick_minutes)
        self.dt_s = self.dt_min * 60.0
        self.ticks_per_day = int(round(1440 / self.dt_min))
        self.n_ticks = int(cfg.run.days) * self.ticks_per_day
        self.start_min = float(cfg.run.start_hour) * 60.0

        # mutable building state
        nb = w.n_b
        self.b_hp = w.b["hp"].astype(np.float32).copy()
        self.b_breached = np.zeros(nb, bool)
        self.b_hold_until = np.zeros(nb, np.int32)     # someone is holding the door until this tick
        self.door_holders: dict[int, tuple] = {}        # building -> (holder, tick started, the people it saves)
        self.b_open = np.zeros(nb, bool)
        self.b_pressure = np.zeros(nb, np.int32)
        self.b_noise_tick = np.full(nb, -10_000, np.int32)
        self.b_occ = np.zeros(nb, np.int32)
        self.z_in_b = np.zeros(nb, np.int32)
        self.b_filled = np.zeros(nb, bool)
        self.b_gen_on = np.zeros(nb, bool)
        # how good a place each building is to shelter in (shelter_quality below); 1 everywhere when it's off
        self.shelter_on = bool(cfg.get("shelter", {}).get("enabled", False))
        self.b_shelter_q = shelter_quality(w.b["type"], w.b["cap"]) if self.shelter_on else np.ones(nb, np.float32)
        self.b_dog_tick = np.full(nb, -10_000, np.int32)
        # within a bucket-carry of the creek, a pond or the lake
        from scipy.ndimage import distance_transform_edt
        dist = distance_transform_edt(~w.water) * w.water_cell
        bx = np.clip((w.b["x"] / w.water_cell).astype(int), 0, w.nx - 1)
        by = np.clip((w.b["y"] / w.water_cell).astype(int), 0, w.ny - 1)
        self.b_near_water = dist[by, bx] <= 300.0
        self.occ_dirty = True
        self._pidx = None
        self._recent = {}
        self._zidx = None

        # global situation
        urng = np.random.default_rng([seed, 44])
        lo, hi = cfg.time.power_fail_day
        self.power_fail_tick = int((urng.uniform(lo, hi + 1)) * self.ticks_per_day)
        lo, hi = cfg.time.water_fail_after_power
        self.water_fail_tick = self.power_fail_tick + int(urng.uniform(lo, hi + 1) * self.ticks_per_day)
        lo, hi = cfg.time.radio_station_staff_leave_day
        self.radio_off_tick = int(urng.uniform(lo, hi + 1) * self.ticks_per_day)
        self.alert_tick = -1
        self._alert_due = -1
        self.cordon_tick = -1
        self.cordon_end_tick = -1
        self.panic_level = 0.0
        self.counters = {k: 0 for k in ("crashes", "zombies_destroyed", "drowned", "crippled", "bites", "turned", "raids",
                                        "turned_away", "escaped", "shots", "breaches", "near_misses")}
        self.forage_total = 0.0
        self.perf = {"quiet": 0, "sticky": 0, "full": 0, "full_now": 0}
        self.pending_lures: list = []
        self.help_calls: list[dict] = []
        self.cordon_heard = np.zeros(H.n, bool)
        self.ended = None                              # {'outcome': wiped_out | zombies_gone, 'day': d}
        self.line_open_heard = np.zeros(H.n, bool)     # heard the soldiers have left the county line
        self.last_treated = np.full(H.n, -10**6, np.int32)
        self._host_refused: dict = {}          # (host, person) -> tick the door was last shut on them
        self._shun: dict = {}                  # person -> {building: tick} a door they turned back from (the dead around it)
        self._door_logged: dict = {}
        self._stray_logged: set = set()
        self._taken_in: set = set()                # children taken in by strangers (logged once)
        self.noises: list = []         # (tick, x, y, kind, who, building) of loud noises, trimmed daily
        self.saw = np.zeros(H.n, bool)          # first-hand witnesses
        self.saw_turn = np.zeros(H.n, bool)     # has watched a bitten person die and get up
        self.bite_seen = np.zeros(H.n, bool)    # someone else was there when they were bitten (watch_turn)
        self.threat_prev = np.zeros(H.n, np.float32)
        self.threats_today = np.zeros(H.n, np.float32)
        self.posts: list[dict] = []
        self.posts_overrun = False
        self.reanimate: list[tuple] = []
        self.drowned_this_tick: list = []
        self.curve: list[dict] = []
        self.z_cnt3 = np.zeros(self.sound.nx * self.sound.ny, np.float32)
        self.z_cnt1 = np.zeros(self.sound.nx * self.sound.ny, np.float32)
        self.z_near = self.z_cnt3
        self.z_far = self.z_cnt3
        self.threat = np.zeros(H.n, np.float32)
        self._vis = None

        self.out_dir = Path(out_dir) if out_dir else None
        self.log = EventLog(self.out_dir, lambda: self.tick)
        # live output: every this many ticks, the frames, the log and progress.json go to disk
        self.live_every = int(cfg.run.get("live_every_ticks", 12)) if self.out_dir else 0
        self.snap = Snapshots(self.out_dir, int(cfg.run.snapshot_every_ticks), self.live_every)
        self._t_start = time.time()
        self.social = Social(self)
        self.scarcity = Scarcity(self)
        self.rule = Rule(self)
        self.mood = Mood(self)
        self.hordes = Hordes(self)
        self.intents = Intents(self)
        self.actions = Actions(self)
        self.ai = AI(self)
        self.know = Know(self)
        from .stealth import Stealth
        self.stealth = Stealth(self)
        from .scout import Scout
        self.scout = Scout(self)
        from .news import News
        self.news = News(self)
        self.refuge = Refuge(self)
        self.interiors = Interiors(self)
        from .evacuation import Evacuation
        self.evacuation = Evacuation(self)
        self.util = Utilities(self)
        self._dry: dict[int, dict] = {}          # person -> {building: tick} where they found nothing to take
        self.supplies = Supplies(self)
        self.recovery = Recovery(self)
        self.restore = Restore(self)              # opt-in (restore.on): mending broken-into buildings
        if self.out_dir:
            w.save(self.out_dir)
            self._write_people()
        self._seed_outbreak()
        self._recount_occupancy()
        if self.out_dir and self.live_every:
            self._write_progress(running=True, tick=-1)
        if verbose:
            print(f"[{cfg.county.name}] {H.n:,} people, {w.n_b:,} buildings, {self.V.n:,} vehicles, "
                  f"{w.n_nodes:,} road nodes; setup {time.time() - t0:.1f}s")

    # ================================================================ clock
    @property
    def minute(self) -> float:
        return self.start_min + self.tick * self.dt_min

    @property
    def minute_of_day(self) -> float:
        return self.minute % 1440

    @property
    def hour(self) -> float:
        return self.minute_of_day / 60.0

    @property
    def day(self) -> int:
        return int(self.minute // 1440)

    @property
    def days_elapsed(self) -> float:
        return self.tick / self.ticks_per_day

    @property
    def is_night(self) -> bool:
        h = self.hour
        return h >= 19.0 or h < 6.5

    @property
    def dow(self) -> int:
        return (int(self.cfg.run.start_day_of_week) + self.day) % 7

    def clock_str(self, tick: int | None = None) -> str:
        t = self.tick if tick is None else tick
        m = self.start_min + t * self.dt_min
        return f"day {int(m // 1440)} {int(m % 1440 // 60):02d}:{int(m % 60):02d}"

    # ================================================================ setup
    def _seed_outbreak(self) -> None:
        H = self.H
        pz = int(self.hosp["patient_zero"])
        self.patient_zero = pz
        if not self.cfg.run.get("outbreak", True):
            self.log.ev("start", a=None, bld=None, clock=self.clock_str(), note="no outbreak: an ordinary run of days")
            return
        H.infected[pz] = True
        H.bitten_tick[pz] = 0
        H.turn_tick[pz] = max(1, int(round(self.cfg.infection.patient_zero_timer_min / self.dt_min)))
        H.aware[pz] = False
        self.log.ev("start", a=pz, bld=int(H.b[pz]), clock=self.clock_str(),
                    note="ambulance brings a man with a fever and a bite on his forearm into the emergency room")
        if self.strain:
            self.log.ev("strain", virulence=self.strain["virulence"], z=self.strain["z"],
                        values=self.strain["values"], text=strain_mod.describe(self.strain))
        H.notable[pz] = True

    def _write_people(self) -> None:
        H = self.H
        with gzip.open(self.out_dir / "people.jsonl.gz", "wt", encoding="utf-8") as f:
            for i in range(H.n):
                rec = {"id": i, "name": H.name(i), "age": int(H.age[i]), "male": bool(H.male[i]),
                       "job": J_NAMES[int(H.job[i])], "hh": int(H.hh[i]), "home": int(H.home[i]),
                       "work": int(H.work[i]),
                       "stats": {s: round(float(getattr(H, s)[i]), 1) for s in STAT_NAMES},
                       "weight": round(float(H.weight[i])), "strength": round(float(H.strength[i]), 1),
                       "carry": round(self.carry_kg(i), 1),
                       "traits": {t: round(float(getattr(H, t)[i]), 2) for t in ("compassion", "sociability", "trust_rate", "independence", "violence", "attachment")}}
                f.write(json.dumps(rec, separators=(",", ":")) + "\n")

    # ================================================================ main loop
    def run(self, checkpoint_days: int = 0) -> dict:
        t0 = time.time()
        every = int(self.cfg.run.progress_every_ticks)
        while self.tick < self.n_ticks:
            if checkpoint_days and self.out_dir and self.tick and self.minute_of_day < self.dt_min / 2 \
                    and self.day % checkpoint_days == 0:
                from .checkpoint import save
                save(self, self.out_dir / "checkpoints" / f"day_{self.day:03d}.pkl.gz")
            self.step()
            if self.verbose and every and self.tick % every == 0:
                self._progress(t0)
            if (not self.evacuation.queue and self.living_count() == 0 and self.Z.count_alive() == 0
                    and not (self.H.alive & self.H.infected & (self.H.mode != M_ESCAPED)).any()):
                break
            if self.ended and not self.evacuation.queue and self.cfg.run.get("stop_when_decided", False):
                break
        return self.finish(time.time() - t0)

    def step(self) -> None:
        self.drowned_this_tick = []
        self._vis = None
        self._world_events()                      # 1
        self._emit()                              # 2
        self.sound.build()
        if self.is_night:
            self.light.build()
        else:
            self.light.clear_emitters()
            self.light.build()
        zombies.build_moans(self)
        zombies.step(self)                        # 3
        if self.tick % 12 == 9:
            zombies.sweep_walls(self)
        self.specials.step()
        self._recount_zombies()
        zombies.buildings_step(self)
        self.hordes.step()
        self._recount_occupancy()                 # 4
        self._perceive()
        if self.know.on:
            self.know.tick()
        if self.refuge.on:
            self.refuge.tick()
        self._routine()
        self._decide()
        self.actions.tick_walkers()
        self._look_ahead()
        self.traffic.step()
        self.actions.tick_ongoing()
        self._rescuers()
        self._vis = None
        self._recount_occupancy()                 # 5
        self._recount_zombies(full=False)
        self.watch.step()
        combat.encounters(self)
        self._turning()
        self.evacuation.step()
        self._needs()
        self._social()
        if self.drowned_this_tick:
            ids = np.concatenate(self.drowned_this_tick)
            self.counters["drowned"] += len(ids)
            self.log.ev("drowned", n=len(ids), x=round(float(self.Z.x[ids[0]])), y=round(float(self.Z.y[ids[0]])))
        if self.interiors.on:
            self.interiors.tick()
        self.snap.maybe(self)
        if self.live_every:
            m = int(round(self.minute + self.dt_min))
            if m % int(round(self.live_every * self.dt_min)) == 0 or m % 1440 == 0:
                self._live()
        self.tick += 1
        if self.tick % self.ticks_per_day == 0:
            self._record_day()

    def _live(self) -> None:
        """Put what has happened up to now on disk for a viewer watching the run (events.py)."""
        self.snap.flush()
        self.log.piece()
        self._write_progress(running=True, tick=self.tick)

    def _meta(self, util: dict | None = None) -> dict:
        """What a viewer needs to know about the run, known from the start (summary.json and progress.json).
        Only reads: called every sim hour, it must not change the run."""
        if util is None:
            util = self.util.summary(final=False)
        return {
            "county": self.cfg.county.name, "seed": self.seed,
            "tick_minutes": self.dt_min, "start_hour": float(self.cfg.run.start_hour),
            "snapshot_every": int(self.cfg.run.snapshot_every_ticks), "ticks_per_day": self.ticks_per_day,
            "frame_format": 2, "sound_kinds": list(self.cfg.sound.keys()),
            "population": self.H.n, "living": self.living_count(), "zombies": self.Z.count_alive(),
            **self.census(), "counters": self.counters, "curve": self.curve,
            "patient_zero": self.patient_zero, "power_fail_day": util["grid_down_day"],
            "water_fail_day": util["water_fail_day"], "utilities": util,
            "alert": self.clock_str(self.alert_tick) if self.alert_tick >= 0 else None,
            "strain": getattr(self, "strain", None),
            **({"restore": self.restore.summary()} if getattr(self, "restore", None) is not None and self.restore.on else {}),
        }

    def _write_progress(self, running: bool, tick: int) -> None:
        """progress.json: how far the run has got (`tick`, the last one with frames and events on
        disk) and what's known so far. Written after that tick's frames and log."""
        rec = self._meta()
        rec.update({"tick": int(tick), "ticks": int(self.n_ticks), "running": running, "wall": round(time.time(), 1),
                    "elapsed_s": round(time.time() - self._t_start, 1)})
        write_json(self.out_dir / "progress.json", rec, separators=(",", ":"),
                   default=lambda o: o.item() if hasattr(o, "item") else str(o))

    # ================================================================ 1. world
    def _world_events(self) -> None:
        cfg = self.cfg
        H = self.H
        t = self.tick
        self.util.tick()                          # the grid, the water plant, the rest of Texas
        if t == self.radio_off_tick:
            self.log.ev("radio_station_silent")
        # official alert once enough people are infected or dead
        if self.alert_tick < 0:
            # the infected, and the dead the dead have made (not hunger, illness or the roads)
            bad = int(((H.mode != M_ESCAPED) & (H.infected | (~H.alive & ((H.death == D_TURNED) | (H.death == D_KILLED))))).sum())
            witnesses = int(self.saw.sum())
            if self._alert_due < 0 and (bad >= cfg.time.broadcast_after_infected or witnesses >= cfg.time.broadcast_after_witnesses):
                # it takes the authorities a while to believe the calls
                self._alert_due = t + int(cfg.time.alert_delay_hours * 60 / self.dt_min)
                self.log.ev("reports", infected=bad, witnesses=witnesses, note="911 lines light up; deputies sent to the hospital")
            if self._alert_due >= 0 and t >= self._alert_due:
                self.alert_tick = t
                self.panic_level = 1.0
                self.log.ev("alert", note=f"emergency alert: evacuate the county by {self.world.exits[self.world.evac_exit]['name']}", infected=bad)
                self._setup_roadblocks()
                if cfg.traffic.cordon:
                    self.cordon_tick = t + int(cfg.traffic.cordon_delay_hours * 60 / self.dt_min)
                    self.cordon_end_tick = self.cordon_tick + int(cfg.traffic.cordon_days * self.ticks_per_day)
        if t == self.cordon_tick:
            self.traffic.cordon = True
            self.log.ev("cordon", note="the state seals the county line")
        if t == self.cordon_end_tick:
            self.traffic.cordon = False
            self.log.ev("cordon_lifted", note="the soldiers on the county line are gone")
        self.panic_level *= 0.999
        # roadblock overrun
        if self.posts and not self.posts_overrun:
            for p in self.posts:
                c = self.sound.cells(p["x"], p["y"])
                if self.z_near[c] > 12:
                    self.posts_overrun = True
                    staff = [int(s) for s in np.flatnonzero(H.alive & (H.action == A_GUARD))]
                    held = (t - self.alert_tick) * self.dt_min / 60
                    self.log.ev("roadblock_overrun", bld=None, x=round(p["x"]), y=round(p["y"]), held_hours=round(held, 1),
                                deputies=staff[:10], note="the undead come down the street behind the queue")
                    self.traffic.roadblock[:] = False
                    for s in staff:
                        H.decide_now[s] = True
                        H.action[s] = A_STAY
                    # the people in the cars run for the bridge all at once
                    for v in list(self.traffic.active):
                        if np.hypot(self.V.x[v] - p["x"], self.V.y[v] - p["y"]) < 1500:
                            for q in self.V.occ.get(v, []):
                                H.decide_now[q] = True
                                H.fear[q] = min(10, H.fear[q] + 3)
                    break

    def _setup_roadblocks(self) -> None:
        w = self.world
        seat = w.towns[0]
        br = np.flatnonzero(w.e_bridge & (w.e_u < w.e_v))
        cands = []
        for e in br:
            u, v = int(w.e_u[e]), int(w.e_v[e])
            x, y = (w.node_x[u] + w.node_x[v]) / 2, (w.node_y[u] + w.node_y[v]) / 2
            if math.hypot(x - seat["x"], y - seat["y"]) < seat["r"] + 1500:
                cands.append((e, float(x), float(y)))
        for e, x, y in cands[:4]:
            u, v = int(w.e_u[e]), int(w.e_v[e])
            both = [e, w.edge_of[(v, u)]]
            self.posts.append({"edges": both, "x": x, "y": y, "staff": 0})
        if self.posts:
            self.log.ev("roadblocks", n=len(self.posts), posts=[[round(p["x"]), round(p["y"])] for p in self.posts],
                        note="the sheriff puts roadblocks on the bridges")

    def roadblock_needs_staff(self) -> bool:
        return bool(self.posts) and not self.posts_overrun and any(p["staff"] < 3 for p in self.posts)

    def roadblock_post(self) -> int:
        return int(min(range(len(self.posts)), key=lambda k: self.posts[k]["staff"]))

    def post_xy(self, k: int):
        p = self.posts[k]
        return (p["x"] + self.rng.uniform(-20, 20), p["y"] + self.rng.uniform(-20, 20))

    def update_roadblocks(self, guards) -> None:
        if not self.posts:
            return
        for p in self.posts:
            p["staff"] = 0
        if len(guards):
            for k, p in enumerate(self.posts):
                d = np.hypot(self.H.x[guards] - p["x"], self.H.y[guards] - p["y"])
                p["staff"] = int((d < 80).sum())
        for p in self.posts:
            on = p["staff"] > 0 and not self.posts_overrun
            for e in p["edges"]:
                self.traffic.roadblock[e] = on

    def inspect_vehicle(self, v: int, e: int) -> bool:
        H = self.H
        occ = self.V.occ.get(v, [])
        for p in occ:
            if H.infected[p] and self.rng.random() < (0.25 if self.actions.concealed[p] else 0.45):
                self.log.ev("turned_back", a=int(p), v=int(v), note="a deputy finds the bite at the roadblock")
                # pulled over to the side: everyone gets out
                q = self.traffic.q.get(e)
                if q and v in q:
                    q.remove(v)
                self.V.state[v] = V_ABANDONED
                self.V.engine[v] = False
                self.traffic.active.discard(v)
                for o in list(occ):
                    self.traffic.leave_vehicle(o, v)
                    H.decide_now[o] = True
                    H.moving[o] = False
                return False
        return True

    # ================================================================ 2. sound & light
    def _emit(self) -> None:
        H = self.H
        wb = self.world.b
        cfg = self.cfg.sound
        S = self.SND
        f = self.sound
        self.traffic.emit_engines()
        for (lx, ly) in self.pending_lures:
            pass
        self.pending_lures = []
        bpow = self.util.b_power
        inside = H.alive & (H.mode == M_INSIDE) & (H.b >= 0)
        awake_in = inside & ~H.asleep
        ib = H.b[awake_in]
        if len(ib):
            cnt = np.bincount(ib, minlength=self.world.n_b)
            quiet = self._quiet_buildings()
            talk = np.flatnonzero((cnt >= 2) & ~quiet & (wb["type"] != B_BUNKER))
            if len(talk):
                r, loud = cfg.talking
                n = cnt[talk]
                f.emit_many(wb["x"][talk], wb["y"][talk], r + 4 * np.sqrt(n).mean(), np.minimum(0.7, loud * (1 + 0.12 * np.sqrt(n))),
                            S["talking"], talk)
                self.b_noise_tick[talk] = self.tick
            # lights at night
            if self.is_night:
                lit = (cnt >= 1) & ~quiet & (wb["type"] != B_BUNKER)
                lit &= bpow | self.b_gen_on | (self.rng.random(self.world.n_b) < 0.5)
                lb = np.flatnonzero(lit)
                if len(lb):
                    r, loud = cfg.house_light
                    self.light.emit_many(wb["x"][lb], wb["y"][lb], r, loud, S["house_light"], lb)
        # dogs bark when the dead are close, unless someone keeps them quiet
        dogs = np.flatnonzero(wb["dogs"] > 0)
        if len(dogs):
            c = f.cells(wb["x"][dogs], wb["y"][dogs])
            near = self.z_near[c] > 0
            d2 = dogs[near]
            if len(d2):
                # someone who understands the noise keeps the dog quiet
                keeper = inside & ~H.asleep & H.knows_sound_rule & (H.survival >= 4)
                qb = np.zeros(self.world.n_b, bool)
                qb[H.b[keeper]] = True
                keep = d2[(self.rng.random(len(d2)) < 0.5) & ~qb[d2]]
                if len(keep):
                    r, loud = cfg.dog_bark
                    f.emit_many(wb["x"][keep], wb["y"][keep], r, loud, S["dog_bark"], keep)
                    self.b_noise_tick[keep] = self.tick
                # the dog warns the people inside, when it first starts
                fresh = d2[(self.tick - self.b_dog_tick[d2]) > 72]
                self.b_dog_tick[d2] = self.tick
                if len(fresh):
                    fm = np.zeros(self.world.n_b, bool)
                    fm[fresh] = True
                    warned = np.flatnonzero(inside & fm[np.maximum(H.b, 0)])
                    H.asleep[warned] = False
                    H.decide_now[warned] = True
                    for p in warned[~H.aware[warned]]:
                        self._make_aware(int(p), "dog")
                    if len(warned):
                        wbld, wn = np.unique(H.b[warned], return_counts=True)
                        logged = self.__dict__.setdefault("b_dog_logged", {})
                        for b_, n_ in zip(wbld.tolist(), wn.tolist()):
                            # the dog wakes them every time; the log says so once a week
                            if self.tick - logged.get(b_, -10 ** 9) < 7 * self.ticks_per_day:
                                continue
                            logged[b_] = self.tick
                            self.log.ev("dog_warning", bld=b_, n=n_, quiet=bool(b_ not in set(keep.tolist())) or None,
                                        people=[int(q) for q in warned[H.b[warned] == b_][:8]])
        # generators
        self.util.emit()
        # generators run where the power is out
        gens = np.flatnonzero((wb["generator"] > 0) & (wb["gen_fuel"] > 0))
        gens = gens[~bpow[gens]]
        self.b_gen_on[:] = False
        if len(gens):
            on = []
            for b in gens:
                b = int(b)
                kind = int(wb["generator"][b])
                if kind == 2:
                    run = (self.minute_of_day % 240) < 30
                else:
                    run = self.b_occ[b] > 0 and not self._group_quiet_at(b)
                if run:
                    on.append(b)
            if on:
                on = np.array(on)
                self.b_gen_on[on] = True
                wb["gen_fuel"][on] -= self.dt_min / 60.0
                src = np.where(wb["type"][on] == B_BUNKER, wb["parent"][on], on)
                r, loud = cfg.generator
                f.emit_many(wb["x"][on], wb["y"][on], r, loud, S["generator"], src)
                self.b_noise_tick[src] = self.tick
                for b in on[wb["gen_fuel"][on] <= 0]:
                    self.log.ev("generator_dry", bld=int(b), note=f"the generator at {self.world.building_label(int(b))} runs out of fuel")
                if self.is_night:
                    fl = on[wb["floodlight"][on]]
                    if len(fl):
                        r, loud = cfg.floodlight
                        self.light.emit_many(wb["x"][fl], wb["y"][fl], r, loud, S["floodlight"], fl)

    def _quiet_buildings(self) -> np.ndarray:
        """Buildings whose occupants keep quiet: hiding, or a group with noise discipline at night."""
        H = self.H
        q = np.zeros(self.world.n_b, bool)
        hid = H.alive & (H.mode == M_INSIDE) & np.isin(H.action, (A_HIDE, A_BUNKER, A_FREEZE))
        q[H.b[hid]] = True
        if self.is_night:
            for g in self.social.groups.values():
                if g.quiet and g.base_b >= 0:
                    q[g.base_b] = True
        # with the undead at the door, someone who knows that noise draws them hushes the house
        if self.cfg.humans.get("hush_under_siege", False):
            hush = H.alive & (H.mode == M_INSIDE) & (H.b >= 0) & ~H.asleep & H.knows_sound_rule
            hb = H.b[hush]
            q[hb[self.b_pressure[hb] > 0]] = True
        return q

    def _group_quiet_at(self, b: int) -> bool:
        for p in self.people_in(b):
            g = self.social.groups.get(int(self.H.group[p]))
            if g is not None and g.quiet and g.kind != "enclave":
                return True
            if self.H.knows_sound_rule[p] and self.H.action[p] in (A_HIDE, A_STAY):
                return True
        return False

    def _dog_quiet(self, b: int) -> bool:
        H = self.H
        for p in self.people_in(b):
            if H.knows_sound_rule[p] and H.survival[p] >= 4 and not H.asleep[p]:
                return True
        return False

    def fired(self, kind: str, n: int = 1) -> None:
        """Count rounds fired (counters rounds_<kind> and rounds_fired): `shots` counts bursts of fire, not rounds."""
        c = self.counters
        c["rounds_fired"] = c.get("rounds_fired", 0) + n
        k = "rounds_" + kind
        c[k] = c.get(k, 0) + n

    def gunshot(self, x: float, y: float, b: int = -1, who: int = -1) -> None:
        r, loud = self.cfg.sound.gunshot
        self.sound.emit(x, y, r, loud, self.SND["gunshot"], b)
        self.counters["shots"] += 1
        self.note_noise("gunshot", x, y, who, b)
        if b >= 0:
            self.b_noise_tick[b] = self.tick

    def scream(self, x: float, y: float, b: int = -1, who: int = -1) -> None:
        r, loud = self.cfg.sound.scream
        self.sound.emit(x, y, r, loud, self.SND["scream"], b)
        self.note_noise("scream", x, y, who, b)
        if b >= 0:
            self.b_noise_tick[b] = self.tick

    def note_noise(self, kind: str, x: float, y: float, who: int = -1, b: int = -1) -> None:
        """Remember who made a loud noise where, so a horde it draws can be traced back to them."""
        self.noises.append((self.tick, float(x), float(y), self.SND.get(kind, -1), int(who), int(b)))

    def noise_source(self, k: int, x: float, y: float, t: int):
        """The remembered noise of kind k nearest (x, y) around tick t: (who, b) or None."""
        best, bd = None, 250.0
        for (tt, nx_, ny_, kk, who, b) in reversed(self.noises):
            if tt < t - 6:
                break
            if kk != k or tt > t + 1:
                continue
            d = math.hypot(nx_ - x, ny_ - y)
            if d < bd:
                best, bd = (who, b), d
        return best

    # ================================================================ indexes
    def _recount_occupancy(self) -> None:
        H = self.H
        ins = H.alive & (H.mode == M_INSIDE) & (H.b >= 0)
        self.b_occ = np.bincount(H.b[ins], minlength=self.world.n_b).astype(np.int32)
        self._pidx = None

    def _recount_zombies(self, full: bool = True) -> None:
        Z = self.Z
        n = Z.n
        a = Z.alive[:n]
        inb = a & (Z.b[:n] >= 0)
        self.z_in_b = np.bincount(Z.b[:n][inb], minlength=self.world.n_b).astype(np.int32)
        self._zidx = None
        out = a & (Z.b[:n] < 0) & (Z.state[:n] != Z_CONTAINED)
        f = self.sound
        cells = f.cells(Z.x[:n][out], Z.y[:n][out])
        cnt = np.bincount(cells, minlength=f.nx * f.ny).astype(np.float32).reshape(f.ny, f.nx)
        self.z_cnt1 = cnt.ravel()                  # the undead outdoors in each sound cell (stealth: crowds)
        if full:
            box = zombies.box_sums(cnt, (1, 3, 8))
            self.z_cnt3 = box[1].ravel()
            self.z_near = box[3].ravel()
            self.z_far = box[8].ravel()
        else:
            self.z_cnt3 = zombies.box3(cnt).ravel()

    def _people_index(self):
        if self._pidx is None:
            H = self.H
            ids = np.flatnonzero(H.alive & (H.mode == M_INSIDE) & (H.b >= 0))
            keys = H.b[ids]
            o = np.argsort(keys, kind="stable")
            # Stable ordering keeps all tie-breaks identical. O(1) slices per building.
            offsets = np.empty(self.world.n_b + 1, dtype=np.intp)
            offsets[0] = 0
            np.cumsum(np.bincount(keys, minlength=self.world.n_b), out=offsets[1:])
            self._pidx = (ids[o], offsets)
            self._recent = {}
        return self._pidx

    def people_in(self, b: int, floor: int | None = None) -> list:
        """Living people inside building b. The index is rebuilt once per tick; arrivals since
        then are tracked separately, and stale entries are filtered out."""
        if not 0 <= b < self.world.n_b:
            return []
        ids, offsets = self._people_index()
        lo, hi = offsets[b], offsets[b + 1]
        H = self.H
        cand = ids[lo:hi].tolist()
        rec = self._recent.get(b)
        if rec:
            cand = list(dict.fromkeys(cand + rec))
        out = [p for p in cand if H.alive[p] and H.b[p] == b and H.mode[p] == M_INSIDE]
        if floor is not None:
            out = [p for p in out if H.floor[p] == floor]
        return out

    def occupied_floors(self, b: int) -> set:
        return {int(self.H.floor[p]) for p in self.people_in(b)}

    def zombies_in(self, b: int) -> np.ndarray:
        if self._zidx is None:
            Z = self.Z
            n = Z.n
            ids = np.flatnonzero(Z.alive[:n] & (Z.b[:n] >= 0))
            keys = Z.b[ids].astype(np.int64)
            o = np.argsort(keys, kind="stable")
            self._zidx = (ids[o], keys[o])
        ids, keys = self._zidx
        lo, hi = np.searchsorted(keys, b, "left"), np.searchsorted(keys, b, "right")
        z = ids[lo:hi]
        Z = self.Z
        return z[Z.alive[z] & (Z.b[z] == b) & (Z.state[z] != Z_CONTAINED)]

    def zombies_on_floor(self, b: int, floor: int) -> int:
        if self.z_in_b[b] == 0:
            return 0
        z = self.zombies_in(b)
        return int((self.Z.floor[z] == floor).sum())

    def pressing_at(self, b: int) -> np.ndarray:
        Z = self.Z
        n = Z.n
        return np.flatnonzero(Z.alive[:n] & (Z.state[:n] == Z_PRESS) & (Z.tb[:n] == b))

    def visible_humans(self) -> np.ndarray:
        if self._vis is None:
            H = self.H
            walk = H.alive & (H.mode == M_WALK) & ~H.boat & ~self.actions.commute
            veh = H.alive & (H.mode == M_VEHICLE)
            if veh.any():
                vv = H.veh[veh]
                slow = self.V.speed[vv] < 3.0
                vi = np.flatnonzero(veh)[slow]
                walk[vi] = True
            self._vis = np.flatnonzero(walk)
        return self._vis

    def zombie_centroid(self, x: float, y: float, r: float):
        Z = self.Z
        n = Z.n
        # a cheap square first, then the same test as ever on what's left (same zombies, same order)
        k = np.flatnonzero(np.abs(Z.x[:n] - x) < r)
        k = k[np.abs(Z.y[k] - y) < r]
        k = k[Z.alive[k] & (Z.b[k] < 0)]
        k = k[np.hypot(Z.x[k] - x, Z.y[k] - y) < r]
        if len(k) == 0:
            return None
        return float(Z.x[k].mean()), float(Z.y[k].mean())

    def cell_of(self, x: float, y: float) -> int:
        f = self.sound
        cx = min(f.nx - 1, max(0, int(x / f.cell)))
        cy = min(f.ny - 1, max(0, int(y / f.cell)))
        return cy * f.nx + cx

    def town_at(self, x: float, y: float) -> int:
        for k, t in enumerate(self.world.towns):
            if math.hypot(x - t["x"], y - t["y"]) < t["r"]:
                return k
        return -1

    def living_count(self) -> int:
        H = self.H
        return int((H.alive & ~H.infected & (H.mode != M_ESCAPED)).sum())

    # ================================================================ 4. living
    def _make_aware(self, i: int, how: str) -> None:
        H = self.H
        if H.aware[i]:
            return
        H.aware[i] = True
        H.aware_tick[i] = self.tick
        H.decide_now[i] = True
        if how in ("saw", "dog"):
            self.saw[i] = True
        H.fear[i] = max(H.fear[i], 3.0)
        if self.alert_tick >= 0:
            H.heard_evac[i] = True
        if self.cordon_tick >= 0 and self.tick >= self.cordon_tick:
            self.cordon_heard[i] = True
        if H.action[i] == A_ROUTINE:
            H.action[i] = A_STAY
        if self.know.on:
            self.know.on_aware(i, how)
        self._family_group(i)
        if self.cfg.run.log_decisions != "none" and (how != "alert" or self.rng.random() < 0.02):
            self.log.ev("aware", a=i, how=how, bld=int(H.b[i]) if H.b[i] >= 0 else None)

    def _family_group(self, i: int) -> None:
        H = self.H
        if H.group[i] >= 0 or H.b[i] < 0:
            return
        here = [m for m in H.hh_members[H.hh[i]] if H.alive[m] and H.b[m] == H.b[i] and H.mode[m] == M_INSIDE
                and H.group[m] < 0]
        if len(here) >= 2:
            adults = [m for m in here if not H.dependent[m]]
            if not adults:
                return
            leader = max(adults, key=lambda m: float(H.leadership[m]) + 0.3 * float(H.nerve[m]) + (H.age[m] >= 18) * 3)
            for m in here:
                H.aware[m] = True
            self.social.new_group("family", leader, here, base_b=int(H.b[i]))

    def _perceive(self) -> None:
        H = self.H
        Z = self.Z
        cfg = self.cfg
        rng = self.rng
        alive = H.alive & (H.mode != M_ESCAPED)
        inside = alive & (H.b >= 0) & (H.mode == M_INSIDE)
        cells = self.sound.cells(H.x, H.y)
        # zombies on my floor
        n = Z.n
        zin = Z.alive[:n] & (Z.b[:n] >= 0) & (Z.state[:n] == Z_INSIDE)
        zf = np.bincount(Z.b[:n][zin].astype(np.int64) * 8 + Z.floor[:n][zin], minlength=self.world.n_b * 8)
        bidx = np.maximum(H.b, 0)
        same_floor = np.where(inside, zf[bidx.astype(np.int64) * 8 + H.floor], 0)
        zb = np.where(inside, self.z_in_b[bidx], 0)
        press = np.where(inside & (self.world.b["type"][bidx] != B_BUNKER), self.b_pressure[bidx], 0)
        outd = alive & ~inside
        threat = np.where(inside, same_floor * 3.0 + zb * 0.3 + press * 0.04,
                          self.z_cnt3[cells] * 2.0 + self.z_near[cells] * 0.15)
        threat = np.where(alive, threat, 0).astype(np.float32)
        # waking up
        loud, _, _, _, kind = self.sound.sample(H.x, H.y)
        wake = H.asleep & alive & ((same_floor > 0) | ((press > 3) & (rng.random(H.n) < 0.4)) |
                                   ((loud > 0.45) & (rng.random(H.n) < 0.35)) | (outd & (threat > 0)))
        H.asleep[wake] = False
        # becoming aware
        awake = alive & ~H.asleep
        new = awake & ~H.aware & ((same_floor > 0) | (outd & (self.z_cnt3[cells] > 0)) | (press > 2) |
                                  ((loud > 0.4) & np.isin(kind, (self.SND["scream"], self.SND["gunshot"], self.SND["siren"])) & (rng.random(H.n) < 0.2)))
        for i in np.flatnonzero(new):
            self._make_aware(int(i), "saw")
        if self.alert_tick >= 0:
            # a TV or radio at home with power; otherwise word of mouth
            tv = np.zeros(H.n, bool)
            ins = H.b >= 0
            tv[ins] = self.util.b_power[H.b[ins]]
            p = np.where(tv, 0.5, 0.15)
            heard = awake & ~H.aware & (rng.random(H.n) < p)
            for i in np.flatnonzero(heard):
                self._make_aware(int(i), "alert")
            # phone alerts wake people at night until the network goes
            if self.phones_ok():
                woke = alive & H.asleep & ~H.aware & (rng.random(H.n) < 0.08)
                H.asleep[woke] = False
            # the radio station repeats the evacuation order (and later, the cordon)
            if self.tick < self.radio_off_tick and self.tick % 6 == 0:
                rad = alive & H.aware & ~H.heard_evac & (rng.random(H.n) < 0.25)
                H.heard_evac[rad] = True
                if self.traffic.cordon:
                    rc = alive & H.aware & (rng.random(H.n) < 0.25)
                    self.cordon_heard[rc] = True
        # phone calls to family
        if self.phones_ok() and self.tick % 2 == 0:
            first = self.saw if self.alert_tick < 0 else np.ones(H.n, bool)
            callers = np.flatnonzero(alive & H.aware & ~H.asleep & (H.aware_tick >= self.tick - 6) & ~H.dependent & first)
            p_ok = 0.5 if self.alert_tick < 0 else 0.9 if (self.alert_tick < 0 or self.tick < self.alert_tick + cfg.time.phones_overload_hours * 60 / self.dt_min) else 0.25
            for i in callers[:5000]:
                for m in H.hh_members[H.hh[i]]:
                    if m != i and H.alive[m] and not H.aware[m] and rng.random() < p_ok:
                        H.asleep[m] = False
                        self._make_aware(int(m), "phone")
        # word of mouth inside buildings
        if inside.any():
            aw = inside & H.aware & ~H.asleep & (self.saw if self.alert_tick < 0 else True)
            has_aw = np.zeros(self.world.n_b, bool)
            has_aw[H.b[aw]] = True
            p_tell = 0.4 if self.alert_tick >= 0 else 0.15
            told = inside & ~H.aware & ~H.asleep & has_aw[bidx] & (rng.random(H.n) < p_tell)
            for i in np.flatnonzero(told):
                self._make_aware(int(i), "told")
        # fear
        moan = self.moan.level[cells]
        target = np.minimum(10.0, threat * 1.4 + H.infected * H.knows_bitten * 3.0 + np.where(awake, moan * 4.0, 0.0))
        H.fear = np.where(alive, np.maximum(H.fear * 0.985, target), H.fear).astype(np.float32)
        H.fear[alive & H.aware] = np.maximum(H.fear[alive & H.aware], 0.8)
        # react to rising threat
        rising = alive & H.aware & (threat > self.threat_prev + 0.5)
        # already running: keep running rather than re-think every few minutes
        rising &= ~((H.action == A_FLEE) & H.moving & (self.tick - H.action_tick < self.ai.FLEE_COMMIT_TICKS))
        H.decide_now |= rising
        self.threats_today += np.where(threat > 0.5, 1.0 / 12, 0.0).astype(np.float32)
        self.threat_prev = threat
        self.threat = threat
        # aware people sleep at night when things are calm
        h = self.hour
        night = h >= 22.5 or h < 5.5
        if night:
            sleepy = alive & H.aware & inside & ~H.asleep & (threat == 0) & (H.fear < 5) & \
                np.isin(H.action, (A_STAY, A_HIDE, A_FOLLOW, A_FORTIFY, A_ISOLATE, A_CONCEAL, A_BUNKER)) & (rng.random(H.n) < 0.25)
            H.asleep[sleepy] = True
        elif 5.5 <= h < 7.5:
            up = H.asleep & H.aware & (rng.random(H.n) < 0.3)
            H.asleep[up] = False

    def phones_ok(self) -> bool:
        return self.util.phones_ok()

    def _routine(self) -> None:
        """Unaware people follow their normal lives (hourly)."""
        if self.tick % max(1, int(60 / self.dt_min)) != 0:
            return
        H = self.H
        want = population.scheduled_building(H, self.world, self.hour, self.dow)
        mv = np.flatnonzero(H.alive & ~H.aware & ~H.patient & (H.mode == M_INSIDE) & (want != H.b) & ~H.infected
                            | (H.alive & ~H.aware & H.infected & ~H.patient & (H.mode == M_INSIDE) & (want != H.b)))
        if len(mv):
            self._commute(mv, want)
            self._recount_occupancy()
        h = self.hour
        un = H.alive & ~H.aware & ~H.patient
        home = H.b == H.home
        if h >= 23 or h < 6:
            H.asleep[un & home] = True
        elif 6 <= h < 7:
            H.asleep[un] = False

    def _commute(self, ids, want) -> None:
        """People who don't know yet drive to work or home along the roads, at car speed.
        They count as being in a moving car: the dead don't see them on the way."""
        H = self.H
        wb = self.world.b
        A = self.actions
        from collections import deque
        for i in ids:
            i = int(i)
            b = int(want[i])
            x0, y0 = float(H.x[i]), float(H.y[i])
            x1, y1 = float(wb["x"][b]), float(wb["y"][b])
            if math.hypot(x1 - x0, y1 - y0) < 150:
                self.move_inside(i, b, 0)
                continue
            pts = A._land_route(x0, y0, x1, y1, drive=True)
            H.path[i] = deque(pts)
            H.dest_x[i], H.dest_y[i] = pts[0]
            H.target_b[i] = b
            H.mode[i] = M_WALK
            H.b[i] = -1
            H.floor[i] = 0
            H.moving[i] = True
            H.speed[i] = 13.0
            A.commute[i] = True
            A.exit_target.pop(i, None) if hasattr(A, "exit_target") else None

    def _decide(self) -> None:
        H = self.H
        due = H.alive & H.aware & ~H.dependent & (H.mode != M_ESCAPED) & \
            (H.decide_now | ((H.next_decide <= self.tick) & ~H.asleep))
        due &= ~(H.moving & ~H.decide_now & (H.mode == M_WALK))
        ids = np.flatnonzero(due)
        if len(ids) > 6000:
            # under extreme load, urgent ones first, the rest next tick
            urgent = ids[H.decide_now[ids]]
            rest = ids[~H.decide_now[ids]]
            ids = np.concatenate([urgent, rest[: max(0, 6000 - len(urgent))]])
        for i in ids:
            i = int(i)
            if H.alive[i]:
                self.ai.decide(i)

    # ================================================================ helpers used by the AI and actions
    def stronghold_of(self, i: int) -> int:
        """A fortified place this person owns: their workplace or home with a bunker, or the gun shop."""
        H = self.H
        wb = self.world.b
        for b in (int(H.home[i]), int(H.work[i])):
            if b < 0:
                continue
            if wb["child"][b] >= 0 or (wb["type"][b] == B_GUNSHOP and H.job[i] == J_GUNSHOP):
                if not self.b_breached[b]:
                    return b
        return -1

    def full(self, b: int) -> bool:
        return self.b_occ[b] >= 2 * int(self.world.b["cap"][b])

    def has_water(self, b: int) -> bool:
        wb = self.world.b
        if wb["well"][b] or wb["lakeside"][b] or wb["island"][b] or self.b_near_water[b]:
            return True
        # town mains while the water plant keeps them up; electric well pumps in the country while there is power
        if wb["town"][b] >= 0:
            return self.util.water_on
        return bool(self.util.b_power[b]) and wb["type"][b] not in (B_BUNKER, B_DOCK)

    def walk_speed(self, i: int) -> float:
        H = self.H
        c = self.cfg.humans
        s = c.walk_base_mps + c.walk_per_fitness * float(H.fitness[i])
        s *= max(0.25, 1.0 - float(H.injury[i]) / 12.0)
        legs = self.wounds.limbs_out(i)[1]
        if legs:
            s *= 0.45 if legs == 1 else 0.25          # a crutch, or carried
        if H.hunger[i] > 5:
            s *= 0.8
        if H.dependent[i]:
            s = min(s, 0.9)
        # the load: a full pack costs a quarter of their pace, more than that much worse
        cc = c.carry
        r = self.load_kg(i) / max(1.0, self.carry_kg(i))
        if r > 0.2:
            s *= max(float(cc.slow_floor), 1.0 - float(cc.slow_at_full) * r if r <= 1.0
                     else 1.0 - float(cc.slow_at_full) - 0.5 * (r - 1.0))
        return float(s)

    # ------------------------------------------------------------ carrying
    def carry_kg(self, i: int) -> float:
        """What person i can carry on foot all day, in kg."""
        H = self.H
        cc = self.cfg.humans.carry
        kg = float(H.weight[i]) * (float(cc.base_frac) + float(cc.frac_per_strength) * float(H.strength[i]))
        kg *= max(0.2, 1.0 - float(H.injury[i]) / 10.0)
        return min(kg, float(cc.max_kg))

    def load_kg(self, i: int) -> float:
        H = self.H
        cc = self.cfg.humans.carry
        return (float(H.food[i]) * float(cc.food_kg) + float(H.water[i]) * float(cc.water_kg)
                + float(cc.gun_kg[int(H.gun[i])]) + float(H.ammo[i]) * float(cc.round_kg))

    def room_kg(self, i: int, b: int = -1) -> float:
        """Spare carrying for person i: their own back, and the vehicle they came in if it is parked at b."""
        kg = max(0.0, self.carry_kg(i) - self.load_kg(i))
        if b >= 0:
            kg += self.cargo_kg(i, b)
        return kg

    def cargo_kg(self, i: int, b: int) -> float:
        v = int(self.H.rode[i])
        V = self.traffic.V
        if v < 0 or int(V.b[v]) != b or V.state[v] != V_PARKED:
            return 0.0
        return float(self.cfg.humans.carry.vehicle_kg[int(V.kind[v])])

    def party_room_kg(self, party, b: int = -1) -> float:
        """A party's spare carrying, the vehicles they came in counted once each."""
        kg = sum(max(0.0, self.carry_kg(m) - self.load_kg(m)) for m in party)
        if b >= 0:
            V = self.traffic.V
            seen = set()
            for m in party:
                v = int(self.H.rode[m])
                if v >= 0 and v not in seen and int(V.b[v]) == b and V.state[v] == V_PARKED:
                    seen.add(v)
                    kg += float(self.cfg.humans.carry.vehicle_kg[int(V.kind[v])])
        return kg

    def days_fit(self, kg: float, what: str) -> float:
        """Person-days of food or water that fit in kg."""
        cc = self.cfg.humans.carry
        return kg / float(cc.food_kg if what == "food" else cc.water_kg)

    def family_apart(self, i: int):
        H = self.H
        apart = child = False
        here_b, here_v = int(H.b[i]), int(H.veh[i])
        for m in H.hh_members[H.hh[i]]:
            if m == i or not H.alive[m] or H.mode[m] == M_ESCAPED or H.infected[m] and H.knows_bitten[m] and not H.aware[i]:
                continue
            if (here_b >= 0 and H.b[m] == here_b) or (here_v >= 0 and H.veh[m] == here_v):
                continue
            if H.group[m] >= 0 and H.group[m] == H.group[i]:
                continue
            apart = True
            if H.dependent[m] or H.age[m] < 16:
                child = child or H.age[i] >= 18
        return apart, child

    def family_meeting_point(self, i: int) -> int:
        H = self.H
        near = -1
        for m in H.hh_members[H.hh[i]]:
            if m != i and H.alive[m] and H.mode[m] != M_ESCAPED and (H.dependent[m] or H.age[m] < 14) and H.b[m] >= 0:
                if H.b[m] != H.b[i]:
                    return int(H.b[m])            # a child somewhere else: there first
                near = int(H.b[m])
        return near if near >= 0 else int(H.home[i])

    def followers_here(self, i: int) -> list:
        H = self.H
        out = []
        gid = int(H.group[i])
        g = self.social.groups.get(gid) if gid >= 0 else None
        if g is not None and g.leader == i:
            for m in g.members:
                if m != i and H.alive[m] and H.action[m] == A_FOLLOW and H.mode[m] == H.mode[i] and \
                        ((H.b[i] >= 0 and H.b[m] == H.b[i]) or (H.b[i] < 0 and abs(H.x[m] - H.x[i]) + abs(H.y[m] - H.y[i]) < 60)):
                    out.append(int(m))
        if H.age[i] >= 16:
            for m in H.hh_members[H.hh[i]]:
                if (m != i and m not in out and H.alive[m] and (H.dependent[m] or H.age[m] < 13)
                        and H.b[m] == H.b[i] and H.b[i] >= 0):
                    out.append(int(m))
        return out

    def evac_exit(self, i: int) -> int:
        H = self.H
        w = self.world
        closed = self.evacuation.closed
        if H.heard_evac[i] and closed.get(w.exits[w.evac_exit]["name"], 0) <= self.tick:
            return w.evac_exit
        x, y = float(H.x[i]), float(H.y[i])
        major = [k for k, e in enumerate(w.exits) if not e.get("minor")]
        major = [k for k in major if closed.get(w.exits[k]["name"], 0) <= self.tick] or major
        return int(min(major, key=lambda k: math.hypot(w.node_x[w.exits[k]["node"]] - x, w.node_y[w.exits[k]["node"]] - y)))

    def bite_is_fatal_known(self, i: int) -> bool:
        """Does this person know that a bite means you turn? Not on the first night."""
        if self.know.on:
            return self.know.fatal_known(i)
        return bool(self.saw_turn[i]) or (self.alert_tick >= 0 and self.tick - self.alert_tick > 6)

    def cordon_known(self, i: int) -> bool:
        return bool(self.cordon_heard[i]) and self.traffic.cordon

    def refused_for(self, i: int):
        """The doors i won't go to: shut on them for good, or ringed by the dead when they last looked."""
        r = getattr(self, "_refused", {}).get(i)
        s = self._shun.get(i)
        if not s:
            return r
        live = {b for b, t in s.items() if t > self.tick}
        if len(live) != len(s):
            if live:
                self._shun[i] = {b: s[b] for b in live}
            else:
                del self._shun[i]
        if not live:
            return r
        return (set(r) | live) if r else live

    def _look_ahead(self) -> None:
        """People walking to a door look at it as they come up: the dead milling around it, not only the
        ones at the door or inside, turn them back to look for somewhere else."""
        H = self.H
        wb = self.world.b
        cfg = self.cfg.humans
        far = float(cfg.get("look_ahead_m_night" if self.is_night else "look_ahead_m_day", 120 if self.is_night else 300))
        w = np.flatnonzero(H.alive & (H.mode == M_WALK) & H.moving & (H.target_b >= 0) & H.aware & ~self.actions.commute
                           & (self.actions.tow < 0))
        if not len(w):
            return
        w = w[(H.action[w] != A_RESCUE) & (H.action[w] != A_FIGHT) & (H.action[w] != A_RAID)]
        if not len(w):
            return
        tb = H.target_b[w]
        bx, by = wb["x"][tb], wb["y"][tb]
        d = np.hypot(bx - H.x[w], by - H.y[w])
        cells = self.sound.cells(bx, by)
        # close enough to the door, they make a dash for it rather than turn their back on them
        dash = float(cfg.get("dash_m", 30.0))
        look = (d <= far) & (d > dash) & ((self.b_pressure[tb] > 0) | (self.z_in_b[tb] > 0) | self.b_breached[tb] | (self.z_cnt3[cells] > 0))
        if not look.any():
            return
        swarm_m = float(cfg.get("swarm_m", 60.0))
        swarm_n = int(cfg.get("swarm_n", 3))
        zi = None
        Z = self.Z
        for k in np.flatnonzero(look).tolist():
            i, b = int(w[k]), int(tb[k])
            rg = self.social.groups.get(int(H.group[i]))
            if rg is not None and rg.kind == "raid":
                continue
            # a door broken in days ago, with nobody there now, is no reason to turn back
            if self.b_pressure[b] > 0 or self.z_in_b[b] > 0:
                n_around = max(int(self.b_pressure[b]), int(self.z_in_b[b]))
            else:
                if zi is None:
                    zi = combat.ZombieIndex(self)
                zs = zi.near(float(bx[k]), float(by[k]))
                if len(zs) == 0:
                    continue
                zs = zs[Z.alive[zs]]
                n_around = int((np.hypot(Z.x[zs] - bx[k], Z.y[zs] - by[k]) <= swarm_m).sum())
                if n_around < swarm_n:
                    continue
            self._shun.setdefault(i, {})[b] = self.tick + int(cfg.get("shun_hours", 12)) * 12
            if int(self.actions.flee_to[i]) == b:
                self.actions.flee_to[i] = -1
            H.moving[i] = False
            H.path.pop(i, None)
            H.target_b[i] = -1
            H.decide_now[i] = True
            self.counters["turned_from_door"] = self.counters.get("turned_from_door", 0) + 1
            if self.tick - self._door_logged.get(i, -10**9) >= self.ticks_per_day:
                self._door_logged[i] = self.tick         # once a day each: the story needs the first, not every one
                self.log.ev("turned_from_door", a=i, bld=b, n=n_around, d=round(float(d[k])))

    def shelter_ok(self, i: int, b: int) -> bool:
        """Is b still worth running for: standing, empty of the dead, not besieged, not full, not refused."""
        wb = self.world.b
        if self.b_breached[b] or self.z_in_b[b] > 0 or self.b_pressure[b] > 0 or self.b_occ[b] >= 2 * wb["cap"][b]:
            return False
        refused = self.refused_for(i)
        return not (refused and b in refused)

    def nearest_shelter(self, i: int, away: bool = False, radius: float = 700.0) -> int:
        H = self.H
        w = self.world
        wb = w.b
        x, y = float(H.x[i]), float(H.y[i])
        cand = self._cands_near(i, radius)
        if len(cand) == 0:
            cand = np.array(w.b_tree.query((x, y), k=8)[1], dtype=np.int64)
        cand = cand[(cand != H.b[i]) & ~self.b_breached[cand] & (self.z_in_b[cand] == 0) &
                    (wb["type"][cand] != B_BUNKER) & ~wb["island"][cand] & (self.b_pressure[cand] == 0) &
                    (self.b_occ[cand] < 2 * wb["cap"][cand])]
        refused = self.refused_for(i)
        if refused and len(cand):
            cand = _drop(cand, refused)
        if len(cand) == 0:
            return -1
        if self.shelter_on:
            # a garden shed or a carport only when the dead are on top of them; a barn sooner than that
            desp = self.desperation(i, away)
            cand = cand[(self.b_shelter_q[cand] >= float(self.cfg.shelter.min_q)) | (desp >= float(self.cfg.shelter.any_at))]
            if len(cand) == 0:
                return -1
        bx, by = wb["x"][cand], wb["y"][cand]
        d = np.hypot(bx - x, by - y)
        zc = self.z_cnt3[self.sound.cells(bx, by)]
        score = d + 250.0 * zc + 400.0 * (self.b_occ[cand] >= wb["cap"][cand])
        if self.shelter_on:
            score += (1.0 - self.b_shelter_q[cand]) * float(self.cfg.shelter.poor_m) * (1.0 - desp)
        if away:
            cen = self.zombie_centroid(x, y, 400)
            if cen is not None:
                toward = ((bx - x) * (cen[0] - x) + (by - y) * (cen[1] - y)) / (d + 1)
                score += np.maximum(0, toward) * 2.0
                score += np.where(d < 120, 300, 0)
        # enclaves with gates: only if they'd likely let me in
        return int(cand[int(np.argmin(score))])

    def desperation(self, i: int, away: bool = False) -> float:
        """How little choice they have about where to get inside: 0 with none of the dead about, 1 with
        them right there. Running from them counts for something on its own."""
        H = self.H
        close = float(self.z_cnt3[self.sound.cells(np.array([H.x[i]]), np.array([H.y[i]]))[0]])
        d = min(1.0, close / float(self.cfg.shelter.desperate_close))
        return max(d, 0.5) if away else d

    def better_shelter(self, i: int) -> int:
        """Somewhere clearly better to wait it out than the poor place they are in: standing, empty of the
        dead, not besieged or full, within reach; the nearest of the good ones, with the dead around it
        counted against it."""
        H = self.H
        wb = self.world.b
        b = int(H.b[i])
        q0 = float(self.b_shelter_q[b]) if b >= 0 else 0.0
        cfg = self.cfg.shelter
        x, y = float(H.x[i]), float(H.y[i])
        cand = np.array(self.world.b_tree.query_ball_point((x, y), float(cfg.move_m)), dtype=np.int64)
        if len(cand) == 0:
            return -1
        cand = cand[(cand != b) & (self.b_shelter_q[cand] >= q0 + float(cfg.better_by)) & ~self.b_breached[cand]
                    & (self.z_in_b[cand] == 0) & (self.b_pressure[cand] == 0) & (wb["type"][cand] != B_BUNKER)
                    & ~wb["island"][cand] & (self.b_occ[cand] < wb["cap"][cand])]
        refused = self.refused_for(i)
        if refused and len(cand):
            cand = _drop(cand, refused)
        if len(cand) == 0:
            return -1
        bx, by = wb["x"][cand], wb["y"][cand]
        score = np.hypot(bx - x, by - y) + 300.0 * self.z_cnt3[self.sound.cells(bx, by)] \
            + 600.0 * (np.isin(wb["type"][cand], RESIDENTIAL) & (self.b_occ[cand] > 0))
        return int(cand[int(np.argmin(score))])

    def _cands_near(self, i: int, radius: float) -> np.ndarray:
        H = self.H
        # Cache geometry only, never the changing danger, occupancy or supplies.
        key = (float(H.x[i]), float(H.y[i]), radius)
        cache = self.__dict__.setdefault("_nearby", {})
        if key not in cache:
            if len(cache) >= 2048:
                cache.clear()
            ids = np.asarray(self.world.b_tree.query_ball_point(key[:2], radius), dtype=np.int64)
            if len(ids) > 2048:
                return ids
            ids.flags.writeable = False
            cache[key] = ids
        return cache[key]

    def find_supplies(self, i: int, water: bool = False, meds: bool = False) -> int:
        H = self.H
        wb = self.world.b
        known = np.array(sorted(self.social.known_places(i)), dtype=np.int64)
        near = self._cands_near(i, 900.0)
        if water and not self.util.water_on:
            # everyone knows where the creek or the stock pond is: walk out to it
            far = self._cands_near(i, 4000.0)
            if len(far):
                near = np.concatenate([near, far[self.b_near_water[far] | self.world.b["well"][far]]])
        cand = _union(known, near) if len(near) else known
        cand = cand[(cand != H.b[i]) & (wb["type"][cand] != B_BUNKER) & (self.b_occ[cand] < 2 * wb["cap"][cand])]
        refused = self.refused_for(i)
        if refused:
            cand = _drop(cand, refused)
        dry = self._dry.get(i)
        if dry:
            recent = {b for b, t in dry.items() if self.tick - t < self.ticks_per_day}
            if recent:
                cand = _drop(cand, recent)
        if len(cand) == 0:
            return -1
        if meds:
            supply = wb["chronic"][cand]
        elif water:
            supply = wb["water"][cand] + np.where(wb["well"][cand] | wb["lakeside"][cand] | self.b_near_water[cand], 50.0, 0.0)
            if self.util.water_on:
                supply = supply + 30.0
        else:
            supply = wb["food"][cand]
        # other people's homes that are occupied are not fair game
        occupied_home = np.isin(wb["type"][cand], RESIDENTIAL) & (self.b_occ[cand] > 0)
        enclave = np.array([c in self.social.safe_places for c in cand])
        ok = (supply > 2.0) & ~occupied_home & ~enclave
        cand, supply = cand[ok], supply[ok]
        if len(cand) == 0:
            return -1
        d = np.hypot(wb["x"][cand] - H.x[i], wb["y"][cand] - H.y[i])
        danger = self.z_cnt3[self.sound.cells(wb["x"][cand], wb["y"][cand])] + self.z_in_b[cand] * 0.5
        score = np.minimum(supply, 60.0) / (1.0 + d / 1500.0) / (1.0 + danger)
        return int(cand[int(np.argmax(score))])

    def _medics(self) -> np.ndarray:
        """Count of awake, aware people with medical skill 6+ in each building (once per tick)."""
        if getattr(self, "_medic_tick", -1) != self.tick:
            H = self.H
            m = H.alive & (H.mode == M_INSIDE) & (H.b >= 0) & (H.medical >= 6) & H.aware & ~H.asleep
            self._medic_cnt = np.bincount(H.b[m], minlength=self.world.n_b)
            self._medic_tick = self.tick
        return self._medic_cnt

    def medic_present(self, b: int, exclude: int = -1) -> bool:
        n = int(self._medics()[b])
        H = self.H
        if exclude >= 0 and H.b[exclude] == b and H.medical[exclude] >= 6 and H.aware[exclude] and not H.asleep[exclude]:
            n -= 1
        return n > 0

    def find_medical(self, i: int) -> int:
        H = self.H
        wb = self.world.b
        known = np.sort(np.fromiter(self.social.known_places(i), dtype=np.int64))   # sorted: ties go the same way after a reload
        near = self._cands_near(i, 3000.0)
        cand = _union(known, near) if len(near) else known
        refused = self.refused_for(i)
        if refused:
            cand = _drop(cand, refused)
        cand = cand[self.b_occ[cand] < 2 * wb["cap"][cand]]
        if len(cand) == 0:
            return -1
        medic = self._medics()[cand] > 0
        if H.b[i] >= 0 and H.medical[i] >= 6:
            medic &= ~((cand == H.b[i]) & (self._medics()[cand] <= 1))
        t = wb["type"][cand]
        stock = wb["meds"][cand] + wb["chronic"][cand] / 100
        shop = np.isin(t, (B_PHARMACY, B_CLINIC, B_HOSPITAL)) & (stock > 0.5)
        ok = medic | shop
        if not ok.any():
            return -1
        cand, medic = cand[ok], medic[ok]
        d = np.hypot(wb["x"][cand] - H.x[i], wb["y"][cand] - H.y[i])
        s = np.where(medic, 3.0, 1.0) / (1.0 + d / 3000) / (1 + self.z_in_b[cand] + self.b_pressure[cand] / 10)
        return int(cand[int(np.argmax(s))])

    def best_safe_place(self, i: int):
        H = self.H
        wb = self.world.b
        known = H.known.get(i)
        if not known:
            return -1, 0.0
        my = max(float(getattr(H, s)[i]) for s in ("farming", "medical", "mechanic", "firearm", "fitness", "driving"))
        best, ba = -1, 0.0
        refused = self.refused_for(i) or ()
        for b in sorted(known & self.social.safe_places.keys()):    # sorted: a tie goes the same way after a reload
            sp = self.social.safe_places[b]
            if b in refused:
                continue
            gate = float(sp.get("gate", 0))
            appeal = 1.0 if (gate <= 0 or my >= gate) else 0.35
            if gate > 0:
                appeal *= max(0.05, 1.0 - float(H.independence[i]) / 11.0)
            d = math.hypot(float(wb["x"][b] - H.x[i]), float(wb["y"][b] - H.y[i]))
            appeal /= (1.0 + d / 15000.0)
            if self.b_breached[b]:
                appeal *= 0.1
            if appeal > ba:
                best, ba = int(b), appeal
        # out on the water, where the dead can't walk: if they know of it and there's a boat at the ramp
        isl = self.world.pois.get("island_cabin", -1)
        marina = self.world.pois.get("marina", -1)
        if isl >= 0 and marina >= 0 and isl in known and H.b[i] != isl and wb["boats"][marina] > 0 \
                and self.b_occ[isl] < wb["cap"][isl] and isl not in refused:
            d = math.hypot(float(wb["x"][marina] - H.x[i]), float(wb["y"][marina] - H.y[i]))
            appeal = 0.8 / (1.0 + d / 15000.0)
            if appeal > ba:
                best, ba = int(isl), appeal
        return best, ba

    def rural_target(self, i: int) -> int:
        H = self.H
        wb = self.world.b
        x, y = float(H.x[i]), float(H.y[i])
        refused = self.refused_for(i) or ()
        mar = self.world.pois.get("marina", -1)
        boat = mar >= 0 and wb["boats"][mar] > 0
        known = [b for b in sorted(self.social.known_places(i)) if wb["town"][b] < 0 and wb["type"][b] in (B_FARMHOUSE, B_CABIN, B_HOUSE)
                 and not self.b_breached[b] and b not in refused and not self.full(b) and (boat or not wb["island"][b])]
        if known:
            return int(min(known, key=lambda b: math.hypot(wb["x"][b] - x, wb["y"][b] - y)))
        # chimney smoke in the daytime
        if not self.is_night:
            near = self._cands_near(i, 7000.0)
            if len(near):
                smoke = near[wb["stove"][near] & (self.b_occ[near] > 0) & (wb["town"][near] < 0) &
                             (self.b_occ[near] < 2 * wb["cap"][near])]
                smoke = np.array([b for b in smoke if b not in refused], dtype=np.int64)
                if len(smoke):
                    d = np.hypot(wb["x"][smoke] - x, wb["y"][smoke] - y)
                    b = int(smoke[np.argmin(d)])
                    self.social.learn(i, b, "smoke")
                    return b
        # otherwise: some remote farm out past the edge of town
        k = self.rng.integers(0, 10**9)
        farms = self._farm_ids()
        if len(farms) == 0:
            return -1                    # a cropped county with no farms in it
        sample = farms[self.rng.integers(0, len(farms), 24)]
        d = np.hypot(wb["x"][sample] - x, wb["y"][sample] - y)
        ok = (d > 3500) & (d < 14000) & ~self.b_breached[sample] & (self.b_occ[sample] == 0)
        if not ok.any():
            return -1
        s = sample[ok]
        remote = -self.z_far[self.sound.cells(wb["x"][s], wb["y"][s])] - d[ok] / 4000.0 + self.rng.uniform(0, 1, len(s))
        return int(s[int(np.argmax(remote))])

    def _farm_ids(self) -> np.ndarray:
        if not hasattr(self, "_farms"):
            self._farms = np.flatnonzero(self.world.b["type"] == B_FARMHOUSE)
        return self._farms

    def find_people(self, i: int) -> int:
        H = self.H
        b, a = self.best_safe_place(i)
        if b >= 0:
            return b
        near = self._cands_near(i, 1500.0)
        if len(near) == 0:
            return -1
        near = near[(self.b_occ[near] >= 2) & (near != H.b[i]) & (self.z_in_b[near] == 0) & (self.b_occ[near] < 2 * self.world.b["cap"][near])]
        refused = self.refused_for(i) or ()
        near = np.array([b for b in near if b not in refused], dtype=np.int64)
        if len(near) == 0:
            return -1
        d = np.hypot(self.world.b["x"][near] - H.x[i], self.world.b["y"][near] - H.y[i])
        return int(near[int(np.argmin(d))])

    def group_has_skill(self, i: int, stat: str, v: float) -> bool:
        H = self.H
        g = self.social.groups.get(int(H.group[i]))
        if g is None:
            return False
        arr = getattr(H, stat)
        return any(arr[m] >= v and H.alive[m] and H.b[m] == H.b[i] for m in g.members)

    def vulnerable_nearby(self, i: int) -> list:
        H = self.H
        b = int(H.b[i])
        if b < 0:
            return []
        out = []
        for p in self.people_in(b):
            if p == i or not H.mobile[p] or abs(int(H.floor[p]) - int(H.floor[i])) > 0:
                continue
            g = self.social.groups.get(int(H.group[p]))
            if g is not None and g.leader != p and g.leader != i and H.alive[g.leader] and H.b[g.leader] == b:
                continue
            if H.infected[p] and H.knows_bitten[p]:
                continue
            if not H.aware[p] or H.nerve_eff(p) < 5 or H.patient[p]:
                out.append(p)
        return out

    def help_call_for(self, i: int):
        if not self.help_calls:
            return None
        H = self.H
        wb = self.world.b
        if H.radio[i] < 2 and not (H.b[i] >= 0 and wb["radio"][H.b[i]] >= 1):
            return None
        if H.mode[i] != M_INSIDE or self.traffic.parked_vehicle(int(H.b[i]), i) is None:
            return None
        for c in self.help_calls:
            if self.tick - c["tick"] > 24 or c["caller"] == i:
                continue
            if H.group[i] >= 0 and H.group[i] == H.group[c["caller"]]:
                continue
            # you drive at a horde for people you trust, or if you are that kind of person
            if self.social.get(i, c["caller"]) < 3.5 and H.compassion[i] < 7.5:
                continue
            d = math.hypot(float(wb["x"][c["b"]] - H.x[i]), float(wb["y"][c["b"]] - H.y[i]))
            if d > 20000:
                continue
            return c["caller"], c["b"]
        return None

    def move_inside(self, p: int, b: int, floor: int = 0) -> None:
        H = self.H
        wb = self.world.b
        if H.mode[p] == M_INSIDE and H.b[p] >= 0:
            self.b_occ[H.b[p]] -= 1
        H.b[p] = b
        H.mode[p] = M_INSIDE
        H.floor[p] = floor
        H.moving[p] = False
        H.boat[p] = False
        H.x[p] = wb["x"][b] + self.rng.uniform(-6, 6)
        H.y[p] = wb["y"][b] + self.rng.uniform(-6, 6)
        self.b_occ[b] += 1
        if self._pidx is not None:
            self._recent.setdefault(b, []).append(int(p))
        H.path.pop(p, None)

    def take_boat(self, i: int) -> bool:
        H = self.H
        wb = self.world.b
        w = self.world
        marina = w.pois.get("marina", -1)
        isl = w.pois.get("island_cabin", -1)
        x, y = float(H.x[i]), float(H.y[i])
        at_island = math.hypot(x - w.lake["island_x"], y - w.lake["island_y"]) < 300
        src = isl if at_island else marina
        dst = marina if at_island else isl
        if src < 0 or wb["boats"][src] <= 0:
            self.log.ev("no_boat", a=i, bld=src)
            # don't come back for a boat that isn't there
            self._refused = getattr(self, "_refused", {})
            self._refused.setdefault(i, set()).add(int(dst))
            return False
        wb["boats"][src] -= 1
        wb["boats"][dst] += 1
        H.boat[i] = True
        for f in np.flatnonzero(self.actions.tow == i):
            H.boat[f] = True
        self.log.ev("boat", a=i, frm=int(src), to=int(dst))
        return True

    def pick_gun(self, b: int) -> int:
        """Which gun comes out of a building's cabinet: a farmhouse's deer rifle, a gun shop's rack,
        the sheriff's armory (shotguns and carbines)."""
        t = int(self.world.b["type"][b]) if b >= 0 else -1
        if t == B_SHERIFF:
            p = (0.3, 0.05, 0.35, 0.3)
        elif t == B_GUNSHOP:
            p = (0.35, 0.2, 0.2, 0.25)
        elif t in (B_FARMHOUSE, B_CABIN):
            p = (0.25, 0.4, 0.25, 0.1)
        else:
            p = (0.42, 0.18, 0.25, 0.15)
        return int(self.rng.choice([1, 2, 3, 4], p=p))

    def b_ammo_take(self, b: int, i: int) -> bool:
        wb = self.world.b
        H = self.H
        if H.gun[i] == 0 and wb["guns"][b] > 0:
            wb["guns"][b] -= 1
            H.gun[i] = self.pick_gun(b)
        if wb["ammo"][b] > 0 and H.gun[i] > 0:
            take = min(float(wb["ammo"][b]), 300.0)
            wb["ammo"][b] -= take
            H.ammo[i] += int(take)
        return H.gun[i] > 0 and H.ammo[i] > 0

    # ================================================================ arrivals, deaths, escapes
    def arrive_at_building(self, p: int, b: int) -> None:
        H = self.H
        wb = self.world.b
        if not H.alive[p] or b < 0:
            return
        H.boat[p] = False
        # someone sent to trade talks at the gate and doesn't go in
        er = self.intents.of.get(p)
        if er is not None and er["what"] == "trade" and er["stage"] == "out" and b == er["src"]:
            self.intents.arrived(p, b)
            return
        rg = self.social.groups.get(int(H.group[p]))
        raiding = rg is not None and rg.kind == "raid" and b in (rg.target_b, rg.base_b)
        # an enclave's gate
        sp = None if raiding else self.social.safe_places.get(b)
        if raiding:
            pass
        elif sp is not None:
            g = self.social.groups.get(sp["gid"])
            if g is not None and H.group[p] != g.gid and not (H.group[p] >= 0 and self.social.groups.get(int(H.group[p])) and self.social.groups[int(H.group[p])].parent == g.gid):
                if not self.social.gate(p, g):
                    self._left_outside(p, b)
                    return
        # no room: a farmhouse can't hold a hundred people
        if not raiding and self.full(b) and not any(H.hh[q] == H.hh[p] for q in self.people_in(b)[:40]):
            self.log.ev("no_room", a=p, bld=b)
            self._refused = getattr(self, "_refused", {})
            self._refused.setdefault(p, set()).add(b)
            self._left_outside(p, b)
            return
        if not raiding and sp is None:
            # someone's home with the family in it: the host decides
            host = self._host(b, p)
            if host is not None and not self._admit(host, p, b):
                self._left_outside(p, b)
                return
        self.move_inside(p, b, 0 if int(wb["floors"][b]) <= 1 else int(self.rng.integers(0, wb["floors"][b])))
        self.actions.tow[p] = -1
        # whoever they led here comes inside with them: a family isn't split at the door
        for f in np.flatnonzero(self.actions.tow == p):
            f = int(f)
            self.actions.tow[f] = -1
            H.moving[f] = False
            H.decide_now[f] = True
            if H.alive[f] and H.mode[f] == M_WALK:
                self.move_inside(f, b, int(H.floor[p]))
        vis = H.visited.setdefault(p, set())
        vis.add(int(wb["type"][b]))
        if b != H.home[p]:
            self.social.learn(p, b, "visited")
        a = int(H.action[p])
        if p in self.intents.of and self.intents.arrived(p, b):
            a = -1
        if a == A_SCAVENGE:
            self._loot(p, b)
        elif a == A_SEEK_MEDICAL:
            self._treat_here(p, b)
            self._loot(p, b, meds_only=True)
        elif a == A_RAID:
            g = self.social.groups.get(int(H.group[p]))
            if g is not None and g.kind == "raid":
                if b == g.target_b and g.raid_state == "out":
                    if g.mission == "clear":
                        self.social.resolve_clearing(g, b)
                    else:
                        self.social.resolve_raid(g, b)
                    return
                if b == g.base_b:
                    self.social.raid_returned(g)
        elif a == A_RESCUE:
            pass
        # a band someone led out ends when they reach safety
        g = self.social.groups.get(int(H.group[p]))
        if g is not None and g.kind == "band" and g.leader == p:
            saved = [m for m in g.members if H.alive[m] and m != p]
            H.saves[p] += len(saved)
            self.log.ev("led_out", a=p, n=len(saved), people=saved, bld=b)
            for m in saved[:20]:
                self.intents.owe(m, p, "led me out")
            self.social.dissolve(g)
        # join the family group already here
        for m in H.hh_members[H.hh[p]]:
            if m != p and H.alive[m] and H.b[m] == b and H.group[m] >= 0 and H.group[p] < 0:
                self.social.join(int(H.group[m]), p)
                break
        if H.group[p] < 0:
            self._family_group(p)
        H.target_b[p] = -1
        H.decide_now[p] = True
        if self.actions.lock_on_arrival[p] and H.infected[p]:
            g = self.social.groups.get(int(H.group[p]))
            by = g.leader if g is not None and g.leader != p and H.b[g.leader] == b else p
            self.actions.lock_away(p, int(by))

    def _guardians(self) -> None:
        """Children under 13 stay with their own. One with a parent (or another grown-up of the household) in the
        same building or car is in that grown-up's group; one with nobody of their own there is taken in by the
        group sheltering in the building with them, so they share its food."""
        H = self.H
        here = H.alive & (H.mode != M_ESCAPED)
        place = np.where(H.b >= 0, H.b.astype(np.int64),
                         np.where(H.veh >= 0, np.int64(self.world.n_b) + H.veh, -1)).astype(np.int64)
        kids = np.flatnonzero(here & (H.age < 13) & (place >= 0))
        if len(kids) == 0:
            return
        adult = here & (H.age >= 16) & ~H.dependent
        ad = np.flatnonzero(adult & (place >= 0))
        M = np.int64(place.max() + 1)
        groups = self.social.groups
        found = np.zeros(len(kids), bool)
        if len(ad):
            akey = H.hh[ad].astype(np.int64) * M + place[ad]
            kkey = H.hh[kids].astype(np.int64) * M + place[kids]
            u, first = np.unique(akey, return_index=True)
            pos = np.minimum(np.searchsorted(u, kkey), len(u) - 1)
            found = u[pos] == kkey
            fk, fa = kids[found], ad[first[pos[found]]]
            ga = H.group[fa]
            off = (ga >= 0) & (H.group[fk] != ga)
            for k, g in zip(fk[off].tolist(), ga[off].tolist()):
                grp = groups.get(int(g))
                if grp is not None and grp.kind != "raid":
                    self.social.join(int(g), k, log=False)
        lone = kids[~found]
        lone = lone[H.b[lone] >= 0]
        for k in lone.tolist():
            b = int(H.b[k])
            g0 = groups.get(int(H.group[k])) if H.group[k] >= 0 else None
            ppl = self.people_in(b)
            if g0 is not None and any(adult[q] and H.group[q] == g0.gid for q in ppl):
                continue                          # with the grown-ups of their group already
            gs = [int(H.group[q]) for q in ppl if adult[q] and H.group[q] >= 0]
            gs = [g for g in gs if groups.get(g) is not None and groups[g].kind != "raid"]
            if not gs:
                continue
            g = max(set(gs), key=gs.count)
            self.social.join(g, k, log=False)
            if k not in self._taken_in:
                self._taken_in.add(k)
                L = groups[g].leader
                self.log.ev("took_in", a=L if H.alive[L] else None, b=k, bld=b, child=True)

    def _strays(self) -> None:
        """Young children who are outdoors with nobody leading them."""
        H = self.H
        lost = np.flatnonzero(H.alive & H.dependent & (H.mode == M_WALK) & ~H.moving & (self.actions.tow < 0))
        if len(lost) == 0:
            return
        grown = np.flatnonzero(H.alive & ~H.dependent & (H.age >= 16) & (H.mode == M_WALK) & H.aware)
        # nobody shepherds a crowd of strangers' children: a few each, their own always
        tow = self.actions.tow
        load = np.bincount(tow[tow >= 0], minlength=H.n)
        for c in lost:
            c = int(c)
            x, y = float(H.x[c]), float(H.y[c])
            if c not in self._stray_logged:
                self._stray_logged.add(c)
                self.log.ev("stranded", a=c, x=round(x), y=round(y))
            taker = -1
            if len(grown):
                d = np.hypot(H.x[grown] - x, H.y[grown] - y)
                fam = H.hh[grown] == H.hh[c]
                score = np.where(fam | (load[grown] < 3), d - fam * 1000.0, np.inf)
                k = int(np.argmin(score))
                if d[k] < 300 and np.isfinite(score[k]):
                    taker = int(grown[k])
                    load[taker] += 1
            if taker >= 0:
                self.actions.tow[c] = taker
                H.moving[c] = True
                if H.group[taker] >= 0:
                    self.social.join(int(H.group[taker]), c, log=False)
                self.log.ev("found_child", a=taker, b=c, family=bool(H.hh[taker] == H.hh[c]) or None)
                if H.hh[taker] != H.hh[c]:
                    self.intents.owe(c, taker, "found me")
                self.social.adjust(c, taker, 3.0, "found me")
                continue
            b = self.nearest_shelter(c, radius=1500.0)
            if b >= 0:
                self.actions.travel(c, b)

    def _left_outside(self, p: int, b: int) -> None:
        H = self.H
        H.mode[p] = M_WALK
        H.b[p] = -1
        H.moving[p] = False
        H.x[p] = self.world.b["x"][b] + self.rng.uniform(-25, 25)
        H.y[p] = self.world.b["y"][b] + self.rng.uniform(-25, 25)
        H.decide_now[p] = True
        H.target_b[p] = -1

    def _host(self, b: int, p: int):
        H = self.H
        wb = self.world.b
        if int(wb["type"][b]) not in RESIDENTIAL or b == H.home[p]:
            return None
        here = self.people_in(b)
        res = [q for q in here if H.home[q] == b and not H.dependent[q] and H.aware[q]]
        if not res:
            return None
        # family already inside (living here or sheltering here): nobody asks
        if any(H.hh[q] == H.hh[p] for q in here):
            return None
        if H.group[p] >= 0 and any(H.group[q] == H.group[p] for q in res):
            return None
        return max(res, key=lambda q: float(H.leadership[q]) + float(H.age[q]) / 30)

    def _admit(self, host: int, p: int, b: int) -> bool:
        H = self.H
        comp = float(H.compassion[host])
        tr = self.social.get(host, p)
        skill = max(float(H.medical[p]), float(H.farming[p]), float(H.mechanic[p]), float(H.fitness[p]) * 0.8)
        food_ok = float(self.world.b["food"][b]) / max(1, self.b_occ[b] + 1) > 10
        # the same door, asked again within a day: the answer hasn't changed
        last = self._host_refused.get((host, p), -10**9)
        if self.tick - last < self.ticks_per_day:
            return False
        p_ok = 0.15 + comp / 12 + (tr - 3) / 10 + (skill - 5) / 20 + (0.15 if food_ok else -0.2)
        if H.age[p] < 13:
            p_ok += 0.5                       # a child at the door
        if H.infected[p] and H.knows_bitten[p] and self.rng.random() < 0.3:
            p_ok -= 0.5
        ok = self.rng.random() < p_ok
        if not ok:
            self._host_refused[(host, p)] = self.tick
        self.log.ev("took_in" if ok else "refused", a=host, b=p, bld=b)
        if not ok:
            self._refused = getattr(self, "_refused", {})
            self._refused.setdefault(p, set()).add(b)
        if ok:
            self.social.adjust(p, host, 2.0, "took me in")
            self.intents.owe(p, host, "took me in")
            self.social.adjust(host, p, 0.5, "took them in")
            if not (self.rule.on and self.social.leads_elsewhere(p)):     # a guest, not a new member
                g = self.social.groups.get(int(H.group[host]))
                if g is None:
                    g = self.social.new_group("family", host, [q for q in self.people_in(b) if H.home[q] == b], base_b=b)
                self.social.join(g.gid, p)
                q = int(self.mood.partner[p]) if self.mood.on and self.mood.cfg.get("together", False) else -1
                if q >= 0 and H.alive[q] and H.b[q] == b and H.group[q] != g.gid:
                    self.social.join(g.gid, q)                # their partner, there with them, comes in too
        else:
            self.social.adjust(p, host, -1.5, "shut the door on me")
            self.intents.left_out(p, host, "shut the door on them")
        return ok

    def _loot(self, p: int, b: int, meds_only: bool = False) -> None:
        H = self.H
        wb = self.world.b
        took = {}
        if not meds_only:
            # drink their fill where they stand: the tap, the well, the creek, the bottles on the shelf
            if self.has_water(b):
                H.thirst[p] = 0.0
            elif H.thirst[p] > 0 and wb["water"][b] > 0:
                sip = min(float(H.thirst[p]), float(wb["water"][b]))
                wb["water"][b] -= sip
                H.thirst[p] -= sip
            # a pack full of food and no water: leave some food behind for the water
            cc = self.cfg.humans.carry
            if H.water[p] < 2.0 and (self.has_water(b) or wb["water"][b] > 0) and self.room_kg(p) < 2.0 * float(cc.water_kg):
                drop = min(max(0.0, float(H.food[p]) - 3.0),
                           (2.0 * float(cc.water_kg) - self.room_kg(p)) / float(cc.food_kg))
                if drop > 0:
                    H.food[p] -= drop
                    wb["food"][b] += drop
            # what fits: their own back, the people with them, the car they came in; water first,
            # then food, keeping a share of the room for each
            towed = [int(m) for m in np.flatnonzero(self.actions.tow == p)]
            room = self.room_kg(p, b) + sum(self.room_kg(m) for m in towed if H.alive[m])
            n_eat = 1 + len(towed)
            ww = min(float(wb["water"][b]), self.days_fit(room * 0.4, "water"), 6.0 * n_eat)
            if ww > 0:
                wb["water"][b] -= ww
                H.water[p] += ww
                took["water"] = round(ww, 1)
            if self.has_water(b) and H.water[p] < 4.0 * n_eat:
                # a pond, a well, a tap that still runs: fill every jug they can carry
                fill = min(4.0 * n_eat - float(H.water[p]), self.days_fit(room * 0.4, "water") - ww)
                if fill > 0:
                    H.water[p] += fill
                    took["water"] = round(took.get("water", 0.0) + fill, 1)
                    took["source"] = "well" if wb["well"][b] else "creek" if self.b_near_water[b] else "tap"
            room = max(0.0, self.room_kg(p, b) + sum(self.room_kg(m) for m in towed if H.alive[m]))
            want = min(float(wb["food"][b]), self.days_fit(room, "food"))
            if want > 0.05:
                wb["food"][b] -= want
                H.food[p] += want
                took["food"] = round(want, 1)
            if not took:
                # nothing here they could use or carry: don't come straight back for it
                self._dry.setdefault(p, {})[b] = self.tick
            if wb["ammo"][b] > 0 and (H.gun[p] or wb["guns"][b] > 0):
                a = min(float(wb["ammo"][b]), 300.0)
                wb["ammo"][b] -= a
                H.ammo[p] += int(a)
                took["ammo"] = int(a)
                if H.gun[p] == 0:
                    wb["guns"][b] -= 1
                    H.gun[p] = self.pick_gun(b)
        if wb["meds"][b] > 0:
            m = min(float(wb["meds"][b]), 6.0)
            wb["meds"][b] -= m
            H.meds[p] += int(m)
            took["meds"] = int(m)
        if wb["chronic"][b] > 0:
            c = min(float(wb["chronic"][b]), 45.0)
            wb["chronic"][b] -= c
            if H.chronic[p]:
                H.chronic_days[p] += c
            took["chronic"] = round(c)
        if took:
            self.log.ev("scavenged", a=p, bld=b, **took)
            if H.hunger[p] > 0.25 and H.food[p] >= 0.5:
                eat = min(float(H.hunger[p]), float(H.food[p]))
                H.food[p] -= eat
                H.hunger[p] -= eat
            if H.thirst[p] > 0.25 and H.water[p] >= 0.5:
                drink = min(float(H.thirst[p]), float(H.water[p]))
                H.water[p] -= drink
                H.thirst[p] -= drink

    def _treat_here(self, p: int, b: int) -> None:
        H = self.H
        medics = [q for q in self.people_in(b) if q != p and H.medical[q] >= 6 and H.aware[q]]
        if not medics:
            if H.meds[p] > 0 and H.wound_inf[p] and H.medical[p] >= 3:
                H.meds[p] -= 1
                st = H.pstage[p]
                st[st == 2] = 1                    # antibiotics: the infections back off (gangrene doesn't)
                self.wounds.sync(p)
            return
        m = max(medics, key=lambda q: float(H.medical[q]))
        self._treat(m, p)

    def _treat(self, medic: int, p: int) -> None:
        H = self.H
        wb = self.world.b
        # a wound is dressed, then left to heal: no re-dressing it every half hour
        if self.tick - int(self.last_treated[p]) < self.ticks_per_day // 4 and not H.wound_inf[p]:
            return
        self.last_treated[p] = self.tick
        b = int(H.b[medic])
        has_meds = H.meds[medic] > 0 or H.meds[p] > 0 or (b >= 0 and wb["meds"][b] > 0)
        infected = bool((H.pstage[p] == 2).any())
        if infected and has_meds:
            if H.meds[p] > 0:
                H.meds[p] -= 1
            elif H.meds[medic] > 0:
                H.meds[medic] -= 1
            else:
                wb["meds"][b] -= 1
        self.wounds.absorb(p)
        done = self.wounds.treat(medic, p, has_meds and infected)
        for what, k in done:
            if what == "amputated":
                self.counters["amputations"] = self.counters.get("amputations", 0) + 1
                self.log.ev("amputation", a=medic, b=p, part=PARTS[k], bld=b, meds=bool(has_meds))
                self.social.adjust(p, medic, 2.0, "took off my leg" if k in LEGS else "took off my arm")
                self.intents.owe(p, medic, "saved my life")
            elif what == "died":
                self.kill(p, D_WOUND)
                return
        H.medical[medic] = min(10.0, float(H.medical[medic]) + 0.02)
        self.social.adjust(p, medic, 1.2, "treated me")
        self.social.adjust(medic, p, 0.4, "treated them")
        self.log.ev("treated", a=medic, b=p, bld=b)
        if H.wound_inf[p] or float(H.injury[p]) > 3:
            self.intents.owe(p, medic, "treated my wound")

    def reach_county_line(self, i: int, ex: int) -> None:
        H = self.H
        name = self.world.exits[ex]["name"] if 0 <= ex < len(self.world.exits) else "county line"
        party = [int(f) for f in np.flatnonzero(self.actions.tow == i) if H.alive[f]]
        # one roll for the whole party: soldiers don't let the parents through and keep the children
        if self.traffic.cordon and self.rng.random() > float(H.survival[i]) / 25:
            self.cordon_heard[i] = True
            self.log.ev("turned_back_cordon", a=i, exit=name, people=party or None)
            H.decide_now[i] = True
            return
        group = (int(i), *party)
        if self.evacuation.blocked(name, group):
            H.decide_now[i] = True
            self.cordon_heard[i] = True
            return
        for f in group:
            self.escape(f, name, group)
        if i in self.intents.of:
            self.intents.close(i, "left")

    def escape(self, p: int, name: str, party=()) -> None:
        H = self.H
        if not H.alive[p] or H.mode[p] == M_ESCAPED:
            return
        self.evacuation.leave(p, name, party or (int(p),))
        H.path.pop(p, None)
        self._vis = None
        self.actions.commute[p] = False
        self.actions.isolated[p] = False
        if H.mode[p] == M_INSIDE and H.b[p] >= 0:
            self.b_occ[H.b[p]] -= 1
        H.mode[p] = M_ESCAPED
        H.escaped_tick[p] = self.tick
        H.b[p] = -1
        H.veh[p] = -1
        H.moving[p] = False
        self.actions.tow[p] = -1
        self.social.member_died(p)
        self.counters["escaped"] += 1
        self.log.ev("escaped", a=p, exit=name, infected=bool(H.infected[p]) or None, x=round(float(H.x[p])), y=round(float(H.y[p])))

    def kill(self, p: int, cause: int, by_zombie: int = -1) -> None:
        H = self.H
        if not H.alive[p] or H.mode[p] == M_ESCAPED:
            return
        H.alive[p] = False
        H.death[p] = cause
        H.death_tick[p] = self.tick
        b = int(H.b[p])
        if H.mode[p] == M_INSIDE and b >= 0:
            self.b_occ[b] -= 1
        v = int(H.veh[p])
        if v >= 0:
            occ = self.V.occ.get(v)
            if occ is not None and p in occ:
                occ.remove(p)
                if not occ:
                    self.V.occ.pop(v, None)
                    if self.V.state[v] in (V_MOVING, V_STUCK, V_OFFROAD):
                        self.V.state[v] = V_ABANDONED
                        self.V.speed[v] = 0.0
                        self.traffic.active.discard(v)
            H.veh[p] = -1
        H.mode[p] = M_DEAD
        H.moving[p] = False
        self.actions.tow[p] = -1
        griefs = self._griefs(p) if self.news.on else None
        self.social.member_died(p)
        self.intents.on_death(p)
        self.mood.on_death(p)
        if griefs is not None:
            self.news.died(p, griefs)
        who = {}
        if by_zombie >= 0:
            who = {"z": int(by_zombie), "zp": int(self.Z.person[by_zombie])}
            if self.Z.horde[by_zombie] >= 0:
                who["h"] = int(self.Z.horde[by_zombie])
        self.log.ev("death", a=p, cause=D_NAMES[cause], bld=b if b >= 0 else None,
                    x=round(float(H.x[p])), y=round(float(H.y[p])), place=self.world.describe_place(float(H.x[p]), float(H.y[p])),
                    **who)
        if cause != D_TURNED and (H.infected[p] or (cause == D_KILLED and self.rng.random() < self.cfg.infection.reanimate_prob)):
            lo, hi = self.cfg.infection.reanimate_delay_min
            t = self.tick + max(1, int(self.rng.uniform(lo, hi) / self.dt_min))
            self.reanimate.append((t, p, float(H.x[p]), float(H.y[p]), b, int(H.floor[p])))

    def _griefs(self, p: int) -> list:
        """Who will grieve p, and as what (news.py): family, bonds, partner."""
        H = self.H
        out = [(int(m), "family") for m in H.hh_members[H.hh[p]] if m != p and H.alive[m] and H.aware[m]] \
            if self.mood.on else []
        out += [(int(q), "bond") for q in sorted(self.social.bonds.get(p, ())) if H.alive[q]]   # sorted: the log's order
        if self.mood.on:
            q = int(self.mood.partner[p])
            if q >= 0 and H.alive[q]:
                out.append((q, "partner"))
        return out

    def bite(self, p: int, z: int, scratch: bool = False) -> None:
        H = self.H
        cfg = self.cfg.infection
        if H.infected[p]:
            return
        if scratch:
            # nails, not teeth: a shallower wound, dirtier, and it only sometimes carries it. They know
            # they were scratched; they don't know what that means yet.
            H.scratched_tick[p] = self.tick
            k = self.wounds.hurt(p, float(self.rng.uniform(0.4, 1.2)), part=int(self.rng.choice(6, p=(0.08, 0.22, 0.3, 0.3, 0.05, 0.05))),
                                 dirty=float(cfg.get("scratch_dirty", 0.4)))
            self.counters["scratches"] = self.counters.get("scratches", 0) + 1
            carries = self.rng.random() < float(cfg.get("scratch_infect_prob", 0.5))
            # who knows better: a nurse or a doctor, or anyone who has watched a scratch turn someone
            wise = bool(cfg.get("scratch_wise", False)) and (float(H.medical[p]) >= float(cfg.get("scratch_wise_medical", 7))
                                                             or p in getattr(self, "seen_scratch_turn", ()))
            self.log.ev("scratched", a=p, z=int(z), bld=int(H.b[p]) if H.b[p] >= 0 else None, part=PARTS[k],
                        x=round(float(H.x[p])), y=round(float(H.y[p])),
                        zp=int(self.Z.person[z]) if z >= 0 and self.Z.person[z] >= 0 else None, wise=wise or None)
            H.fear[p] = min(10.0, float(H.fear[p]) + 3)
            H.aware[p] = True
            H.decide_now[p] = True
            if not carries:
                return
            self._infect(p, z, cfg, knows=wise, how="scratch")
            return
        if self.rng.random() >= float(cfg.get("bite_infect_prob", 1.0)):
            # torn skin and blood, but this one doesn't carry it: they won't know that for hours
            self.wounds.hurt(p, 1.5, part=self._bite_part(), dirty=float(cfg.get("bite_dirty", 0.2)))
            H.fear[p] = min(10.0, float(H.fear[p]) + 4)
            H.aware[p] = True
            H.decide_now[p] = True
            self.counters["clean_bites"] = self.counters.get("clean_bites", 0) + 1
            self.log.ev("bite_clean", a=p, z=int(z), bld=int(H.b[p]) if H.b[p] >= 0 else None,
                        zp=int(self.Z.person[z]) if z >= 0 and self.Z.person[z] >= 0 else None)
            return
        self.wounds.hurt(p, 1.5, part=self._bite_part(), dirty=float(cfg.get("bite_dirty", 0.2)))
        self._infect(p, z, cfg, knows=not H.asleep[p], how="bite")

    def _bite_part(self) -> int:
        """Where the teeth go: a forearm held up, the neck and shoulder, a calf."""
        return int(self.rng.choice(6, p=(0.12, 0.3, 0.2, 0.2, 0.09, 0.09)))

    def _infect(self, p: int, z: int, cfg, knows: bool, how: str) -> None:
        H = self.H
        H.infected[p] = True
        H.bitten_tick[p] = self.tick
        m = float(np.clip(self.rng.lognormal(math.log(cfg.timer_median_min), cfg.timer_sigma), cfg.timer_min_min, cfg.timer_max_min))
        H.turn_tick[p] = self.tick + max(1, int(round(m / self.dt_min)))
        # a bite they know what it means; a scratch they tell themselves is only a scratch
        H.knows_bitten[p] = bool(knows)
        H.aware[p] = True
        H.fear[p] = min(10.0, float(H.fear[p]) + 4)
        H.decide_now[p] = True
        if how == "scratch":
            self.counters["scratch_infections"] = self.counters.get("scratch_infections", 0) + 1
            return
        self.counters["bites"] += 1
        h = int(self.Z.horde[z]) if z >= 0 else -1
        zp = int(self.Z.person[z]) if z >= 0 else -1
        self.log.ev("bitten", a=p, z=int(z), bld=int(H.b[p]) if H.b[p] >= 0 else None, timer_min=round(m),
                    x=round(float(H.x[p])), y=round(float(H.y[p])), h=h if h >= 0 else None, zp=zp if zp >= 0 else None,
                    room=self.interiors.room_of(p) if self.interiors.on else None)
        if self.know.on:
            self.know.on_bitten(p)

    def near_miss(self, i: int, n: int) -> None:
        self.H.near_miss[i] += 1
        self.counters["near_misses"] += 1
        if self.H.aware[i] and n >= 3:
            self.log.ev("near_miss", a=i, n=int(n))

    def survived_threat(self, i: int, k: int) -> None:
        H = self.H
        H.threats_survived[i] += 1
        H.fear[i] = min(10.0, float(H.fear[i]) + 1.0)
        H.aware[i] = True
        if self.know.on:
            self.know.survived(i)

    def on_breach(self, b: int) -> None:
        self.b_breached[b] = True
        self.b_open[b] = True
        self.counters["breaches"] += 1
        wb = self.world.b
        wb["dogs"][b] = 0          # whatever dog was barking in there is gone
        r, loud = self.cfg.sound.breach
        self.sound.emit(wb["x"][b], wb["y"][b], r, loud, self.SND["breach"], b)
        ppl = self.people_in(b)
        cause = {}
        h = self.hordes.at_building(b)
        if h >= 0:
            cause["h"] = h
        Z = self.Z
        at = np.flatnonzero(Z.alive[:Z.n] & (Z.tb[:Z.n] == b) & (Z.state[:Z.n] == Z_PRESS))
        if len(at):
            why = self.hordes.drawn_by(at, self.tick - self.ticks_per_day)
            if why:
                cause["drawn"] = why
        self.log.ev("breach", bld=b, pressure=int(self.b_pressure[b]), occupants=ppl[:20], n_inside=len(ppl),
                    name=self.world.building_label(b), **cause)
        for p in ppl:
            self.H.decide_now[p] = True
            self.H.fear[p] = min(10.0, float(self.H.fear[p]) + 4)
        self.mood.on_breach(ppl)
        self._hold_door(b, ppl)

    def _car_shelter(self) -> None:
        """Outside at night with no door that will open: spend it locked in a car on the road."""
        H = self.H
        V = self.V
        out = np.flatnonzero(H.alive & H.aware & (H.mode == M_WALK) & ~H.moving & ~H.dependent & (self.actions.tow < 0)
                             & (self.threat < 1.0))
        if len(out) == 0:
            return
        nv = V.n
        taken = np.zeros(nv, bool)
        if V.occ:
            taken[np.fromiter(V.occ.keys(), np.int64)] = True
        free = np.flatnonzero((V.state[:nv] == V_ABANDONED) & ~taken)
        if len(free) == 0:
            return
        tree = cKDTree(np.column_stack([V.x[free], V.y[free]]))
        refused = getattr(self, "_refused", {})
        for p in out.tolist():
            if self.nearest_shelter(p, radius=400.0) >= 0 and len(refused.get(p, ())) < 3:
                continue
            d, k = tree.query((float(H.x[p]), float(H.y[p])))
            if d > 250:
                continue
            v = int(free[k])
            if v in V.occ:
                continue
            followers = [int(f) for f in np.flatnonzero(self.actions.tow == p)]
            V.occ[v] = [p] + followers
            for q in [p] + followers:
                self.actions.tow[q] = -1
                H.veh[q] = v
                H.mode[q] = M_VEHICLE
                H.moving[q] = False
                H.x[q], H.y[q] = V.x[v], V.y[v]
            H.action[p] = A_WAIT_CAR
            H.decide_now[p] = False
            H.next_decide[p] = self.tick + 72
            self.log.ev("car_shelter", a=p, v=v, people=followers or None, fuel=round(float(V.fuel[v])),
                        place=self.world.describe_place(float(V.x[v]), float(V.y[v])))

    def _line_open_news(self) -> None:
        """Once the cordon is gone, word gets around (radio first, then people talking) that you can walk out."""
        H = self.H
        if self.traffic.cordon or self.cordon_end_tick < 0 or self.tick < self.cordon_end_tick:
            return
        cand = H.alive & H.aware & ~self.line_open_heard & (H.mode != M_ESCAPED)
        r = self.rng.random(H.n)
        new = cand & (((H.radio > 0) & (r < 0.5)) | (r < 0.05))
        # people pass it on to the ones they shelter with
        told = np.zeros(self.world.n_b, bool)
        src = H.alive & self.line_open_heard & (H.mode == M_INSIDE) & (H.b >= 0)
        told[H.b[src]] = True
        new |= cand & (H.mode == M_INSIDE) & (H.b >= 0) & told[np.maximum(H.b, 0)] & (r < 0.5)
        n = int(new.sum())
        if n:
            self.line_open_heard |= new
            self.log.ev("news", what="line_open", n=n, people=[int(q) for q in np.flatnonzero(new)[:10]])

    def _radio_batteries(self) -> None:
        """Once the power is gone, handheld and CB radios last as long as their batteries."""
        H = self.H
        if self.util.all_on() and not hasattr(self, "radio_batt"):
            return
        own = np.flatnonzero(H.alive & (H.radio > 0))
        if not hasattr(self, "radio_batt"):
            self.radio_batt = np.zeros(H.n, np.float32)
            self.radio_batt[own] = self.rng.uniform(2, 12, len(own)).astype(np.float32)
        inside = own[(H.mode[own] == M_INSIDE) & (H.b[own] >= 0)]
        charged = inside[self.b_gen_on[H.b[inside]] | self.util.b_power[H.b[inside]]]
        self.radio_batt[own] -= 1.0
        self.radio_batt[charged] = np.maximum(self.radio_batt[charged], 3.0)
        dead = own[self.radio_batt[own] <= 0]
        for p in dead:
            p = int(p)
            if H.radio[p] >= 2:
                self.log.ev("radio_dead", a=p)
            H.radio[p] = 0

    def _hold_door(self, b: int, ppl: list) -> None:
        """Someone puts their back to the broken door so the others can get out the other way."""
        H = self.H
        if len(ppl) < 3:
            return
        cand = [p for p in ppl if not H.dependent[p] and H.age[p] >= 14 and not H.asleep[p] and H.mobile[p]
                and float(H.nerve[p]) >= 4]
        if not cand:
            return
        best, bs = -1, 0.0
        for p in cand:
            others = [q for q in ppl if q != p]
            s = self.intents.sacrifice(p, others[:20]) + 0.3 * float(H.nerve[p]) + (1.5 if H.infected[p] and H.knows_bitten[p] else 0.0)
            if s > bs:
                best, bs = p, s
        p = (bs - 7.5) / 5.0
        if not (H.infected[best] and H.knows_bitten[best]):
            # the bitten have nothing to lose; for anyone else it is a rare thing, and rarer once the
            # first days are over and everyone has seen how it ends
            hd = self.cfg.get("hold_door", {})
            days = self.tick / self.ticks_per_day
            p *= float(hd.get("unbitten", 1.0)) * max(float(hd.get("floor", 1.0)), math.exp(-days / float(hd.get("fade_days", 1e9))))
        if bs < 8.0 or self.rng.random() > p:
            return
        others = [q for q in ppl if q != best]
        hold = 4 + int(float(H.fitness[best]) / 2 + float(H.melee[best]) / 3)          # 20 minutes to an hour
        self.b_hold_until[b] = self.tick + hold
        self.door_holders[b] = (best, self.tick, others)
        H.action[best] = A_FIGHT
        self.log.ev("held_door", a=best, bld=b, people=others[:20], n=len(others), minutes=hold * self.dt_min,
                    bitten=bool(H.infected[best] and H.knows_bitten[best]) or None)
        for q in others:
            self.social.adjust(q, best, 2.5, "held the door")
            H.decide_now[q] = True

    def _doors(self) -> None:
        """Doors held: when time is up, the one holding it pays for it, or doesn't."""
        H = self.H
        for b, (p, t0, others) in list(self.door_holders.items()):
            if self.tick < self.b_hold_until[b]:
                if not H.alive[p] or H.b[p] != b:
                    self.b_hold_until[b] = self.tick
                else:
                    continue
            del self.door_holders[b]
            got_out = [q for q in others if H.alive[q] and H.b[q] != b]
            if not H.alive[p]:
                outcome = "died"
            else:
                r = self.rng.random()
                z = self.pressing_at(b)
                if not len(z):
                    z = self.zombies_in(b)
                zz = int(z[0]) if len(z) else -1
                if r < 0.5:
                    self.kill(p, D_KILLED, by_zombie=zz)
                    outcome = "died"
                elif r < 0.75 and not H.infected[p]:
                    self.bite(p, zz)
                    outcome = "bitten"
                else:
                    outcome = "lived"
            self.log.ev("held_door_end", a=p, bld=b, outcome=outcome, got_out=got_out[:20], n_out=len(got_out))
            for q in got_out:
                self.intents.owe(q, p, "held the door")

    def on_zombies_drowned(self, ids) -> None:
        self.drowned_this_tick.append(np.asarray(ids))

    def on_zombies_destroyed(self, i: int, dead) -> None:
        self.log.ev("kill", a=i, n=int(len(dead)), bld=int(self.H.b[i]) if self.H.b[i] >= 0 else None)

    # ================================================================ 5. outcomes
    def _watching_turn(self, p: int, b: int, fl: int, x: float, y: float) -> int:
        """Someone who knows p was bitten (they saw it, or p told them) and knows what a bite does,
        awake and able, right there as p dies: they may be ready to put it down as it rises
        (watch_turn). Family find it harder. Returns who did it, or -1."""
        wc = self.cfg.get("watch_turn", {})
        if not wc.get("enabled", False) or not self.know.on:
            return -1
        H = self.H
        if not (self.bite_seen[p] or self.actions.confessed[p]):
            return -1
        if b >= 0:
            cand = [int(q) for q in self.people_in(b) if q != p and int(H.floor[q]) == fl]
        else:
            d = np.hypot(H.x - x, H.y - y)
            cand = [int(q) for q in np.flatnonzero(H.alive & (H.mode != M_ESCAPED) & (d < float(wc.get("out_m", 20.0)))) if q != p]
        lv = self.know.level
        ready = [q for q in cand if H.alive[q] and not H.asleep[q] and not H.dependent[q] and H.mobile[q]
                 and H.age[q] >= 13 and not H.infected[q] and lv[q] >= 2 and H.mode[q] != M_VEHICLE]
        if not ready:
            return -1
        rules = [q for q in ready if lv[q] >= 3]
        pr = float(wc.get("p_rules", 0.75)) if rules else float(wc.get("p_danger", 0.4))
        if all(H.hh[q] == H.hh[p] and H.hh[p] >= 0 for q in ready):
            pr *= float(wc.get("kin_mult", 0.6))
        if self.rng.random() >= pr:
            return -1
        pool = rules or ready
        return max(pool, key=lambda q: float(H.nerve[q]) + float(H.melee[q]))

    def _turning(self) -> None:
        H = self.H
        due = np.flatnonzero(H.alive & H.infected & (H.mode != M_ESCAPED) & (H.turn_tick <= self.tick))
        for p in due:
            p = int(p)
            x, y, b, fl = float(H.x[p]), float(H.y[p]), int(H.b[p]), int(H.floor[p])
            v = int(H.veh[p])
            iso = bool(self.actions.isolated[p])
            was_inside = H.mode[p] == M_INSIDE
            room = self.interiors.room_of(p) if self.interiors.on else None
            watcher = -1 if iso else self._watching_turn(p, b if was_inside else -1, fl, x, y)
            self.kill(p, D_TURNED)
            self.counters["turned"] += 1
            z = self.Z.spawn(x, y, b if (b >= 0 and was_inside) else -1, fl, p, self.tick)
            self.specials.on_rise(z, p)
            if iso:
                self.Z.state[z] = Z_CONTAINED
            self.log.ev("turned", a=p, z=z, bld=b if b >= 0 else None, contained=iso or None,
                        x=round(x), y=round(y), bitten_at=int(H.bitten_tick[p]), room=room,
                        put_down_by=watcher if watcher >= 0 else None,
                        scratch=bool(H.scratched_tick[p] == H.bitten_tick[p]) or None)
            if H.scratched_tick[p] == H.bitten_tick[p] and b >= 0 and self.cfg.infection.get("scratch_wise", False):
                if not hasattr(self, "seen_scratch_turn"):
                    self.seen_scratch_turn = set()
                self.seen_scratch_turn.update(int(q) for q in self.people_in(b))   # they won't call one "only a scratch" again
            if watcher >= 0:
                # they knew it was coming, and were ready: it goes down as it gets up
                combat.put_down(self, [z], {}, [], b if was_inside else -1)
                H.kills[watcher] += 1
                H.recent_kills[watcher] += 1
                self.counters["put_down_turning"] = self.counters.get("put_down_turning", 0) + 1
                self.log.ev("put_down_turning", a=watcher, b=p, bld=b if (b >= 0 and was_inside) else None,
                            x=round(x), y=round(y))
            if self.refuge.on and b >= 0 and was_inside:
                self.refuge.on_turned(p, b)
            # whoever is there watches it happen
            if b >= 0 and was_inside:
                wit = [q for q in self.people_in(b) if not H.asleep[q]]
            else:
                d = np.hypot(H.x - x, H.y - y)
                wit = [int(q) for q in np.flatnonzero(H.alive & (H.mode != M_ESCAPED) & (d < 60) & ~H.asleep)]
            for q in wit:
                self.saw_turn[q] = True
                self._make_aware(int(q), "saw")
                if self.know.on:
                    self.know.saw_turn(int(q))
            if v >= 0:
                # turned in a car: the others are in there with it
                for q in list(self.V.occ.get(v, [])):
                    combat.resolve(self, q, np.array([z]), indoors=True)
                    if H.alive[q] and H.veh[q] == v:
                        self.traffic.leave_vehicle(q, v)
                        H.decide_now[q] = True
        if self.reanimate:
            keep = []
            for item in self.reanimate:
                t, p, x, y, b, fl = item
                if t <= self.tick:
                    z = self.Z.spawn(x, y, b, fl, p, self.tick)
                    self.specials.on_rise(z, p, mauled=H.death[p] == D_KILLED)
                    self.log.ev("rose", a=p, z=z, bld=b if b >= 0 else None, x=round(x), y=round(y))
                else:
                    keep.append(item)
            self.reanimate = keep

    def _needs(self) -> None:
        H = self.H
        wb = self.world.b
        dd = self.dt_min / 1440.0
        live = H.alive & (H.mode != M_ESCAPED)
        H.hunger[live] += dd
        H.thirst[live] += dd
        mod = self.minute_of_day
        if int(mod) % 360 < self.dt_min:          # four meal times a day
            self._eat_drink(live)
        if abs(mod - 6 * 60) < self.dt_min / 2:   # 06:00 daily bookkeeping
            self._daily()
        # deaths from thirst and hunger
        cfg = self.cfg.humans
        for p in np.flatnonzero(live & (H.thirst > cfg.thirst_death_days)):
            self.kill(int(p), D_THIRST)
        for p in np.flatnonzero(live & (H.hunger > cfg.hunger_death_days)):
            self.kill(int(p), D_STARVED)

    def _share(self, live, have, need_mask, meal: float, by_building: bool = False) -> None:
        """People in the same building and the same group (or household) share what they carry
        (by_building: everyone in the building, whatever group they are in)."""
        H = self.H
        inside = live & (H.mode == M_INSIDE) & (H.b >= 0)
        need = np.flatnonzero(inside & need_mask & (have < meal))
        if len(need) == 0:
            return
        give = inside & (have > 2 * meal)
        if have is H.food and self.scarcity.on:
            give &= ~self.scarcity.hoarding()          # a hoarder keeps it
        hold = np.flatnonzero(give)
        if len(hold) == 0:
            return
        nb = np.int64(self.world.n_b)
        if by_building:
            key = H.b.astype(np.int64)
        else:
            key = np.where(H.group >= 0, H.group.astype(np.int64), np.int64(H.n) + H.hh.astype(np.int64)) * nb + H.b
        kn, kh = key[need], key[hold]
        common = np.intersect1d(kn, kh)
        if len(common) == 0:
            return
        need = need[np.isin(kn, common)]
        hold = hold[np.isin(kh, common)]
        kn, kh = key[need], key[hold]
        spare = (have[hold] - meal).astype(np.float64)
        u, inv_h = np.unique(kh, return_inverse=True)
        pool = np.bincount(inv_h, weights=spare)
        inv_n = np.searchsorted(u, kn)
        want = np.bincount(inv_n, minlength=len(u)) * float(meal)
        frac = np.minimum(1.0, pool / np.maximum(want, 1e-9))        # share of each need that can be met
        give = frac[inv_n] * meal
        have[need] += give.astype(have.dtype)
        taken = np.minimum(pool, want)                                 # taken from holders pro rata
        have[hold] -= (spare * (taken / np.maximum(pool, 1e-9))[inv_h]).astype(have.dtype)

    def _eat_drink(self, live) -> None:
        H = self.H
        wb = self.world.b
        meal = 0.25
        self.supplies.stop_in()
        self._share(live, H.water, H.thirst > 0.25, meal)
        self._share(live, H.food, H.hunger > 0.25, meal)
        # nobody eats in front of a hungry child: anyone in the building with plenty gives them some
        young = H.age < 13
        self._share(live, H.water, (H.thirst > 0.25) & young, meal, by_building=True)
        self._share(live, H.food, (H.hunger > 0.25) & young, meal, by_building=True)
        # eat: carried food first, then the building's stores (shared)
        hungry = live & (H.hunger > 0)
        own = hungry & (H.food >= meal)
        H.food[own] -= meal
        H.hunger[own] = np.maximum(0, H.hunger[own] - meal)
        rest = hungry & ~own & (H.mode == M_INSIDE) & (H.b >= 0)
        if rest.any():
            ids = np.flatnonzero(rest)
            b = H.b[ids]
            if self.scarcity.on:
                # a rationed group takes less from its stores
                share = self.scarcity.meal_share(ids, b).astype(np.float64)
                demand = np.bincount(b, weights=share, minlength=self.world.n_b) * meal
            else:
                share = 1.0
                demand = np.bincount(b, minlength=self.world.n_b) * meal
            have = wb["food"].astype(np.float64)
            frac = np.where(demand > 0, np.minimum(1.0, have / np.maximum(demand, 1e-9)), 0.0)
            got = frac[b] * meal * share
            H.hunger[ids] = np.maximum(0, H.hunger[ids] - got).astype(np.float32)
            wb["food"] -= (demand * frac).astype(np.float32)
        # drink
        thirsty = live & (H.thirst > 0)
        inside = thirsty & (H.mode == M_INSIDE) & (H.b >= 0)
        if inside.any():
            ids = np.flatnonzero(inside)
            b = H.b[ids]
            src = np.array([self.has_water(int(x)) for x in np.unique(b)])
            ub = np.unique(b)
            tap = np.zeros(self.world.n_b, bool)
            tap[ub[src]] = True
            ok = tap[b]
            H.thirst[ids[ok]] = 0.0
            # households fill the bath while the taps still run
            need = ids[~ok]
            if len(need):
                b2 = H.b[need]
                demand = np.bincount(b2, minlength=self.world.n_b) * meal
                frac = np.where(demand > 0, np.minimum(1.0, wb["water"] / np.maximum(demand, 1e-9)), 0.0)
                H.thirst[need] = np.maximum(0, H.thirst[need] - frac[b2] * meal * 4).astype(np.float32)
                wb["water"] -= (demand * frac).astype(np.float32)
        carried = thirsty & (H.water >= meal) & (H.thirst > 0)
        H.water[carried] -= meal
        H.thirst[carried] = 0.0
        # stock up water before the taps fail
        if self.util.water_on:
            pre = live & H.aware & (H.mode == M_INSIDE) & (H.b >= 0) & (H.action == A_STAY)
            bs = np.unique(H.b[pre])
            bs = bs[~self.b_filled[bs] & np.isin(wb["type"][bs], (B_HOUSE, B_APARTMENT, B_FARMHOUSE, B_CABIN))]
            if len(bs):
                fill = bs[self.rng.random(len(bs)) < 0.35]
                wb["water"][fill] += 14.0
                self.b_filled[fill] = True

    def _daily(self) -> None:
        H = self.H
        wb = self.world.b
        rng = self.rng
        live = np.flatnonzero(H.alive & (H.mode != M_ESCAPED))
        self.noises = [n for n in self.noises if n[0] > self.tick - 2 * self.ticks_per_day]
        zombies.decay(self)
        self.recovery.daily()
        self.supplies.daily()
        self._radio_batteries()
        self._line_open_news()
        # chronic illness
        chron = live[H.chronic[live]]
        for p in chron:
            p = int(p)
            if H.chronic_days[p] >= 1:
                H.chronic_days[p] -= 1
            else:
                b = int(H.b[p])
                if b >= 0 and wb["chronic"][b] >= 1:
                    wb["chronic"][b] -= 1
                elif rng.random() < 0.06:
                    self.kill(p, D_ILLNESS)
        # wounds, part by part (body.Wounds): dressed by a medic if there is one, then a day of healing or of going bad
        hurt = live[(H.injury[live] > 0) | (H.pstage[live] > 0).any(axis=1) | H.wound_inf[live]]
        for p in hurt:
            p = int(p)
            if not H.alive[p]:
                continue
            b = int(H.b[p])
            if b >= 0:
                medics = [q for q in self.people_in(b) if q != p and H.medical[q] >= 6 and H.aware[q]]
                if medics:
                    self._treat(max(medics, key=lambda q: float(H.medical[q])), p)
                    if not H.alive[p]:
                        continue
            if self.wounds.daily(p) and H.alive[p] and not H.infected[p]:
                self.kill(p, D_WOUND)            # (the bitten turn before a wound can kill them)
        # a scratch that never turned: they wait it out, and then they know
        sc = live[(H.scratched_tick[live] >= 0) & ~H.infected[live]
                  & (self.tick - H.scratched_tick[live] > int(self.cfg.infection.timer_max_min / self.dt_min) + 12)]
        for p in sc.tolist():
            self.log.ev("scratch_clean", a=p, days=round((self.tick - int(H.scratched_tick[p])) / self.ticks_per_day, 1))
            H.scratched_tick[p] = -1
        # something to fight with: whoever is still empty-handed takes a knife from the kitchen, a bat from the garage
        bare = live[H.aware[live] & (H.mode[live] == M_INSIDE) & (H.melee_w[live] == 0) & (H.age[live] >= 12) & ~H.dependent[live]]
        if len(bare):
            bt = wb["type"][np.maximum(H.b[bare], 0)]
            homey = np.isin(bt, (B_HOUSE, B_APARTMENT, B_FARMHOUSE, B_CABIN, B_STORE, B_GAS, B_RESTAURANT, B_FIRE, B_SHERIFF))
            got = bare[homey & (rng.random(len(bare)) < 0.35)]
            H.melee_w[got] = np.where(rng.random(len(got)) < 0.6, 1, np.where(rng.random(len(got)) < 0.5, 2, 3)).astype(np.int8)
        # hens lay for people who tend them
        hen_b = np.flatnonzero((wb["hens"] > 0) & (self.b_occ > 0))
        wb["food"][hen_b] += wb["hens"][hen_b] / 45.0
        # people learn what draws the dead, by living through it
        exp = live[(self.threats_today[live] > 0) & ~H.knows_sound_rule[live]]
        if len(exp):
            p_learn = 0.06 * (H.survival[exp] + H.nerve[exp]) / 10 * np.maximum(0.2, 1.0 - H.recent_kills[exp] / 40)
            learned = exp[rng.random(len(exp)) < p_learn]
            H.knows_sound_rule[learned] = True
            for p in learned[:200]:
                self.log.ev("learn_rule", a=int(p), via="experience")
        # stats drift: repeated success raises nerve; fear takes it back down a little
        surv = live[(self.threats_today[live] > 0) & H.aware[live]]
        # (a few points over a hundred days, slower the higher it already is: 3 -> 5 by day 48, ~7 by day 100)
        gain = 0.03 * np.minimum(2.0, self.threats_today[surv]) * (1.0 - H.nerve[surv] / 12.0)
        H.nerve[surv] = np.minimum(10.0, H.nerve[surv] + gain)
        trauma = live[(H.fear[live] > 8)]
        H.nerve[trauma] = np.maximum(0.5, H.nerve[trauma] - 0.03)
        H.recent_kills *= 0.6
        self.threats_today[:] = 0
        # radio pairs: family members apart who can both talk
        self._radio_pairs()
        self.help_calls = [c for c in self.help_calls if self.tick - c["tick"] < self.ticks_per_day]
        self.social.daily()
        self.mood.daily()

    def _radio_pairs(self) -> None:
        H = self.H
        wb = self.world.b

        cand = np.flatnonzero(H.alive & (H.mode != M_ESCAPED) & H.aware & ((H.radio >= 2) | ((H.b >= 0) & (wb["radio"][np.maximum(H.b, 0)] >= 2))))
        by_hh: dict[int, list] = {}
        for p in cand:
            by_hh.setdefault(int(H.hh[p]), []).append(int(p))
        for hh, ppl in by_hh.items():
            if len(ppl) < 2:
                continue
            for a in ppl:
                for b in ppl:
                    if a < b and H.b[a] != H.b[b] and (a, b) not in self.social.radio_pairs:
                        self.social.radio_pairs.add((a, b))
                        self.log.ev("radio_pair", a=a, b=b)

    def _social(self) -> None:
        if self.tick % 12 == 0:
            self.social.gossip()
        if self.tick % 6 == 3:
            self.social.raid_watch()
        if self.tick % 6 == 1:
            self._strays()
        if self.tick % 12 == 2:
            self._guardians()
        if self.tick % 12 == 7 and self.is_night:
            self._car_shelter()
        if self.tick % 12 == 4:
            self.mood.hourly()
        if self.tick % 6 == 3:
            self.mood.together()
        if self.tick % 36 == 20:
            self.mood.talk()
        if self.door_holders:
            self._doors()
        rs = getattr(self, "restore", None)       # a checkpoint from before it existed has none
        if rs is not None and rs.on and self.tick % 12 == 5:
            rs.hourly()
        self.intents.step()
        self.scout.step()
        self.news.step()
        if abs(self.minute_of_day - 20 * 60) < self.dt_min / 2:
            self.social.radio_hour()
        # calls for help when the dead are closing in
        if self.tick % 12 == 6:
            H = self.H
            wb = self.world.b
            for g in list(self.social.groups.values()):
                L = g.leader
                if not H.alive[L] or H.b[L] < 0:
                    continue
                b = int(H.b[L])
                has_radio = H.radio[L] >= 2 or wb["radio"][b] >= 1
                if not has_radio:
                    continue
                c = self.sound.cells(wb["x"][b], wb["y"][b])
                last = getattr(self, "_last_call", {}).get(b, -10**9)
                if self.z_far[c] > 250 and self.tick - last > 3 * self.ticks_per_day:
                    self._last_call = getattr(self, "_last_call", {})
                    self._last_call[b] = self.tick
                    caller = L
                    # the youngest with a radio makes the call
                    self.help_calls.append({"tick": self.tick, "caller": caller, "b": b})
                    self._unanswered = getattr(self, "_unanswered", {})
                    n = self._unanswered[b] = self._unanswered.get(b, 0) + 1    # reset when someone comes
                    self.log.ev("radio_help", a=caller, bld=b, zombies_near=int(self.z_far[c]), again=n if n > 1 else None)
                    for p in np.flatnonzero(H.alive & H.aware & (H.radio >= 2)):
                        if p != caller and H.group[p] != g.gid:
                            H.decide_now[p] = True

    def _rescuers(self) -> None:
        """Someone who answered a call drives at a horde with the horn down and leads it away."""
        H = self.H
        V = self.V
        wb = self.world.b
        res = np.flatnonzero(H.alive & (H.action == A_RESCUE) & (H.mode == M_VEHICLE))
        for i in res:
            i = int(i)
            v = int(H.veh[i])
            tb = int(H.target_b[i])
            if v < 0 or tb < 0 or V.horn[v]:
                continue
            d = math.hypot(float(wb["x"][tb] - V.x[v]), float(wb["y"][tb] - V.y[v]))
            c = self.sound.cells(V.x[v], V.y[v])
            if d < 3500 and self.z_far[c] > 30:
                # pick the far end of the county away from the target
                w = self.world
                major = [k for k, e in enumerate(w.exits) if not e.get("minor")]
                ex = max(major, key=lambda k: math.hypot(w.node_x[w.exits[k]["node"]] - wb["x"][tb], w.node_y[w.exits[k]["node"]] - wb["y"][tb]))
                V.horn[v] = True
                V.dest_exit[v] = ex
                V.dest_b[v] = -1
                self.traffic.reroute(v)
                self.decoys = getattr(self, "decoys", set())
                self.decoys.add(v)
                self.log.ev("decoy", a=i, v=v, bld=tb, exit=w.exits[ex]["name"], note="leans on the horn and leads them away")
        # decoys crawl at walking pace so the dead keep up
        for v in list(getattr(self, "decoys", set())):
            if V.state[v] not in (V_MOVING,) or V.fuel[v] <= 0:
                V.horn[v] = False
                self.decoys.discard(v)
                continue
            V.speed[v] = min(float(V.speed[v]), 1.5)

    # ================================================================ records
    def census(self):
        H = self.H
        return dict(infected=int((H.alive & H.infected & (H.mode != M_ESCAPED)).sum()),
                    dead=int((H.mode == M_DEAD).sum()), **self.evacuation.counts())

    def _record_day(self) -> None:
        H = self.H
        rec = {"day": self.day, "tick": self.tick, "living": self.living_count(),
               **self.census(), "zombies": self.Z.count_alive(),
               "groups": len(self.social.groups), "enclaves": sum(1 for g in self.social.groups.values() if g.kind == "enclave"),
               "aware": int((H.alive & H.aware & (H.mode != M_ESCAPED)).sum())}
        self.curve.append(rec)
        self.log.ev("day", **rec)
        if self.know.on:
            self.know.daily()
        self._check_ending(rec)

    def _check_ending(self, rec: dict) -> None:
        """Once a day: has either side run out? (Nobody infected left to turn, either.)"""
        if self.ended or self.evacuation.queue or rec["infected"] > 0 or self.day < 1 or not self.cfg.run.get("outbreak", True):
            return
        if rec["living"] == 0:
            self.ended = {"outcome": "wiped_out", "day": self.day}
        elif rec["zombies"] == 0:
            self.ended = {"outcome": "zombies_gone", "day": self.day}
        if self.ended:
            self.log.ev("outcome", **self.ended, living=rec["living"], escaped=rec["escaped"])

    def _progress(self, t0: float) -> None:
        H = self.H
        el = time.time() - t0
        enc = sum(1 for g in self.social.groups.values() if g.kind == "enclave")
        print(f"  {self.clock_str()}  uninfected {self.living_count():>6,}  infected {int((H.alive & H.infected & (H.mode != M_ESCAPED)).sum()):>5,}  "
              f"zombies {self.Z.count_alive():>6,}  aware {int((H.alive & H.aware & (H.mode != M_ESCAPED)).sum()):>6,}  "
              f"outside {int((H.mode == M_ESCAPED).sum()):>5,}  cars {len(self.traffic.active):>5,}  "
              f"enclaves {enc:>2}  [{el:6.0f}s]", flush=True)

    def finish(self, elapsed: float) -> dict:
        self.snap.close()                   # the last frames
        util = self.util.summary()          # closes the outages still open, before power.json
        if self.out_dir:
            (self.out_dir / "power.json").write_text(json.dumps(self.util.power_json(), separators=(",", ":")),
                                                     encoding="utf-8")
        m = self._meta(util)
        summary = {"county": m.pop("county"), "seed": m.pop("seed"), "ticks": self.tick, "elapsed_s": round(elapsed, 1)}
        summary.update(m)
        summary["supplies"] = self.supplies.summary()
        summary["recovery"] = self.recovery.summary()
        summary["events"] = self.log.counts
        summary["outcome"] = (self.ended or {}).get("outcome", "ongoing")
        summary["outcome_day"] = (self.ended or {}).get("day")
        strain = summary.pop("strain")
        alert = summary.pop("alert")
        # keep summary.json's key order as it was
        order = ["county", "seed", "ticks", "elapsed_s", "tick_minutes", "start_hour", "snapshot_every", "ticks_per_day",
                 "frame_format", "sound_kinds", "population", "living", "zombies", *self.census(), "counters", "curve",
                 "patient_zero", "power_fail_day", "water_fail_day", "utilities", "supplies", "recovery"]
        summary = {k: summary[k] for k in order} | {"alert": alert, "events": summary["events"],
                                                    "outcome": summary["outcome"], "outcome_day": summary["outcome_day"],
                                                    "strain": strain}
        if getattr(self, "restore", None) is not None and self.restore.on:
            summary["restore"] = self.restore.summary()      # opt-in only: a baseline summary is unchanged
        if self.out_dir:
            (self.out_dir / "summary.json").write_text(json.dumps(summary, indent=1), encoding="utf-8")
            self._write_lives()
        self.log.close()
        if self.out_dir and self.live_every:
            rec = self._meta(util)
            rec.update({"tick": int(self.tick) - 1, "ticks": int(self.tick), "running": False, "wall": round(time.time(), 1),
                        "elapsed_s": round(elapsed, 1)})
            write_json(self.out_dir / "progress.json", rec, separators=(",", ":"), default=lambda o: o.item() if hasattr(o, "item") else str(o))
        return summary

    def _write_lives(self) -> None:
        H = self.H
        s1 = H.stat_matrix()
        with gzip.open(self.out_dir / "lives.jsonl.gz", "wt", encoding="utf-8") as f:
            for i in range(H.n):
                if not H.aware[i] and H.alive[i] and H.mode[i] != M_ESCAPED:
                    continue
                away = H.mode[i] == M_ESCAPED
                end = H.death_tick[i] if not H.alive[i] else H.escaped_tick[i] if away else self.tick
                rec = {
                    "id": i, "name": H.name(i), "age": int(H.age[i]), "job": J_NAMES[int(H.job[i])],
                    "alive": bool(H.alive[i] and H.mode[i] != M_ESCAPED), "escaped": bool(away),
                    "outside_fate": ("turned outside" if not H.alive[i] else "escaped infected" if H.infected[i]
                                     else "escaped healthy") if away else None,
                    "death": D_NAMES[int(H.death[i])], "end_tick": int(end), "days": round(int(end) / self.ticks_per_day, 2),
                    "stats0": {s: round(float(v), 1) for s, v in zip(STAT_NAMES, H.stats0[i])},
                    "stats1": {s: round(float(v), 1) for s, v in zip(STAT_NAMES, s1[i])},
                    "kills": int(H.kills[i]), "saves": int(H.saves[i]), "near_miss": int(H.near_miss[i]),
                    "against_odds": int(H.against_odds[i]), "decisions": int(H.decisions[i]),
                    "dist_km": round(float(H.dist[i]) / 1000, 1), "max_trust_drop": round(float(H.max_trust_drop[i]), 1),
                    "visited": sorted(B_NAMES[t] for t in H.visited.get(i, ())), "group": int(H.group[i]),
                    "home": int(H.home[i]), "end_x": round(float(H.x[i])), "end_y": round(float(H.y[i])),
                    "knows_sound_rule": bool(H.knows_sound_rule[i]), "infected": bool(H.infected[i]),
                }
                f.write(json.dumps(rec, separators=(",", ":")) + "\n")
