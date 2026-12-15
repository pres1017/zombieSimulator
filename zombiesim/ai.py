"""Utility AI for the living.

score(option) = base weight x stat fit x situation factor. Options whose
nerve requirement is above the person's *effective* nerve (nerve minus what
fear takes away) are dropped from the list, so a frightened person with low
nerve simply does not consider leaving the house. The pick is weighted-random
(score ** (1 / temperature)) so the same person doesn't always do the same
thing, but sharp scores mostly win.
"""
from __future__ import annotations

import math

import numpy as np

from .constants import *  # noqa: F403

# going somewhere: picking the same place again while still on the way changes nothing
ON_THE_WAY = (A_SCAVENGE, A_SEEK_MEDICAL, A_SEEK_SAFE, A_GO_RURAL, A_JOIN, A_RESCUE, A_ERRAND)
OUTDOOR_MOVES = (A_REUNITE, A_EVACUATE, A_SCAVENGE, A_SEEK_MEDICAL, A_SEEK_SAFE, A_GO_RURAL,
                 A_JOIN, A_RESCUE, A_GUARD)
# what someone does because the dead are on them: these interrupt a plan, they don't replace it
REACTIVE = (A_FLEE, A_FIGHT, A_HIDE, A_FREEZE, A_LURE, A_HELP, A_BUNKER, A_APPROACH)


def _weighted_pick(rng, scores: list, T: float) -> int:
    """Index drawn with weight (score / max) ** (1 / T). Same steps and the same single
    rng.random() draw as rng.choice(len(scores), p=w / w.sum()), without NumPy's per-call overhead."""
    mx = max(scores)
    inv = 1.0 / T
    w = [(s / mx) ** inv for s in scores]
    tot = sum(w)
    u = rng.random()
    acc = 0.0
    cdf = []
    for x in w:
        acc += x / tot
        cdf.append(acc)
    u *= cdf[-1]          # rng.choice normalizes the cdf by its last value
    for k, c in enumerate(cdf):
        if u < c:
            return k
    return len(cdf) - 1


class Ctx:
    __slots__ = ("i", "b", "inside", "btype", "floor", "close", "near", "far", "z_bld", "z_floor",
                 "pressure", "breached", "danger", "ne", "night", "food_days", "water_days",
                 "water_ok", "group", "leader", "gsize", "in_enclave", "vehicle", "town", "people_here",
                 "family_apart", "child_apart", "home", "at_home", "days", "rural", "kind")


