"""Struct-of-arrays container for every living (and dead) person."""
from __future__ import annotations

import numpy as np

STAT_NAMES = ("nerve", "fitness", "firearm", "melee", "medical", "driving", "farming",
              "mechanic", "leadership", "survival")
TRAIT_NAMES = ("compassion", "sociability", "trust_rate", "independence", "violence", "attachment")


class Humans:
    def __init__(self, n: int):
        self.n = n
        i32 = lambda v=0: np.full(n, v, dtype=np.int32)  # noqa: E731
        f32 = lambda v=0.0: np.full(n, v, dtype=np.float32)  # noqa: E731
        i8 = lambda v=0: np.full(n, v, dtype=np.int8)  # noqa: E731
        b_ = lambda v=False: np.full(n, v, dtype=bool)  # noqa: E731

        # identity
        self.first: list[str] = [""] * n
        self.last: list[str] = [""] * n
        self.age = np.zeros(n, dtype=np.int16)
        self.male = b_()
        self.hh = i32(-1)
        self.home = i32(-1)
        self.work = i32(-1)
        self.job = i8()
        self.shift = i8(-1)          # -1 regular day job; 0 day, 1 evening, 2 night shift
        self.dependent = b_()        # young child: always follows a household adult
        self.weight = f32(75.0)      # body weight, kg
        self.strength = f32(5.0)     # 0-10: what they can lift and carry for their size
        self.mobile = b_(True)       # bedridden hospital patients cannot walk
        self.patient = b_()

        # location
        self.x = f32()
        self.y = f32()
        self.b = i32(-1)
        self.floor = i8()
        self.mode = i8()
        self.veh = i32(-1)
        self.rode = i32(-1)          # the vehicle they last got out of (it may still be parked outside)
        self.boat = b_()

        # status
        self.alive = b_(True)
        self.death = i8()
        self.death_tick = i32(-1)
        self.infected = b_()
        self.turn_tick = i32(-1)
        self.bitten_tick = i32(-1)
        self.knows_bitten = b_()
        self.escaped_tick = i32(-1)

        # awareness and mind
        self.aware = b_()
        self.aware_tick = i32(-1)
        self.asleep = b_()
        self.fear = f32()
        self.knows_sound_rule = b_()
        self.heard_evac = b_()

        # current action
        self.action = i8()
        self.action_tick = i32()
        self.target_b = i32(-1)
        self.dest_x = f32()
        self.dest_y = f32()
        self.next_decide = i32(0)
        self.decide_now = b_()
        self.moving = b_()
        self.speed = f32()
        self.stuck_ticks = np.zeros(n, dtype=np.int16)

        # needs
        self.hunger = f32()          # days of food deficit
        self.thirst = f32()
        self.injury = f32()          # 0-10
        self.wound_inf = b_()        # any wound gone bad (see body.Wounds)
        # the body, part by part (body.py: head, torso, arms, legs): how badly each is hurt (a share of
        # what it can take), what the wound has become, and for how many days
        self.part = np.zeros((n, 6), np.float32)
        self.pstage = np.zeros((n, 6), np.int8)
        self.pclock = np.zeros((n, 6), np.float32)
        self.scratched_tick = i32(-1)  # clawed by one of the dead (not bitten): they don't know yet what it means
        self.chronic = b_()
        self.chronic_days = f32()    # personal supply of daily medication

        # inventory
        self.food = f32()
        self.water = f32()
        self.gun = i8()              # 0 none, 1 handgun, 2 rifle (bolt), 3 shotgun, 4 carbine (AR)
        self.melee_w = i8()          # what they'd fight with hand to hand: 0 hands, 1 knife, 2 bat, 3 pipe, 4 axe, 5 machete
        self.gear = i8()             # hard hat, helmet, vest, jacket (body.G_*)
        self.ammo = i32()
        self.meds = np.zeros(n, dtype=np.int16)
        self.radio = i8()            # 0 none, 1 receiver, 2 two-way

        # stats (0-10, float so they can drift) and traits
        for s in STAT_NAMES:
            setattr(self, s, f32(5.0))
        for t in TRAIT_NAMES:
            setattr(self, t, f32(5.0))

        # social
        self.group = i32(-1)

        # story counters
        self.kills = i32()
        self.saves = i32()
        self.near_miss = i32()
        self.against_odds = i32()
        self.refused_top = i32()
        self.dist = f32()
        self.decisions = i32()
        self.recent_kills = f32()
        self.threats_survived = f32()
        self.max_trust_drop = f32()
        self.notable = b_()
        self.stats0: np.ndarray | None = None

        # free-form per-person data (only filled for people who need it)
        self.path: dict[int, list] = {}       # waypoint lists (x, y) for walkers
        self.known: dict[int, set] = {}       # extra known places (building ids)
        self.visited: dict[int, set] = {}     # building types visited (for story mining)
        self.hh_members: list[list[int]] = []

    def stat_matrix(self) -> np.ndarray:
        return np.stack([getattr(self, s) for s in STAT_NAMES], axis=1).copy()

    def name(self, i: int) -> str:
        return f"{self.first[i]} {self.last[i]}"

    def nerve_eff(self, i: int) -> float:
        nv = float(self.nerve[i])
        return max(0.0, nv - float(self.fear[i]) * (1.0 - nv / 12.0))