class AI:
    SHAKEN_TICKS = 24        # how long after fleeing that going back outside is unappealing (2 h)
    FLEE_COMMIT_TICKS = 6    # a run, once started, isn't re-thought for half an hour
    def __init__(self, sim):
        self.sim = sim
        n = sim.H.n
        self.last_b = np.full(n, -2, np.int32)        # where they were at their last full decision
        self.last_bucket = np.full(n, -1, np.int8)    # how close the dead were then
        self.last_log = np.full(n, -10**6, np.int32)  # when their last decision was logged
        # what they mean to do, kept through running and hiding (mind block)
        self.plan_a = np.full(n, -1, np.int8)
        self.plan_t = np.full(n, -1, np.int32)
        self.plan_tick = np.full(n, -10**6, np.int32)  # when they settled on it
        self.paused = np.zeros(n, bool)                # staying put only to wait out the dead: the plan still stands
        self.prev_a = np.full(n, -1, np.int8)          # the plan they last gave up for another, and when
        self.prev_t = np.full(n, -1, np.int32)
        self.prev_tick = np.full(n, -10**6, np.int32)
        self.left_b = np.full(n, -1, np.int32)         # the place they last set out from on purpose, and when
        self.left_t = np.full(n, -10**6, np.int32)
        # where the dead last drove them off, when, and how many times running at that spot
        self.scare_x = np.zeros(n, np.float32)
        self.scare_y = np.zeros(n, np.float32)
        self.scare_t = np.full(n, -10**6, np.int32)
        self.scare_n = np.zeros(n, np.int8)
        self.ran_x = np.zeros(n, np.float32)           # where they were standing when they ran
        self.ran_y = np.zeros(n, np.float32)
        self.close_since = np.full(n, -1, np.int32)    # since when the dead have been right beside them

    @property
    def mind_on(self) -> bool:
        return bool(self.sim.cfg.get("mind", {}).get("enabled", False))

    def scare_hold(self, i: int) -> int:
        """Ticks a scare at this spot keeps them away: longer each time they are driven off it."""
        m = self.sim.cfg.mind
        h = min(float(m.scare_max_hours), float(m.scare_hours) * 2 ** max(0, int(self.scare_n[i]) - 1))
        return int(h * 60 / self.sim.dt_min)

    def scared(self, i: int, c: Ctx) -> None:
        """Driven off by the dead: remember the spot, and keep away from the doors around it for a while."""
        sim = self.sim
        H = sim.H
        wb = sim.world.b
        m = sim.cfg.mind
        x, y = float(H.x[i]), float(H.y[i])
        if c.inside and (c.z_floor > 0 or c.z_bld > 0 or c.breached):
            sx, sy = float(wb["x"][c.b]), float(wb["y"][c.b])
        else:
            cen = sim.zombie_centroid(x, y, 150.0)
            sx, sy = cen if cen is not None else (x, y)
        r = float(m.scare_radius_m)
        again = (sim.tick - int(self.scare_t[i]) < self.scare_hold(i) + int(sim.ticks_per_day // 4)
                 and math.hypot(sx - float(self.scare_x[i]), sy - float(self.scare_y[i])) < 1.5 * r)
        self.scare_n[i] = min(4, int(self.scare_n[i]) + 1) if again else 1
        self.scare_x[i], self.scare_y[i], self.scare_t[i] = sx, sy, sim.tick
        self.ran_x[i], self.ran_y[i] = x, y
        until = sim.tick + self.scare_hold(i)
        keep = int(sim.actions.flee_to[i])
        shun = sim._shun.setdefault(i, {})
        doors = list(sim.world.b_tree.query_ball_point((sx, sy), r))
        # and where they were headed, if that is where the dead are
        pt = int(self.plan_t[i])
        if pt >= 0 and math.hypot(float(wb["x"][pt]) - sx, float(wb["y"][pt]) - sy) < float(m.scare_plan_m):
            doors.append(pt)
        for b in doors:
            if b != keep and shun.get(b, 0) < until:
                shun[b] = until

    def _low(self, i: int, c: Ctx) -> bool:
        """Lying low: where they are has none of the dead inside it (even with the door broken; or out in the
        open, heading for cover), and the dead that drove them off are still about."""
        return c.z_bld == 0 and self.lying_low(i)

    def lying_low(self, i: int) -> bool:
        """The dead that drove them off are still about: recent, and they are still near where they ran from."""
        if self.sim.tick - int(self.scare_t[i]) >= self.scare_hold(i):
            return False
        H = self.sim.H
        return math.hypot(float(H.x[i]) - float(self.ran_x[i]), float(H.y[i]) - float(self.ran_y[i])) \
            < float(self.sim.cfg.mind.lie_low_m)

    # ------------------------------------------------------------ context
    def context(self, i: int) -> Ctx:
        sim = self.sim
        H = sim.H
        wb = sim.world.b
        c = Ctx()
        c.i = i
        c.b = int(H.b[i])
        c.inside = c.b >= 0
        c.btype = int(wb["type"][c.b]) if c.inside else -1
        c.floor = int(H.floor[i])
        cell = sim.cell_of(float(H.x[i]), float(H.y[i]))
        c.close = int(sim.z_cnt3[cell])
        c.near = int(sim.z_near[cell])
        c.far = int(sim.z_far[cell])
        if c.inside:
            c.z_bld = int(sim.z_in_b[c.b])
            c.z_floor = sim.zombies_on_floor(c.b, c.floor) if c.z_bld else 0
            c.pressure = int(sim.b_pressure[c.b])
            if wb["type"][c.b] == B_BUNKER:
                c.pressure = 0
                c.close = 0
            else:
                c.close = c.z_floor + (c.close if sim.b_breached[c.b] else 0)
            c.breached = bool(sim.b_breached[c.b])
        else:
            c.z_bld = c.z_floor = c.pressure = 0
            c.breached = False
        c.danger = min(4.0, c.close * 1.0 + c.near / 6.0 + c.far / 40.0 + c.pressure / 25.0 + c.z_bld / 4.0)
        c.ne = H.nerve_eff(i)
        c.night = sim.is_night
        c.food_days = float(H.food[i])
        c.water_ok = False
        c.water_days = float(H.water[i])
        c.people_here = int(sim.b_occ[c.b]) if c.inside else 1
        if c.inside:
            share = max(1, c.people_here)
            c.food_days += float(wb["food"][c.b]) / share
            c.water_days += float(wb["water"][c.b]) / share
            c.water_ok = sim.has_water(c.b)
        else:
            c.water_ok = False
        if c.water_ok:
            c.water_days = 99.0
        g = int(H.group[i])
        c.group = sim.social.groups.get(g) if g >= 0 else None
        c.leader = c.group is None or c.group.leader == i
        c.gsize = len(c.group.members) if c.group else 1
        c.in_enclave = c.group is not None and c.group.kind == "enclave"
        c.vehicle = sim.traffic.parked_vehicle(c.b, i) if c.inside else None
        c.town = int(wb["town"][c.b]) if c.inside else sim.town_at(float(H.x[i]), float(H.y[i]))
        c.home = int(H.home[i])
        c.at_home = c.b == c.home
        c.days = sim.days_elapsed
        c.rural = c.town < 0
        c.family_apart, c.child_apart = sim.family_apart(i)
        c.kind = c.btype
        return c

    # ------------------------------------------------------------ options
    def options(self, i: int, c: Ctx) -> list:
        sim = self.sim
        H = sim.H
        wb = sim.world.b
        ne = c.ne
        nerve = float(H.nerve[i])
        fit = float(H.fitness[i])
        opts: list[tuple[int, float, float, int]] = []   # (action, score, nerve required, target)

        def add(a, s, req=0.0, tgt=-1):
            # tgt may be a function: the target is only looked up if this option wins
            if s > 0.01:
                opts.append((a, float(s), float(req), tgt if callable(tgt) else int(tgt)))

        req_out = 2.0 + c.danger * 0.9
        if c.night and not H.knows_sound_rule[i]:
            req_out += 0.5
        # frozen with the dead right there for ten minutes and more: panic turns to flight, which takes no
        # nerve at all. (Only the frozen: someone sitting tight or following their leader has made a choice,
        # and sending them all out the door scatters whole households into the street.)
        stuck = (c.close > 0 and int(H.action[i]) == A_FREEZE and sim.tick - int(H.action_tick[i]) >= 2)
        # cornered: whatever they chose, the dead have been beside them this long (humans.cornered_ticks).
        # Nobody sits in the kitchen with one for a day: they run, or they fight with what's to hand.
        if c.close > 0:
            if self.close_since[i] < 0:
                self.close_since[i] = sim.tick
        else:
            self.close_since[i] = -1
        cornered = c.close > 0 and sim.tick - int(self.close_since[i]) >= int(sim.cfg.humans.get("cornered_ticks", 10**9))
        stuck = stuck or cornered
        # snapping out of it: out the door if the way looks clear, otherwise a room with a lock on it
        # (cornered, they risk a few more of them outside: humans.cornered_bolt_near; past that they fight)
        bolt = stuck and c.pressure == 0 and (c.near <= 4 or (cornered and c.near <= int(sim.cfg.humans.get("cornered_bolt_near", 10**9))))
        winning = float(H.recent_kills[i]) > 2.0 and H.ammo[i] > 20
        bravado = max(0.12, 1.0 - 0.14 * max(0.0, nerve - 6.0)) if (winning or c.pressure > 0) and nerve >= 7 else 1.0

        # -------------------------------------------- bitten
        if H.knows_bitten[i] and H.infected[i] and sim.bite_is_fatal_known(i):
            comp = float(H.compassion[i])
            # facing it takes nerve; most people tell themselves it's just a bite
            seen = 1.0 + min(2.0, (sim.tick - sim.alert_tick) / sim.ticks_per_day) if sim.alert_tick >= 0 else 1.0
            add(A_ISOLATE, 1.4 * comp / 5 * (1 + float(H.medical[i]) / 5) * seen, 4.5)
            if not sim.actions.concealed[i]:
                add(A_CONCEAL, 2.4 * (11 - comp) / 5 * (1 + float(H.fear[i]) / 10), 0)
            if c.group is not None and c.gsize > 1 and not sim.actions.confessed[i]:
                tl = sim.social.get(i, c.group.leader) if not c.leader else 6.0
                add(A_CONFESS, 1.4 * tl / 5, 0)
        # a bite they think is only a bite; or sitting with someone who has one (know.py)
        if sim.know.on:
            if i in sim.know.shrugged:
                sim.know.bite_options(i, c, add)
            elif sim.know.sitting(i):
                add(A_STAY, 8.0, 0)

        # -------------------------------------------- in a vehicle
        if H.mode[i] == M_VEHICLE:
            v = int(H.veh[i])
            stuck = int(sim.V.stuck[v])
            if stuck >= 2:
                add(A_WAIT_CAR, 3.0 * max(0.15, 1.0 - stuck / 40.0) * (1.3 if c.close == 0 else 0.4), 0)
                if sim.V.kind[v] in (V_PICKUP, V_SEMI) and H.driving[i] >= 6 \
                        and sim.tick - int(sim.actions.offroad_tick[i]) > sim.ticks_per_day // 2:
                    add(A_OFFROAD, 2.2 * float(H.driving[i]) / 6 * (1 + stuck / 10.0), 3.5)
                thirst = float(H.thirst[i]) + float(H.hunger[i]) * 0.3
                add(A_ABANDON_CAR, 0.4 + stuck / 30.0 + c.close * 3 + c.near * 0.15 + thirst * 4, max(0.0, 2.0 - thirst))
            else:
                add(A_WAIT_CAR, 3.0, 0)
                # a jam that creeps along never counts as stuck, but nobody sits in one until they die of thirst
                thirst = float(H.thirst[i]) + float(H.hunger[i]) * 0.3
                if thirst > 0.75:
                    add(A_ABANDON_CAR, 0.4 + thirst * 4, max(0.0, 2.0 - thirst))
            # a car that is moving just drives on; bailing out is for a car going nowhere
            if c.close and (stuck >= 1 or sim.V.speed[v] < 2.0):
                add(A_FLEE, 3.0 + c.close, 1.5)
            return opts

        # -------------------------------------------- follower in a group
        if c.group is not None and not c.leader:
            L = c.group.leader
            tl = sim.social.get(i, L)
            fs = 4.0 * (0.4 + tl / 6)
            if self.mind_on:
                if c.close and sim.actions.tow[i] == L and H.moving[L]:
                    fs = max(fs, 6.0 + c.close)          # the leader is getting them out: keep with them
                elif H.b[L] != c.b and self._low(i, c):
                    fs *= 0.25         # they ran, and the leader is back where the dead were (see _settle)
            add(A_FOLLOW, fs, 0)
            if not H.dependent[i] and H.age[i] >= 13:
                add(A_LEAVE_GROUP, max(0.0, (4.5 - tl)) * 0.6 * (1 + float(H.independence[i]) / 8), 2.5)
            # a child of theirs somewhere else in the county: no leader keeps a parent from going to get them
            if c.child_apart:
                add(A_REUNITE, 6.5 * (0.5 if c.danger >= 3 else 1.0), max(0.0, req_out - 1.5))
            if c.close and not H.dependent[i]:
                add(A_FLEE, 5.0 + c.close, 0.0 if bolt else 1.0)
                if cornered:
                    add(A_FIGHT, 4.0 * (0.5 + float(H.melee[i]) / 10), 0.0)
                if (H.gun[i] and H.ammo[i]) or H.melee[i] >= 5:
                    add(A_FIGHT, 2.5 * ne / 5, 4.5)
            # nobody is bringing water or food back: go and get some, with or without the leader's say
            if not H.dependent[i]:
                thirst, hunger = float(H.thirst[i]), float(H.hunger[i])
                dry = (not c.water_ok) and c.water_days < 1.0 and thirst > 0.75
                empty = c.food_days < 1.0 and hunger > 2.0
                if dry or empty:
                    urgent = max(thirst / 1.5 if dry else 0.0, (hunger - 1.0) / 3.0 if empty else 0.0)
                    add(A_SCAVENGE, 4.0 + 6.0 * min(1.5, urgent), max(0.5, 2.0 + c.danger * 0.9 - 2.0 * urgent),
                        lambda: sim.find_supplies(i, water=dry))
            return self._settle(i, c, opts, H.b[L] != c.b) if self.mind_on else opts

        # someone who doesn't yet understand what they are: a sick man, a riot, a lunatic (know.py)
        kn = sim.know
        confused = kn.on and kn.level[i] <= 1 and not H.dependent[i] and H.age[i] >= 13
        if confused and (c.close > 0 or (c.inside and c.z_floor > 0) or (not c.inside and c.near > 0)):
            # they go to help, to talk him down, to hold him down: more the kind and the hot-headed
            comp, viol = float(H.compassion[i]), float(H.violence[i])
            s = float(kn.cfg.approach_score) * (0.4 + (comp + viol) / 14)
            if c.close == 0 and c.z_floor == 0:
                s *= 0.6 / (1.0 + c.near / 8.0) * (0.5 if c.night else 1.0)   # one down the street: go and see
            add(A_APPROACH, s, 1.0)
        # -------------------------------------------- immediate danger
        if c.close > 0 or (c.inside and c.z_bld > 0 and c.z_floor > 0):
            add(A_FLEE, (6.0 + 1.5 * c.close) * (0.5 + fit / 10) * (float(kn.cfg.confused_flee) if confused else 1.0),
                0.0 if bolt else 1.2)
            armed = H.gun[i] > 0 and H.ammo[i] > 0
            if armed or H.melee[i] >= 5:
                skill = float(H.firearm[i]) / 5 if armed else float(H.melee[i]) / 6
                add(A_FIGHT, 3.0 * skill * ne / 5 * (1 + min(1.5, float(H.recent_kills[i]) * 0.1)), 5.0)
            if cornered and not H.dependent[i] and H.age[i] >= 13:
                # backed into a corner: a kitchen knife, a skillet, a chair
                add(A_FIGHT, 4.0 * (0.5 + float(H.melee[i]) / 10), 0.0)
            # nobody hides from, or locks up before, a man they take for sick or drunk
            unknown = float(kn.cfg.confused_fear) if confused else 1.0
            add(A_HIDE, 2.5 * (1 + max(0.0, 6 - ne) / 4) * (1.2 if c.inside else 0.5) * (1.5 if stuck and not bolt else 1.0)
                * unknown, 0.0 if stuck else 1.0)
            if ne < 2.5:
                # once they have started to hide or run, they don't lock up again straight away
                moving_on = self.mind_on and int(H.action[i]) in (A_HIDE, A_FLEE, A_FIGHT) \
                    and sim.tick - int(H.action_tick[i]) < int(sim.cfg.mind.freeze_after_ticks)
                # each one they live through, the less the body locks up (freeze_seasoned per encounter survived)
                seasoned = 1.0 / (1.0 + float(sim.cfg.humans.get("freeze_seasoned", 0.0)) * float(H.threats_survived[i]))
                add(A_FREEZE, (2.5 - ne) * 3.5 * (0.15 if (stuck or moving_on) else 1.0) * unknown * seasoned, 0)
            if c.inside and int(wb["child"][c.b]) >= 0 and sim.zombies_on_floor(c.b, 0) == 0:
                add(A_BUNKER, 3.0 * bravado * (1.4 - nerve / 15), 1.5, int(wb["child"][c.b]))
            # help others get out
            if c.inside:
                vuln = sim.vulnerable_nearby(i)
                if len(vuln) >= 2 and sim.tick - sim.actions.last_help[i] > 72:
                    knows = H.work[i] == c.b or H.home[i] == c.b
                    add(A_HELP, 3.0 * float(H.compassion[i]) / 5 * (float(H.leadership[i]) + float(H.medical[i]) / 2) / 6
                        * (1.5 if knows else 1.0), 6.0)

        # building under siege (zombies outside, not yet inside)
        if c.inside and c.pressure > 0 and c.close == 0:
            armed = H.gun[i] > 0 and H.ammo[i] > 0
            if armed:
                add(A_FIGHT, 3.2 * float(H.firearm[i]) / 5 * ne / 5 * (1 + min(2.0, float(H.recent_kills[i]) * 0.05)), 5.0)
            add(A_HIDE, 3.0 * (1 + max(0.0, 6 - ne) / 4) * bravado * (1.5 if H.knows_sound_rule[i] else 1.0), 1.0)
            if int(wb["child"][c.b]) >= 0 and sim.zombies_on_floor(c.b, 0) == 0:
                add(A_BUNKER, 3.5 * bravado, 1.5, int(wb["child"][c.b]))
            hp_frac = float(sim.b_hp[c.b]) / max(1.0, float(wb["hp"][c.b]))
            if c.pressure > float(wb["hold"][c.b]) * 0.6 or hp_frac < 0.4:
                add(A_FLEE, 2.5 * (0.5 + fit / 10) * (1.6 - hp_frac), 4.0)
            if H.knows_sound_rule[i] and H.survival[i] >= 4 and c.pressure < 30:
                add(A_LURE, 3.5 * float(H.survival[i]) / 6, 4.0)

        # -------------------------------------------- calm / planning options
        if c.inside:
            s = 3.0 * (1 + max(0.0, 5 - ne) / 5)
            s *= 1.3 if (c.food_days > 3 and c.water_days > 2) else 0.35
            s *= 1.35 if c.at_home else 1.0
            s *= 1.5 if c.in_enclave and (c.b == c.group.base_b or not sim.rule.on) else 1.0
            s *= bravado
            if c.at_home and c.family_apart and c.days < 3:
                s *= 1.6      # wait for them to come home
            if c.danger >= 3:
                s *= 0.7
            if confused and (c.close > 0 or c.z_floor > 0):
                s *= float(kn.cfg.confused_fear)   # he's in the room: nobody sits on the sofa
            q = float(sim.b_shelter_q[c.b])
            if sim.shelter_on:
                s *= 0.5 + 0.5 * q                 # a garden shed is nowhere to sit it out
            add(A_STAY, s, 0)
            # a poor place to be, with none of the dead at it: somewhere better, nearby
            if sim.shelter_on and q < float(sim.cfg.shelter.move_below) and c.close == 0 and c.pressure == 0 \
                    and c.z_bld == 0 and not c.in_enclave and H.age[i] >= 13:
                s = 4.0 * (float(sim.cfg.shelter.move_below) - q) / float(sim.cfg.shelter.move_below)
                s *= 0.5 if c.night else 1.0
                add(A_SEEK_SAFE, s, req_out - 0.5, lambda: sim.better_shelter(i))
            hp_max = float(wb["hp"][c.b]) * 2.5
            # the first month they build it up; after that they still mend what the dead have worn down
            mend = sim.b_hp[c.b] < float(wb["hp"][c.b]) * float(sim.cfg.humans.get("mend_below", 0.0))
            if sim.b_hp[c.b] < hp_max * 0.9 and (c.days < 30 or mend) and c.btype != B_BUNKER:
                s = 1.6 * (float(H.mechanic[i]) + fit) / 10 * (1 + c.danger * 0.3)
                if c.group is not None and c.group.quiet:
                    s *= 0.4
                add(A_FORTIFY, s, 3.0)
        else:
            # outdoors with nothing chasing: get inside somewhere (a sick man in the street isn't a reason to)
            add(A_STAY, 2.0 + c.danger * (float(kn.cfg.confused_fear) if confused else 1.0), 0)
        # where the broadcast said to go (refuge.py)
        if sim.refuge.on:
            sim.refuge.options(i, c, add, req_out)
        # an enclave's leader away from it heads back to their people (rule.py)
        if c.in_enclave and c.leader and c.group.base_b >= 0 and c.b != c.group.base_b and sim.rule.on:
            add(A_SEEK_SAFE, 8.0 * (1.0 if c.danger < 3 else 0.5), req_out - 1.0, c.group.base_b)

        # all clear: home, if it is still standing and empty of the dead
        rec = sim.recovery.active
        if (rec and c.home >= 0 and not c.at_home and not (c.in_enclave and c.leader) and sim.b_breached[c.home] == 0
                and sim.z_in_b[c.home] == 0):
            add(A_SEEK_SAFE, 6.0, 0.5, c.home)

        # family
        # a spouse apart is looked for in the first days; a young child apart, for as long as it takes
        if c.child_apart or (c.family_apart and c.days < 6):
            w = 7.0 if c.child_apart else 4.5 * math.exp(-max(0.0, c.days - 1.0) / 2.0)
            if c.danger >= 3:
                w *= 0.5
            add(A_REUNITE, w, req_out - (1.5 if c.child_apart else 0.0))

        # evacuation: never without the children, and never a child on their own
        leave_ok = not c.child_apart and H.age[i] >= 13 and sim.evacuation.ready(i)
        if leave_ok and c.days < 4 and not sim.cordon_known(i) and not H.patient[i]:
            s = (5.0 if H.heard_evac[i] else (1.2 if sim.saw[i] else 0.3)) * (1.2 if not c.rural else 0.55)
            s *= max(0.05, 1 - float(H.attachment[i]) / 10.5)
            s *= 1.3 if (c.vehicle is not None or H.mode[i] == M_VEHICLE) else 0.35
            s *= 0.45 if c.family_apart else 1.0
            s *= 0.5 if H.age[i] > 72 else 1.0
            if c.inside and c.btype in (B_FARMHOUSE,) and (wb["hens"][c.b] > 0 or wb["dogs"][c.b] > 0):
                s *= 0.5
            add(A_EVACUATE, s, req_out)
        # weeks later: word that the soldiers have gone, and a long walk to the county line
        elif leave_ok and c.days >= 4 and sim.line_open_heard[i] and not sim.traffic.cordon and not H.patient[i] and not (c.in_enclave and c.leader):
            fit = float(H.fitness[i])
            s = 2.4 * (1 + c.danger * 0.2) * (1.3 if (c.vehicle is not None or H.mode[i] == M_VEHICLE) else 0.5 + fit / 12)
            s *= max(0.1, 1 - float(H.attachment[i]) / 12)
            s *= 1.4 if (c.food_days < 3 or c.water_days < 2) else 0.8 if c.in_enclave else 1.0
            s *= 0.4 if H.age[i] > 70 else 1.0
            s *= 0.15 if sim.recovery.active else 1.0      # the trucks are back: most stay
            # fed, watered and nothing at the walls: what they have is working, and the walk is a gamble
            if (c.inside and c.food_days >= 10 and (c.water_ok or c.water_days >= 5) and c.danger < 1
                    and c.btype != B_SHED):
                s *= float(sim.cfg.humans.get("settled_evac", 1.0))
            add(A_EVACUATE, s, req_out + 1.0)

        # needs
        food_need = min(1.0, max(0.0, (4.0 - c.food_days) / 4.0)) + (0.5 if (H.hunger[i] > 1.0 and c.food_days < 2) else 0.0)
        water_need = 0.0 if c.water_ok else min(1.0, max(0.0, (2.0 - c.water_days) / 2.0)) + \
            (0.8 if (H.thirst[i] > 0.8 and c.water_days < 1) else 0.0)
        chronic_need = 1.0 if (H.chronic[i] and H.chronic_days[i] < 3 and not (c.inside and wb["chronic"][c.b] > 1)) else 0.0
        need = max(food_need, water_need, chronic_need * 0.8)
        if need > 0.05:
            want_w, want_m = water_need > food_need, chronic_need > max(food_need, water_need)
            add(A_SCAVENGE, 7.0 * need, max(0.5, req_out * 0.85 - need * 2.0),
                lambda: sim.find_supplies(i, water=want_w, meds=want_m))
        med_need = float(H.injury[i]) / 6 + (2.0 if H.wound_inf[i] else 0.0) + chronic_need * 1.2
        if med_need > 0.4 and not (c.inside and sim.medic_present(c.b, exclude=i)):
            if sim.tick - int(sim.last_treated[i]) < sim.ticks_per_day // 4 and not H.wound_inf[i]:
                med_need *= 0.2                      # just treated: let it heal
            add(A_SEEK_MEDICAL, 4.5 * med_need, max(0.5, req_out - 1.0 - med_need), lambda: sim.find_medical(i))

        # my own stronghold: the shop with a bunker under it, the prepper's farm
        sh = sim.stronghold_of(i)
        if sh >= 0 and sh != c.b and not c.in_enclave:
            s = 3.2 * (0.5 + nerve / 10) * (1.3 if c.danger >= 1 else 1.0)
            add(A_SEEK_SAFE, s, req_out - 1.0, sh)

        # safe places heard about
        if not c.in_enclave and c.days >= 1:
            tgt, appeal = sim.best_safe_place(i)
            if tgt >= 0 and tgt != c.b:
                alone = c.gsize <= 1 and c.people_here <= 1
                s = 3.0 * appeal * (1 + need + 0.6 * alone + c.danger * 0.25)
                add(A_SEEK_SAFE, s, req_out, tgt)

        # leave town for the country
        if not c.rural and c.days >= 0.5 and not c.in_enclave:
            s = 2.2 * (1 + (float(H.survival[i]) + float(H.farming[i])) / 10) * (1 + c.danger * 0.35)
            s *= 1.4 if (c.night and H.knows_sound_rule[i]) else 1.0
            s *= 1.5 if need > 0.3 else 1.0
            add(A_GO_RURAL, s, req_out + 0.5, lambda: sim.rural_target(i))

        # loneliness
        if c.gsize <= 1 and c.people_here <= 1 and c.days >= 2 and not H.dependent[i]:
            add(A_JOIN, 1.4 * float(H.sociability[i]) / 5 * (1 + min(3.0, c.days / 6)) * (1 - float(H.independence[i]) / 14),
                req_out, lambda: sim.find_people(i))

        # food production
        if c.inside and c.food_days < 40 and (c.btype in (B_FARMHOUSE, B_CABIN, B_DOCK) or wb["lakeside"][c.b] or wb["island"][c.b]
                                              or (c.rural and c.btype == B_HOUSE and float(sim.cfg.humans.get("forage_house", 0.0)) > 0)):
            s = 2.4 * (float(H.survival[i]) + float(H.farming[i])) / 10 * (1 + food_need * 2)
            add(A_FORAGE, s, 3.0 + c.danger * 0.5)
        if c.inside and wb["crop"][c.b] > 50 and wb["combine"][c.b] and c.food_days < 12:
            crew = float(H.mechanic[i]) >= 5 or float(H.driving[i]) >= 6 or sim.group_has_skill(i, "mechanic", 6)
            if crew:
                s = 4.0 * (12 - c.food_days) / 12
                if H.knows_sound_rule[i] and c.food_days > 3:
                    s *= 0.25
                add(A_HARVEST, s, 4.0)

        # deputies: man the roadblocks
        if H.job[i] == J_DEPUTY and sim.roadblock_needs_staff() and c.days < 3:
            post = sim.roadblock_post()
            add(A_GUARD, 4.5 * (0.5 + float(H.nerve[i]) / 10) * (0.5 if c.child_apart else 1.0), 4.0, post)

        # someone called for help on the radio
        call = sim.help_call_for(i)
        if call is not None:
            caller, tb = call
            tr = sim.social.get(i, caller)
            s = 1.8 * float(H.compassion[i]) / 5 * (0.4 + tr / 5)
            add(A_RESCUE, s, 5.0, tb)

        # just ran from the dead: shaken, in no hurry to go back out there (unless this place is no refuge)
        if self.mind_on:
            return self._settle(i, c, opts, True)
        if sim.tick - int(sim.actions.fled_tick[i]) < self.SHAKEN_TICKS and c.z_bld == 0 and not c.breached:
            opts = [(o[0], o[1] * 0.35, o[2], o[3]) if o[0] in OUTDOOR_MOVES else o for o in opts]
        return opts

    def _settle(self, i: int, c: Ctx, opts: list, may_wait: bool) -> list:
        """After running from the dead: shaken, in no hurry to go back out (unless this place is no refuge);
        and while the dead that drove them off are still about, they lie low and wait for them to move off.
        The doors around where it happened (their own, even) can wait until then."""
        sim = self.sim
        H = sim.H
        safe_here = c.z_bld == 0 and not c.breached
        shaken = sim.tick - int(sim.actions.fled_tick[i]) < self.SHAKEN_TICKS and safe_here
        low = self._low(i, c)
        refused = sim.refused_for(i) or ()
        dire = float(H.thirst[i]) > 1.2 or float(H.hunger[i]) > 3.0
        # what they gave up lately for something else: going straight back to it takes more than a near thing
        back = int(self.prev_a[i]) if (sim.tick - int(self.prev_tick[i]) < float(sim.cfg.mind.return_hours) * 60 / sim.dt_min
                                       and not self._danger_now(c)) else -1
        back_t = int(self.prev_t[i])
        keep = float(sim.cfg.mind.keep_ratio)
        base = float(sim.cfg.mind.lie_low) if low else 0.35 if shaken else 1.0
        wait = float(sim.cfg.mind.wait_out)
        n = max(1, int(self.scare_n[i]))
        # the place they just left on purpose isn't somewhere to go straight back to (home and the group's base are)
        left = int(self.left_b[i]) if sim.tick - int(self.left_t[i]) < sim.ticks_per_day // 2 else -1
        if left >= 0 and (left == c.home or (c.group is not None and left == c.group.base_b)):
            left = -1
        out = []
        for a, s, req, t in opts:
            if a in OUTDOOR_MOVES:
                f = base
                if left >= 0 and not callable(t) and t == left:
                    f *= 0.3
                if a == A_SCAVENGE and dire:
                    f = max(f, 0.5 / n)          # hunger and thirst win out, if less so each time they're driven back
                elif a == A_REUNITE and c.child_apart:
                    f = max(f, 0.5 / n)          # a parent goes again, but not straight back into them every time
                if not callable(t) and t >= 0 and t in refused:
                    f *= 0.1
                s *= f
            elif low and a == A_STAY:
                s = max(s, wait)
            if a == back and (callable(t) or t < 0 or t == back_t):
                s /= keep
            out.append((a, s, req, t))
        if low and may_wait and wait > 0 and not any(o[0] == A_STAY for o in out):
            out.append((A_STAY, wait, 0.0, -1))  # waiting them out is a choice in itself, food or no food
        return out

    # what fed the decision, as one compact list (see WHY_FIELDS); the viewer turns it into words
    WHY_FIELDS = ("close", "near", "far", "pressure", "dead_inside", "food_days", "water_days", "hunger",
                  "thirst", "injury", "family", "group", "people_here", "night", "knows_sound", "bitten", "car")

    def why(self, i: int, c: Ctx) -> list:
        sim = self.sim
        H = sim.H
        fam = 2 if c.child_apart else 1 if c.family_apart else 0
        g = c.group
        role = 0 if g is None else (4 if c.leader else 3) if g.kind == "enclave" else (2 if c.leader else 1)
        return [c.close, c.near, c.far, c.pressure, c.z_bld,
                round(min(c.food_days, 99.0), 1), round(min(c.water_days, 99.0), 1),
                round(float(H.hunger[i]), 1), round(float(H.thirst[i]), 1), round(float(H.injury[i]), 1),
                fam, role, c.people_here, int(c.night), int(H.knows_sound_rule[i]),
                int(bool(H.infected[i] and H.knows_bitten[i])),
                int(c.vehicle is not None or H.mode[i] == M_VEHICLE)]

    def _bucket(self, i: int) -> int:
        sim = self.sim
        if sim.threat[i] > 0:
            return 3
        cell = sim.cell_of(float(sim.H.x[i]), float(sim.H.y[i]))
        return 2 if sim.z_near[cell] > 0 else 1 if sim.z_far[cell] > 0 else 0

    def _sticky(self, i: int, bucket: int) -> bool:
        sim = self.sim
        H = sim.H
        if H.decide_now[i] or H.mode[i] != M_INSIDE or bucket >= 3:
            return False
        if self.last_b[i] != H.b[i] or self.last_bucket[i] != bucket:
            return False
        if H.action[i] not in (A_STAY, A_HIDE, A_FOLLOW, A_FORAGE, A_FORTIFY, A_ISOLATE, A_CONCEAL, A_BUNKER):
            return False
        if H.hunger[i] > 0.5 or H.thirst[i] > 0.5 or H.injury[i] > 1.5 or H.wound_inf[i]:
            return False
        if H.infected[i] and H.knows_bitten[i] and not (H.action[i] == A_ISOLATE or sim.actions.concealed[i]):
            return False
        return sim.rng.random() < 0.6

    def _quiet(self, i: int) -> bool:
        sim = self.sim
        H = sim.H
        if H.decide_now[i] or H.mode[i] != M_INSIDE or sim.days_elapsed < 2.5 or sim.threat[i] > 0:
            return False
        if H.hunger[i] > 0.5 or H.thirst[i] > 0.5 or H.injury[i] > 1.5 or H.wound_inf[i] or (H.infected[i] and H.knows_bitten[i]):
            return False
        if H.action[i] not in (A_STAY, A_FOLLOW, A_FORAGE):
            return False
        b = int(H.b[i])
        wb = sim.world.b
        if sim.z_far[sim.cell_of(float(H.x[i]), float(H.y[i]))] > 0 or sim.b_pressure[b] > 0:
            return False
        if (float(wb["food"][b]) / max(1, int(sim.b_occ[b])) + float(H.food[i])) < 5 or not (sim.has_water(b) or wb["water"][b] > 3):
            return False
        # every third time, think it through anyway (loneliness, rumors, the urge to move on)
        return sim.rng.random() < 0.67

    @staticmethod
    def _danger_now(c: Ctx) -> bool:
        return c.close > 0 or (c.inside and c.z_floor > 0)

    def _incumbent(self, c: Ctx, i: int, cur: int, cur_t: int):
        """What they mean to be doing: their plan, while they run, hide or wait for the dead to move off."""
        if (cur in REACTIVE or (cur == A_STAY and self.paused[i])) and not self._danger_now(c) and self.plan_a[i] >= 0:
            return int(self.plan_a[i]), int(self.plan_t[i])
        return cur, cur_t

    def _keep(self, i: int, c: Ctx, avail: list, inc_a: int, inc_t: int):
        """The option that carries on with what they meant to do, if nothing else now looks clearly better.
        Running or hiding from the dead interrupts a plan without replacing it: once they are clear of them,
        the plan is what they weigh against everything else, not a blank slate."""
        sim = self.sim
        m = sim.cfg.mind
        if inc_a < 0:
            return None
        if self._danger_now(c):
            if inc_a not in REACTIVE:
                return None              # the dead are right here: every choice is weighed afresh
            ratio = float(m.keep_ratio_danger)
        else:
            # only a plan made lately is held to; an older one is open to second thoughts, as ever
            if (inc_a, inc_t) != (int(self.plan_a[i]), int(self.plan_t[i])) \
                    or sim.tick - int(self.plan_tick[i]) >= float(m.plan_hold_hours) * 60 / sim.dt_min:
                return None
            if inc_a in OUTDOOR_MOVES and self._low(i, c):
                return None              # not back out there while the dead that drove them off are about
            ratio = float(m.keep_ratio)
        ratio /= float(sim.cfg.humans.commitment)    # the scores already carry the usual bonus for carrying on
        refused = sim.refused_for(i) or ()
        mine, other = None, 0.0
        for o in avail:
            a, s, req, t = o
            if a == inc_a and mine is None:
                if callable(t):
                    # the place they were already headed, unless they are there or it has been ruled out
                    if inc_t >= 0 and inc_t != c.b and inc_t not in refused:
                        mine = (a, s, req, inc_t)
                        continue
                elif t < 0 or t == inc_t:
                    mine = o
                    continue
            other = max(other, s)
        if mine is not None and mine[1] * ratio >= other:
            return mine
        return None

    # ------------------------------------------------------------ choose
    def decide(self, i: int) -> None:
        sim = self.sim
        H = sim.H
        if not H.alive[i] or H.mode[i] in (M_ESCAPED, M_DEAD) or H.dependent[i]:
            return
        if not H.mobile[i]:
            H.next_decide[i] = sim.tick + 48
            return
        # locked in a room: nothing to decide until it's over
        if sim.actions.isolated[i] and H.mode[i] == M_INSIDE:
            H.decide_now[i] = False
            H.next_decide[i] = sim.tick + 48
            return
        g = int(H.group[i])
        # a raid leader on the road keeps going unless the dead are right there
        if g >= 0 and H.action[i] == A_RAID and sim.threat[i] < 1.0:
            grp = sim.social.groups.get(g)
            if grp is not None and grp.kind == "raid" and grp.leader == i and (H.moving[i] or H.mode[i] == M_VEHICLE):
                H.decide_now[i] = False
                H.next_decide[i] = sim.tick + 12
                return
        # someone fetching for others keeps going unless the dead are right there (intents._watch steers them)
        if i in sim.intents.of and sim.threat[i] < 1.0 and (H.moving[i] or H.mode[i] == M_VEHICLE):
            H.decide_now[i] = False
            H.next_decide[i] = sim.tick + 12
            return
        # a scout stays on what they went out for, stopped or not, until the dead are right there (scout.py)
        if sim.intents.of.get(i, {}).get("walk") and sim.threat[i] < 1.0:
            H.decide_now[i] = False
            H.next_decide[i] = sim.tick + 6
            return
        # a follower with nothing threatening them just keeps following
        if g >= 0 and H.action[i] == A_FOLLOW and sim.threat[i] < 0.5 and H.mode[i] != M_VEHICLE                 and not (H.infected[i] and H.knows_bitten[i]) and H.thirst[i] < 0.75 and H.hunger[i] < 2.0:
            grp = sim.social.groups.get(g)
            if grp is not None and grp.leader != i:
                H.decide_now[i] = False
                H.next_decide[i] = sim.tick + 96 + int(sim.rng.integers(0, 24))
                return
        # nothing near, nothing needed: no need to think it all through again
        if self._quiet(i):
            H.next_decide[i] = sim.tick + 2 * int(sim.cfg.humans.decide_interval_calm_ticks) + int(sim.rng.integers(0, 12))
            sim.perf["quiet"] += 1
            return
        # same place, same danger as last time: carry on (most of the time)
        bucket = self._bucket(i)
        if self._sticky(i, bucket):
            H.next_decide[i] = sim.tick + (12 if bucket >= 2 else 24) + int(sim.rng.integers(0, 6))
            sim.perf["sticky"] += 1
            return
        sim.perf["full_now" if H.decide_now[i] else "full"] += 1
        self.last_b[i] = H.b[i]
        self.last_bucket[i] = bucket
        # arm yourself from what's in the house
        b = int(H.b[i])
        if b >= 0 and H.gun[i] == 0 and sim.world.b["guns"][b] > 0 and H.firearm[i] >= 2 and H.age[i] >= 16                 and (b == H.home[i] or sim.world.b["type"][b] in (B_GUNSHOP, B_SHERIFF) or H.group[i] >= 0):
            sim.b_ammo_take(b, i)
            sim.log.ev("armed", a=i, bld=b)
        c = self.context(i)
        opts = self.options(i, c)
        H.decide_now[i] = False
        if not opts:
            H.next_decide[i] = sim.tick + 6
            return
        ne = c.ne
        cur, cur_t = int(H.action[i]), int(H.target_b[i])
        mind = self.mind_on
        inc, inc_t = self._incumbent(c, i, cur, cur_t) if mind else (cur, cur_t)
        bonus = float(sim.cfg.humans.commitment)
        opts = [(o[0], o[1] * bonus, o[2], o[3]) if (o[0] == inc and (callable(o[3]) or o[3] < 0 or o[3] == inc_t))
                else o for o in opts]
        # out on a clearing party: they came to fight, unless the crowd is far bigger than they bargained for
        g = sim.social.groups.get(int(H.group[i])) if H.group[i] >= 0 else None
        if g is not None and g.kind == "raid" and g.mission == "clear" and c.close > 0 and c.close < 4 * max(1, len(g.members)):
            fight = H.gun[i] > 0 and H.ammo[i] > 0 or float(H.melee[i]) >= 4
            opts = [(o[0], o[1] * (2.5 if o[0] == A_FIGHT else 0.5 if o[0] == A_FLEE else 1.0), o[2] * (0.7 if o[0] == A_FIGHT else 1.0), o[3])
                    for o in opts]
            if fight and not any(o[0] == A_FIGHT for o in opts):
                opts.append((A_FIGHT, 6.0, 3.5, -1))
        avail = [o for o in opts if o[2] <= ne + 1e-6]
        if not avail:
            avail = [min(opts, key=lambda o: o[2])]
        T = float(sim.cfg.humans.choice_temperature)
        top = max(avail, key=lambda o: o[1])
        kept = self._keep(i, c, avail, inc, inc_t) if mind else None
        while kept is None:
            k = _weighted_pick(sim.rng, [o[1] for o in avail], T)
            a, s, req, tgt = avail[k]
            if callable(tgt):
                tgt = int(tgt())
                if tgt < 0:            # nowhere to go: this option was never really there
                    gone = avail[k]
                    opts = [o for o in opts if o is not gone]
                    avail = avail[:k] + avail[k + 1:]
                    if not avail:
                        H.next_decide[i] = sim.tick + 12
                        return
                    top = max(avail, key=lambda o: o[1])
                    continue
                avail[k] = (a, s, req, tgt)
            break
        if kept is not None:
            a, s, req, tgt = kept
        H.decisions[i] += 1
        odd = s < 0.5 * top[1]
        if odd:
            H.against_odds[i] += 1
        # a high-scoring option the person could not even consider (nerve too low)
        dropped = [o for o in opts if o not in avail and o[1] > top[1]]
        changed = a != int(H.action[i]) or tgt != int(H.target_b[i])
        mode = sim.cfg.run.log_decisions
        noteworthy = (odd or (dropped and c.close > 0)) and sim.tick - self.last_log[i] >= 12
        if mode == "all" or (mode == "notable" and (changed or noteworthy)):
            self.last_log[i] = sim.tick
            sim.log.ev("decide", a=i, pick=A_NAMES[a], tgt=tgt if tgt >= 0 else None,
                       opts=[[A_NAMES[o[0]], round(o[1], 2)] for o in sorted(avail, key=lambda o: -o[1])[:5]],
                       cut=[A_NAMES[o[0]] for o in dropped][:3] or None,
                       need=[round(o[2], 1) for o in dropped][:3] or None,
                       ne=round(ne, 1), fear=round(float(H.fear[i]), 1), danger=round(c.danger, 1), odd=odd or None,
                       w=self.why(i, c) if sim.cfg.run.log_why else None)
        if (a == cur and tgt == cur_t and tgt >= 0 and a in ON_THE_WAY and H.moving[i]
                and H.mode[i] in (M_WALK, M_VEHICLE)):
            sim.perf["on_the_way"] = sim.perf.get("on_the_way", 0) + 1     # already headed there: no new route
        else:
            sim.actions.start(i, a, tgt)
        if mind:
            if a == A_FLEE and (c.close > 0 or c.pressure > 0 or c.z_floor > 0):
                self.scared(i, c)
            elif a == A_STAY and self.plan_a[i] in OUTDOOR_MOVES and self._low(i, c):
                self.paused[i] = True        # waiting them out; what they meant to do still stands
            elif a not in REACTIVE or (a == A_HIDE and not self._danger_now(c)):
                # (hiding from a siege, with none of them inside yet, is a way of sitting it out: a plan)
                if a != self.plan_a[i] or tgt != self.plan_t[i]:
                    if self.plan_a[i] >= 0:
                        self.prev_a[i], self.prev_t[i], self.prev_tick[i] = self.plan_a[i], self.plan_t[i], sim.tick
                    self.plan_tick[i] = sim.tick
                    if a in OUTDOOR_MOVES and c.inside and tgt != c.b:
                        self.left_b[i], self.left_t[i] = c.b, sim.tick
                self.plan_a[i], self.plan_t[i] = a, tgt
                self.paused[i] = False
        # when to think again
        if c.close > 0 or c.pressure > 0 or c.z_bld > 0 or a in (A_FIGHT, A_FLEE, A_FREEZE, A_APPROACH):
            nxt = sim.cfg.humans.decide_interval_alert_ticks
        elif c.danger > 1.5 or a in (A_HIDE, A_WAIT_CAR, A_ABANDON_CAR):
            nxt = 12
        elif c.danger > 0.5:
            nxt = 24
        elif H.moving[i]:
            nxt = 36
        elif a == A_FOLLOW:
            nxt = sim.cfg.humans.decide_interval_calm_ticks * 2
        else:
            nxt = sim.cfg.humans.decide_interval_calm_ticks
        H.next_decide[i] = sim.tick + int(nxt) + int(sim.rng.integers(0, 3))
