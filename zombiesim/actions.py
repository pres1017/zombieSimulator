"""Carrying out what people decided: travel, fighting, fortifying, foraging..."""
from __future__ import annotations

import math
from collections import deque

import numpy as np

from .constants import *  # noqa: F403


class Actions:
    def __init__(self, sim):
        self.sim = sim
        H = sim.H
        self.tow = np.full(H.n, -1, np.int32)      # walking with this leader
        self.walked_out: set = set()               # logged a late walk to the county line
        self.isolated = np.zeros(H.n, bool)
        self.concealed = np.zeros(H.n, bool)       # hiding a bite (a secret, not an activity)
        self.confessed = np.zeros(H.n, bool)       # has told the group about the bite (once)
        self.lock_on_arrival = np.zeros(H.n, bool) # told the group on the road: locked away at the next building
        self.fled_tick = np.full(H.n, -10**6, np.int32)  # when they last ran from the dead
        self.flee_to = np.full(H.n, -1, np.int32)        # the building they are running for
        self.flee_set = np.full(H.n, -10**6, np.int32)   # when they picked it
        self.offroad_tick = np.full(H.n, -10**6, np.int32)   # last time they took a car across the fields
        self.window_tick = np.full(H.n, -10**6, np.int32)    # last time they fired from a window (window.every_ticks)
        self._win_count: dict = {}                           # building -> (tick, shooters at its windows this tick)
        self.abandon_tick = np.full(H.n, -10**6, np.int32)   # last time they left a car on the road
        self.commute = np.zeros(H.n, bool)         # an ordinary drive to work or home (not yet aware)
        self.last_help = np.full(H.n, -10**6, np.int32)
        self.until = np.zeros(H.n, np.int32)       # end tick for timed actions
        self.boat_leg: dict[int, int] = {}         # walker -> waypoint index that is a boat crossing

    # ------------------------------------------------------------ dispatch
    def start(self, i: int, a: int, tgt: int = -1) -> None:
        sim = self.sim
        H = sim.H
        wb = sim.world.b
        prev = int(H.action[i])
        self.commute[i] = False
        H.action[i] = a
        if a != prev:
            H.action_tick[i] = sim.tick
        H.target_b[i] = tgt
        if a == A_STAY:
            if H.mode[i] == M_WALK and not H.moving[i]:
                b = sim.nearest_shelter(i)
                if b >= 0:
                    self.travel(i, b)
        elif a == A_HIDE:
            if H.mode[i] == M_WALK:
                H.moving[i] = False
        elif a == A_FORTIFY:
            self.until[i] = sim.tick + 24
        elif a == A_REUNITE:
            self.travel(i, sim.family_meeting_point(i))
        elif a == A_EVACUATE:
            ex = sim.evac_exit(i)
            if sim.days_elapsed >= 4 and a != prev and i not in self.walked_out:
                self.walked_out.add(i)
                n = len(np.flatnonzero(self.tow == i))
                sim.log.ev("walk_out", a=i, exit=sim.world.exits[ex]["name"] if 0 <= ex < len(sim.world.exits) else None,
                           car=bool(H.mode[i] == M_VEHICLE) or None, n=n or None)
            self.travel(i, -1, exit_idx=ex)
        elif a == A_FLEE:
            self.fled_tick[i] = sim.tick
            if H.mode[i] == M_VEHICLE:
                self._abandon(i)
            else:
                self._flee(i)
        elif a == A_FIGHT:
            pass
        elif a == A_SCAVENGE and tgt >= 0 and self._food_run(i, tgt):
            pass
        elif a in (A_SCAVENGE, A_SEEK_MEDICAL, A_SEEK_SAFE, A_GO_RURAL, A_JOIN, A_RESCUE, A_ERRAND):
            if tgt >= 0:
                self.travel(i, tgt, prefer_night_walk=(a == A_GO_RURAL))
        elif a == A_GUARD:
            if tgt >= 0:
                self.travel(i, -1, dest_xy=sim.post_xy(tgt), drive_ok=True)
        elif a == A_HELP:
            self._help(i)
        elif a == A_APPROACH:
            sim.know.approach(i)
        elif a == A_FORAGE:
            self.until[i] = sim.tick + 24
        elif a == A_HARVEST:
            self.until[i] = sim.tick + 36
            sim.log.ev("harvest_start", a=i, bld=int(H.b[i]))
        elif a == A_LURE:
            self._lure(i)
        elif a == A_BUNKER:
            self._bunker(i, tgt)
        elif a == A_OFFROAD:
            self.offroad_tick[i] = sim.tick
            v = int(H.veh[i])
            if v >= 0 and not sim.traffic.start_offroad(v):
                H.action[i] = A_WAIT_CAR
        elif a == A_ABANDON_CAR:
            self._abandon(i)
        elif a == A_WAIT_CAR:
            v = int(H.veh[i])
            if v >= 0 and H.knows_sound_rule[i] and sim.V.engine[v] and sim.V.stuck[v] > 3:
                sim.V.engine[v] = False
        elif a == A_ISOLATE:
            if prev == A_ISOLATE:
                return
            self.isolated[i] = True
            sim.log.ev("isolate", a=i, bld=int(H.b[i]), told=[int(p) for p in sim.people_in(int(H.b[i]))][:12] if H.b[i] >= 0 else None,
                       room=sim.interiors.lock_room(int(H.b[i]), int(H.floor[i])) if sim.interiors.on else None)
            for p in (sim.people_in(int(H.b[i])) if H.b[i] >= 0 else []):
                if p != i:
                    sim.social.adjust(p, i, 1.0, "honest about the bite")
        elif a == A_CONCEAL:
            if not self.concealed[i]:
                self.concealed[i] = True
                sim.log.ev("conceal", a=i)
            # ...and carry on as before: with the group, or wherever they were
            g = sim.social.groups.get(int(H.group[i]))
            H.action[i] = A_FOLLOW if (g is not None and g.leader != i) else (prev if prev != A_CONCEAL else A_STAY)
        elif a == A_CONFESS:
            self._confess(i)
        elif a == A_LEAVE_GROUP:
            g = int(H.group[i])
            sim.social.leave(i, why="decided to go")
            self.tow[i] = -1
        elif a == A_FOLLOW:
            pass
        elif a == A_RAID:
            self.travel(i, tgt)

    def _food_run(self, i: int, src: int) -> bool:
        """A leader with their people around them in a shelter that is holding doesn't march everyone to the
        store: they go, alone, and bring it back (an errand, intents.py), and the others mind the place. False
        if this is no such case, and they go as they always did."""
        sim = self.sim
        H = sim.H
        if not sim.cfg.humans.get("food_run_alone", False):
            return False
        b = int(H.b[i])
        if b < 0 or H.mode[i] != M_INSIDE or sim.b_breached[b] or sim.z_in_b[b] > 0 or i in sim.intents.of:
            return False
        g = sim.social.groups.get(int(H.group[i])) if H.group[i] >= 0 else None
        if g is None or g.leader != i:
            return False
        ppl = [q for q in sim.people_in(b) if q != i and (H.group[q] == H.group[i] or H.hh[q] == H.hh[i])]
        if not any(not H.dependent[q] and H.age[q] >= 16 and H.mobile[q] for q in ppl):
            return False                     # nobody grown to leave the children with: they all go
        wb = sim.world.b
        heads = len(ppl) + 1
        water_days = (float(wb["water"][b]) + sum(float(H.water[q]) for q in ppl) + float(H.water[i])) / heads
        food_days = (float(wb["food"][b]) + sum(float(H.food[q]) for q in ppl) + float(H.food[i])) / heads
        what = "water" if (not sim.has_water(b) and water_days < food_days) else "food"
        if (b, what) in sim.intents.busy:
            H.action[i] = A_STAY             # someone is already out for it
            return True
        if what == "water":
            src = sim.find_supplies(i, water=True)
            if src < 0 or src == b:
                return False
        sim.intents.open(i, what, b, src, ppl, left=water_days if what == "water" else food_days)
        return True

    # ------------------------------------------------------------ travel
    def travel(self, i: int, dest_b: int, exit_idx: int = -1, dest_xy=None, drive_ok: bool = True,
               prefer_night_walk: bool = False, alone: bool = False) -> None:
        sim = self.sim
        H = sim.H
        wb = sim.world.b
        tr = sim.traffic
        if dest_b < 0 and exit_idx < 0 and dest_xy is None:
            return
        if dest_b >= 0 and dest_b == H.b[i] and H.mode[i] == M_INSIDE:
            H.moving[i] = False
            return
        if exit_idx >= 0:
            w = sim.world
            n = int(w.exits[exit_idx]["node"])
            tx, ty = float(w.node_x[n]), float(w.node_y[n])
        elif dest_xy is not None:
            tx, ty = dest_xy
        else:
            tx, ty = float(wb["x"][dest_b]), float(wb["y"][dest_b])
        dist = math.hypot(tx - H.x[i], ty - H.y[i])
        # already in a car: change where it is going
        if H.mode[i] == M_VEHICLE:
            v = int(H.veh[i])
            sim.V.dest_b[v] = dest_b if dest_b >= 0 else -1
            sim.V.dest_exit[v] = exit_idx
            if dest_b < 0 and exit_idx < 0:
                sim.V.dest_b[v] = int(sim.world.b_tree.query((tx, ty))[1])
            tr.reroute(v)
            H.moving[i] = True
            return
        followers = [] if alone else sim.followers_here(i)
        g = sim.social.groups.get(int(H.group[i])) if H.group[i] >= 0 else None
        no_engines = g is not None and g.no_engines
        island_trip = (dest_b >= 0 and wb["island"][dest_b]) or (H.b[i] >= 0 and wb["island"][H.b[i]])
        # just left a car in a jam: walk for a while rather than drive into the next one
        recent_jam = sim.tick - int(self.abandon_tick[i]) < sim.ticks_per_day // 2
        if H.mode[i] == M_INSIDE and drive_ok and not no_engines and not island_trip and dist > 1500 \
                and not recent_jam and not (prefer_night_walk and H.knows_sound_rule[i]):
            v = tr.parked_vehicle(int(H.b[i]), i)
            if v is not None and H.age[i] >= 15:
                people = [i] + followers
                if tr.depart(v, people, dest_b=dest_b if dest_b >= 0 else (-1 if exit_idx >= 0 else int(sim.world.b_tree.query((tx, ty))[1])),
                             dest_exit=exit_idx):
                    sim.log.ev("drive", a=i, v=int(v), to=dest_b if dest_b >= 0 else None, exit=exit_idx if exit_idx >= 0 else None,
                               n=len(people))
                    left = [f for f in followers if f not in sim.V.occ.get(v, [])]
                    for f in left:     # no seat: they walk
                        self._walk(f, tx, ty, dest_b, exit_idx, [])
                    return
        self._walk(i, tx, ty, dest_b, exit_idx, followers)

    def _walk(self, i, tx, ty, dest_b, exit_idx, followers) -> None:
        sim = self.sim
        H = sim.H
        wb = sim.world.b
        w = sim.world
        if H.mode[i] == M_INSIDE:
            if not self.exit_building(i):
                return
            for f in followers:
                if H.alive[f] and H.mode[f] == M_INSIDE:
                    self.exit_building(f)
        x0, y0 = float(H.x[i]), float(H.y[i])
        pts: list[tuple[float, float]] = []
        boat_idx = -1
        src_island = H.b[i] >= 0 and wb["island"][H.b[i]] or w.water_at(x0, y0) or self._on_island(x0, y0)
        dst_island = dest_b >= 0 and bool(wb["island"][dest_b])
        marina = w.pois.get("marina", -1)
        if src_island and not dst_island and marina >= 0:
            pts.append((float(wb["x"][marina]), float(wb["y"][marina])))
            boat_idx = 0
            x0, y0 = pts[-1]
        if dst_island and marina >= 0:
            pts += self._land_route(x0, y0, float(wb["x"][marina]), float(wb["y"][marina]))
            boat_idx = len(pts)
            pts.append((tx, ty))
        else:
            act = int(H.action[i])
            cross = act == A_FLEE or (act == A_GO_RURAL and bool(H.knows_sound_rule[i]))
            pts += self._land_route(x0, y0, tx, ty, cross_country=cross)
        if not pts:
            pts = [(tx, ty)]
        H.path[i] = deque(pts)
        if boat_idx >= 0:
            self.boat_leg[i] = boat_idx
        else:
            self.boat_leg.pop(i, None)
        H.dest_x[i], H.dest_y[i] = pts[0]
        H.target_b[i] = dest_b
        H.mode[i] = M_WALK
        H.moving[i] = True
        H.b[i] = -1
        self.exit_target = getattr(self, "exit_target", {})
        self.exit_target[i] = exit_idx
        speed = sim.walk_speed(i)
        for f in followers:
            if H.alive[f]:
                self.tow[f] = i
                H.mode[f] = M_WALK
                H.b[f] = -1
                H.moving[f] = True
                speed = min(speed, sim.walk_speed(f))
        H.speed[i] = speed

    def _on_island(self, x, y) -> bool:
        lk = self.sim.world.lake
        return math.hypot(x - lk.get("island_x", -1e9), y - lk.get("island_y", -1e9)) < 260

    def _land_route(self, x0, y0, x1, y1, cross_country: bool = False, drive: bool = False) -> list:
        """Waypoints from (x0, y0) to (x1, y1).

        People walk the streets in and between towns. Out in the country they
        keep to the roads too, unless the road wanders well out of the way. They
        cut straight across country for short hops, or by choice (running from
        the dead, slipping away to the farms) -- and never through water."""
        sim = self.sim
        w = sim.world
        d = math.hypot(x1 - x0, y1 - y0)
        wet = w.line_crosses_water(x0, y0, x1, y1)
        a = b = -1
        if not wet and not drive:
            in_town = sim.town_at(x0, y0) >= 0 or sim.town_at(x1, y1) >= 0
            if d < 250 or cross_country:
                return [(x1, y1)]
            walk = self._walk_roads(x0, y0, x1, y1)
            if walk is None:
                return [(x1, y1)]
            pts, road = walk
            if not in_town:
                hc = sim.cfg.humans
                detour = float(hc.get("country_road_detour", 0.0))
                if detour <= 0 or d < float(hc.get("country_short_m", 400)) or not road < detour * d:
                    return [(x1, y1)]
            return pts
        if a < 0:
            a, b = w.nearest_node(x0, y0), w.nearest_node(x1, y1)
        nodes = sim.router.path(a, b, drive=drive)
        if nodes is None:
            return [(x1, y1)]
        pts = [(float(w.node_x[n]), float(w.node_y[n])) for n in nodes]
        pts.append((x1, y1))
        return pts

    def _walk_roads(self, x0, y0, x1, y1):
        """On foot by the roads: step onto the nearest road, follow it, step off by the
        destination. Returns (waypoints, length in metres), or None if no road joins them."""
        sim = self.sim
        w = sim.world
        e0, p0x, p0y, t0 = w.nearest_road_point(x0, y0)
        e1, p1x, p1y, t1 = w.nearest_road_point(x1, y1)
        on = math.hypot(p0x - x0, p0y - y0)
        off = math.hypot(x1 - p1x, y1 - p1y)
        u0, v0, u1, v1 = int(w.e_u[e0]), int(w.e_v[e0]), int(w.e_u[e1]), int(w.e_v[e1])
        if {u0, v0} == {u1, v1}:                  # the same stretch of road
            return [(p0x, p0y), (p1x, p1y), (x1, y1)], on + math.hypot(p1x - p0x, p1y - p0y) + off
        L0, L1 = float(w.e_len[e0]), float(w.e_len[e1])
        best = None
        for n, a0 in ((u0, t0 * L0), (v0, (1 - t0) * L0)):
            for m, a1 in ((u1, t1 * L1), (v1, (1 - t1) * L1)):
                dist = a0 + sim.router.distance(n, m, drive=False) + a1
                if best is None or dist < best[0]:
                    best = (dist, n, m)
        if best is None or not math.isfinite(best[0]) or best[0] >= sim.router.BLOCKED_COST:
            return None
        nodes = sim.router.path(best[1], best[2], drive=False)
        if nodes is None:
            return None
        pts = [(p0x, p0y)] + [(float(w.node_x[n]), float(w.node_y[n])) for n in nodes] + [(p1x, p1y), (x1, y1)]
        return pts, on + best[0] + off

    def exit_building(self, i: int) -> bool:
        """Leave the building on foot. Zombies inside or outside may be in the way."""
        sim = self.sim
        H, Z = sim.H, sim.Z
        b = int(H.b[i])
        if b < 0:
            return True
        wb = sim.world.b
        if wb["type"][b] == B_BUNKER:
            parent = int(wb["parent"][b])
            sim.move_inside(i, parent, 0)
            b = parent
        fl = int(H.floor[i])
        knows = H.work[i] == b or H.home[i] == b
        attackers = np.zeros(0, np.int64)
        if sim.z_in_b[b] > 0:
            zs = sim.zombies_in(b)
            on_path = zs[Z.floor[zs] <= fl] if not knows else zs[Z.floor[zs] == fl]
            if knows and fl > 0 and int(wb["floors"][b]) > 1:
                on_path = on_path[: max(0, len(on_path) // 3)]   # the back stairwell
            attackers = on_path[:6]
            sim.b_open[b] = True
        press = sim.b_pressure[b]
        if press > 0:
            pz = sim.pressing_at(b)
            k = int(min(len(pz), max(1, press // (8 if sim.is_night else 4)), 6))
            if sim.stealth.on:
                pz = sim.stealth.at_the_door(i, pz, k, knows)
                k = len(pz)
            elif H.knows_sound_rule[i] or knows:
                k = k // 2
            attackers = np.concatenate([attackers, pz[:k]]) if k else attackers
        H.b[i] = -1
        H.mode[i] = M_WALK
        H.floor[i] = 0
        H.x[i] = wb["x"][b] + sim.rng.uniform(-15, 15)
        H.y[i] = wb["y"][b] + sim.rng.uniform(-15, 15)
        sim.b_occ[b] -= 1
        sim.occ_dirty = True
        if len(attackers):
            from .combat import resolve
            resolve(sim, i, attackers, indoors=True)
        return bool(H.alive[i])

    # ------------------------------------------------------------ walking (vectorized)
    def _slowest(self) -> None:
        """With the dead close, a leader walking at a slow follower's pace waits for them or leaves them."""
        sim = self.sim
        H = sim.H
        f = np.flatnonzero(H.alive & (self.tow >= 0))
        if len(f) == 0:
            return
        L = self.tow[f]
        under = (sim.threat[L] >= 1.0) & (H.mode[L] == M_WALK)
        if not under.any():
            return
        chose = self.__dict__.setdefault("_chose", {})
        left = set()
        # one choice per leader: everyone too slow to keep up, left or waited for together
        slow_by: dict[int, list] = {}
        for fi, Li in zip(f[under].tolist(), L[under].tolist()):
            last = chose.get((Li, fi))
            if last is not None and sim.tick - last < sim.ticks_per_day:
                continue
            own, fs = sim.walk_speed(Li), sim.walk_speed(fi)
            if fs >= 0.8 * own:
                continue
            chose[(Li, fi)] = sim.tick
            slow_by.setdefault(Li, []).append((fi, fs / own))
        for Li, slow in slow_by.items():
            slow.sort(key=lambda t: t[1])
            who = [fi for fi, _ in slow]
            s = sim.intents.sacrifice(Li, who)
            if sim.rng.random() < float(np.clip((5.5 - s) / 8.0, 0.0, 0.6)):
                for fi in who:
                    self.tow[fi] = -1
                    H.moving[fi] = False
                    H.decide_now[fi] = True
                    sim.intents.left_out(fi, Li, "left them behind")
                    sim.social.adjust(fi, Li, -3.0, "left me behind")
                sim.log.ev("left_behind", a=Li, b=who[0], also=who[1:] or None, slow=round(slow[0][1], 2))
                left.add(Li)
            else:
                waited = [fi for fi, r in slow if r < 0.65]
                if waited:
                    sim.log.ev("waited_for", a=Li, b=waited[0], also=waited[1:] or None, slow=round(slow[0][1], 2))
        for Li in left:
            rest = np.flatnonzero(self.tow == Li)
            H.speed[Li] = min([sim.walk_speed(Li)] + [sim.walk_speed(int(q)) for q in rest])

    def tick_walkers(self) -> None:
        sim = self.sim
        H = sim.H
        dt = sim.dt_s
        if sim.tick % 3 == 0:
            self._slowest()
        walk = np.flatnonzero(H.alive & (H.mode == M_WALK) & H.moving & (self.tow < 0))
        bends = sim.snap.bends
        if len(walk):
            if sim.stealth.on:
                walk0, x0, y0 = walk.copy(), H.x[walk].copy(), H.y[walk].copy()
            spd = np.where(H.speed[walk] > 0, H.speed[walk], 1.0)
            if sim.is_night:
                spd = spd * 0.8
            remaining = spd * dt
            for _ in range(10):
                if len(walk) == 0:
                    break
                dx = H.dest_x[walk] - H.x[walk]
                dy = H.dest_y[walk] - H.y[walk]
                d = np.hypot(dx, dy) + 1e-6
                st = np.minimum(d, remaining)
                H.x[walk] += dx / d * st
                H.y[walk] += dy / d * st
                H.dist[walk] += st
                remaining = remaining - st
                reached = (d - st) < 1.0
                if not reached.any():
                    break
                nxt_walk, nxt_rem = [], []
                for k in np.flatnonzero(reached):
                    i = int(walk[k])
                    if bends is not None:
                        sim.snap.bend((i,), H.dest_x[i], H.dest_y[i])
                    if self._next_waypoint(i):
                        nxt_walk.append(i)
                        nxt_rem.append(remaining[k])
                walk = np.array(nxt_walk, np.int64)
                remaining = np.array(nxt_rem, np.float32)
            if sim.stealth.on:
                sim.stealth.stop_at_hordes(walk0, x0, y0)
        # followers walk with their leader
        f = np.flatnonzero(H.alive & (self.tow >= 0))
        if len(f):
            L = self.tow[f]
            ok = H.alive[L] & ((H.mode[L] == M_WALK) | (H.mode[L] == M_INSIDE))
            for k in np.flatnonzero(~ok):
                i = int(f[k])
                self.tow[i] = -1
                H.moving[i] = False
                H.decide_now[i] = True
            f, L = f[ok], L[ok]
            walking = H.mode[L] == M_WALK
            fw, lw = f[walking], L[walking]
            H.x[fw] = H.x[lw] + sim.rng.uniform(-4, 4, len(fw)).astype(np.float32)
            H.y[fw] = H.y[lw] + sim.rng.uniform(-4, 4, len(fw)).astype(np.float32)
            H.dist[fw] += H.speed[lw] * dt * 0.5
            if bends:
                for fi, li in zip(fw.tolist(), lw.tolist()):
                    if li in bends:
                        bends[fi] = list(bends[li])     # they walk the leader's way
            for i, l in zip(f[~walking], L[~walking]):
                self.tow[i] = -1
                H.moving[i] = False
                if H.mode[i] == M_WALK:
                    sim.arrive_at_building(int(i), int(H.b[l]))

    def _next_waypoint(self, i: int) -> bool:
        """Reached a waypoint. Returns True if there is another to walk to."""
        sim = self.sim
        H = sim.H
        p = H.path.get(i)
        if p:
            p.popleft()
            bl = self.boat_leg.get(i)
            if bl is not None:
                self.boat_leg[i] = bl - 1
        if p:
            if self.boat_leg.get(i) == 0:
                # crossing the lake: needs a boat where we are
                if not sim.take_boat(i):
                    H.moving[i] = False
                    H.path.pop(i, None)
                    H.decide_now[i] = True
                    return False
            H.dest_x[i], H.dest_y[i] = p[0]
            return True
        H.path.pop(i, None)
        H.moving[i] = False
        ex = getattr(self, "exit_target", {}).pop(i, -1)
        tb = int(H.target_b[i])
        if self.commute[i]:
            self.commute[i] = False
            if tb >= 0:
                sim.move_inside(i, tb, 0)
            return False
        if ex >= 0:
            sim.reach_county_line(i, ex)
        elif tb >= 0:
            sim.arrive_at_building(i, tb)
        else:
            H.decide_now[i] = True
        return False

    # ------------------------------------------------------------ specific actions
    def _flee(self, i: int) -> None:
        sim = self.sim
        H = sim.H
        wb = sim.world.b
        b = int(H.b[i])
        if b >= 0 and int(wb["floors"][b]) > 1 and H.floor[i] > 0 and H.nerve_eff(i) < 3.5 and sim.z_in_b[b] > 0:
            # panicked: run for the lifts, which open in the lobby
            sim.move_inside(i, b, 0)
            sim.log.ev("lifts", a=i, bld=b)
            return
        # keep running for the same door while it still looks safe: re-picking every few minutes
        # as the dead shift sends a runner back and forth between two houses
        keep = int(self.flee_to[i])
        if keep >= 0 and keep != b and sim.tick - int(self.flee_set[i]) < 24 and sim.shelter_ok(i, keep):
            dest = keep
        else:
            dest = sim.nearest_shelter(i, away=True)
            self.flee_to[i] = dest
            self.flee_set[i] = sim.tick
        if dest >= 0:
            self.travel(i, dest, drive_ok=b >= 0 and sim.z_in_b[b] == 0)
        elif H.mode[i] == M_WALK:
            # no door to run for: straight away from them (the way they were already running, if that still is)
            x, y = float(H.x[i]), float(H.y[i])
            cen = sim.zombie_centroid(x, y, 600)
            if cen is not None:
                ang = math.atan2(y - cen[1], x - cen[0]) + float(sim.rng.normal(0, 0.3))
            elif H.moving[i] and (H.dest_x[i] != x or H.dest_y[i] != y):
                ang = math.atan2(float(H.dest_y[i]) - y, float(H.dest_x[i]) - x)
            else:
                ang = sim.rng.uniform(0, 2 * math.pi)
            self.travel(i, -1, dest_xy=(x + 400 * math.cos(ang), y + 400 * math.sin(ang)))

    def _help(self, i: int) -> None:
        sim = self.sim
        H = sim.H
        vuln = sim.vulnerable_nearby(i)[:14]
        self.last_help[i] = sim.tick
        if not vuln:
            self._flee(i)
            return
        g = sim.social.new_group("band", i, vuln, base_b=int(H.b[i]), name=f"led out by {H.name(i)}")
        for v in vuln:
            H.aware[v] = True
            sim.social.adjust(v, i, 1.5, "led us out")
            if H.b[v] != H.b[i]:
                continue
            H.floor[v] = H.floor[i]
        sim.log.ev("help", a=i, bld=int(H.b[i]), people=list(map(int, vuln)), g=g.gid)
        getattr(sim, "_unanswered", {}).pop(int(H.b[i]), None)     # someone came: the radio was heard
        self.band_origin = getattr(self, "band_origin", {})
        self.band_origin[g.gid] = int(H.b[i])
        self._flee(i)

    def _lure(self, i: int) -> None:
        sim = self.sim
        H, Z = sim.H, sim.Z
        b = int(H.b[i])
        x, y = float(H.x[i]), float(H.y[i])
        # throw the noise away from where they are coming from
        near = sim.zombie_centroid(x, y, 600)
        if near is None:
            ang = sim.rng.uniform(0, 2 * math.pi)
        else:
            ang = math.atan2(y - near[1], x - near[0]) + sim.rng.normal(0, 0.6) + math.pi / 2 * sim.rng.choice([-1, 1])
        lx, ly = x + 380 * math.cos(ang), y + 380 * math.sin(ang)
        r, loud = sim.cfg.sound.tin_cans
        sim.sound.emit(lx, ly, r, loud, sim.SND["tin_cans"])
        sim.note_noise("tin_cans", lx, ly, i, b)
        sim.pending_lures.append((lx, ly))
        sim.log.ev("lure", a=i, bld=b, x=round(lx), y=round(ly))
        H.next_decide[i] = sim.tick + 2

    def _bunker(self, i: int, bunker: int) -> None:
        sim = self.sim
        H = sim.H
        if bunker < 0:
            return
        parent = int(sim.world.b["parent"][bunker])
        if H.b[i] != parent or sim.zombies_on_floor(parent, 0) > 0:
            H.decide_now[i] = True
            return
        sim.move_inside(i, bunker, 0)
        for f in sim.followers_here(i):
            sim.move_inside(f, bunker, 0)
        sim.log.ev("bunker", a=i, bld=bunker)

    def _abandon(self, i: int) -> None:
        sim = self.sim
        H = sim.H
        v = int(H.veh[i])
        if v < 0:
            return
        occ = list(sim.V.occ.get(v, []))
        for p in occ:
            sim.traffic.leave_vehicle(p, v)
            self.abandon_tick[p] = sim.tick
        sim.log.ev("abandon_car", a=i, v=v, n=len(occ), x=round(float(H.x[i])), y=round(float(H.y[i])))
        followers = [p for p in occ if p != i and H.alive[p]]
        for f in followers:
            if H.group[f] >= 0 and H.group[f] == H.group[i]:
                self.tow[f] = i
            else:
                H.decide_now[f] = True
        dest = sim.nearest_shelter(i, away=True)
        if dest >= 0:
            self._walk(i, float(sim.world.b["x"][dest]), float(sim.world.b["y"][dest]), dest, -1, [])
            for f in followers:
                if self.tow[f] == i:
                    H.mode[f] = M_WALK
                    H.moving[f] = True
        H.decide_now[i] = False

    def _confess(self, i: int) -> None:
        sim = self.sim
        H = sim.H
        g = sim.social.groups.get(int(H.group[i]))
        if g is None:
            self.start(i, A_ISOLATE)
            return
        # said once: the secret is out, and the group's answer stands
        self.confessed[i] = True
        self.concealed[i] = False
        L = g.leader if g.leader != i else max((m for m in g.members if m != i), key=lambda m: float(H.leadership[m]), default=i)
        sim.log.ev("confess", a=i, b=L, g=g.gid)
        if L == i or float(H.compassion[L]) >= 4.5 or sim.social.get(L, i) >= 6:
            for m in g.members:
                if m != i:
                    sim.social.adjust(m, i, 1.0, "told us")
            if H.mode[i] == M_INSIDE and H.b[i] >= 0:
                self.lock_away(i, L)
            else:
                # in a car or on foot there is no door to lock: it waits for the next building
                self.lock_on_arrival[i] = True
                H.action[i] = A_FOLLOW if g.leader != i else A_STAY
        else:
            sim.social.leave(i, why="sent away after a bite")
            sim.log.ev("exiled", a=i, b=L)
            if H.mode[i] == M_INSIDE:
                dest = sim.nearest_shelter(i, away=True)
                if dest >= 0:
                    self.travel(i, dest)
            H.action[i] = A_STAY

    def lock_away(self, i: int, by: int) -> None:
        """Shut a bitten person in a room of the building they are in."""
        sim = self.sim
        H = sim.H
        self.lock_on_arrival[i] = False
        if self.isolated[i]:
            return
        self.isolated[i] = True
        H.action[i] = A_ISOLATE
        sim.log.ev("locked_away", a=i, b=by, bld=int(H.b[i]),
                   room=sim.interiors.lock_room(int(H.b[i]), int(H.floor[i])) if sim.interiors.on else None)

    # ------------------------------------------------------------ ongoing effects
    def tick_ongoing(self) -> None:
        sim = self.sim
        H = sim.H
        wb = sim.world.b
        act = H.action
        busy = np.flatnonzero(H.alive & (H.mode == M_INSIDE) & np.isin(act, (A_FIGHT, A_FORTIFY, A_FORAGE, A_HARVEST, A_GUARD)))
        for i in busy:
            i = int(i)
            a = int(act[i])
            b = int(H.b[i])
            if a == A_FIGHT:
                self._shoot_from_building(i, b)
            elif a == A_FORTIFY:
                hp_max = float(wb["hp"][b]) * 2.5
                if sim.b_hp[b] < hp_max and sim.tick < self.until[i]:
                    sim.b_hp[b] = min(hp_max, sim.b_hp[b] + 1.2 + 0.25 * float(H.mechanic[i]) + 0.1 * float(H.fitness[i]))
                    r, loud = sim.cfg.sound.hammering
                    sim.sound.emit(wb["x"][b], wb["y"][b], r, loud, sim.SND["hammering"], b)
                    if sim.tick % 6 == 0:
                        sim.note_noise("hammering", wb["x"][b], wb["y"][b], i, b)
                    sim.b_noise_tick[b] = sim.tick
                else:
                    H.action[i] = A_STAY
            elif a == A_FORAGE:
                if sim.tick < self.until[i] and not sim.is_night:
                    y = 0.010 * (float(H.survival[i]) + float(H.farming[i])) / 2
                    if wb["type"][b] == B_HOUSE and not (wb["lakeside"][b] or wb["island"][b]):
                        y *= float(sim.cfg.humans.get("forage_house", 0.0))   # a garden, hens, a deer stand: less than a farm
                    wb["food"][b] += y
                    sim.forage_total += y
                elif sim.tick >= self.until[i]:
                    H.action[i] = A_STAY
                    H.farming[i] = min(10.0, float(H.farming[i]) + 0.03)
            elif a == A_HARVEST:
                if sim.tick < self.until[i] and wb["crop"][b] > 0:
                    take = min(float(wb["crop"][b]), float(wb["crop"][b]) / max(1, self.until[i] - sim.tick) + 1)
                    wb["crop"][b] -= take
                    wb["food"][b] += take
                    r, loud = sim.cfg.sound.combine
                    sim.sound.emit(wb["x"][b] + 150, wb["y"][b] + 100, r, loud, sim.SND["combine"], b)
                    sim.b_noise_tick[b] = sim.tick
                else:
                    H.action[i] = A_STAY
                    sim.log.ev("harvest_end", a=i, bld=b, food=round(float(wb["food"][b])))
        # deputies at a roadblock are outdoors
        guards = np.flatnonzero(H.alive & (act == A_GUARD) & (H.mode == M_WALK) & ~H.moving)
        sim.update_roadblocks(guards)

    def _street_dead(self, i: int, b: int, reach: float) -> list:
        """The dead out in the open within `reach` of the building, not at its walls: (z, metres), nearest first."""
        sim = self.sim
        Z = sim.Z
        zi = getattr(self, "_zi", None)
        if zi is None or zi[0] != sim.tick:
            from .combat import ZombieIndex
            zi = self._zi = (sim.tick, ZombieIndex(sim))
        bx, by_ = float(sim.world.b["x"][b]), float(sim.world.b["y"][b])
        near = zi[1].near(bx, by_)
        if not len(near):
            return []
        near = near[Z.alive[near] & ~((Z.state[near] == Z_PRESS) & (Z.tb[near] == b))]
        d = np.hypot(Z.x[near] - bx, Z.y[near] - by_)
        keep = d <= reach
        near, d = near[keep], d[keep]
        o = np.argsort(d, kind="stable")
        return [(int(z), float(dd)) for z, dd in zip(near[o], d[o])]

    def _shoot_from_building(self, i: int, b: int) -> None:
        sim = self.sim
        H, Z = sim.H, sim.Z
        if H.ammo[i] <= 0 or H.gun[i] == 0:
            if sim.b_ammo_take(b, i):
                return
            H.action[i] = A_STAY
            H.decide_now[i] = True
            return
        if sim.b_pressure[b] <= 0:
            return
        wc = sim.cfg.get("window") or {}
        every = int(wc.get("every_ticks", 1))
        if every > 1 and sim.tick - int(self.window_tick[i]) < every:
            return                                 # still reloading, or waiting for a clear shot
        pz = sim.pressing_at(b)
        if len(pz) == 0:
            return
        per_floor = int(wc.get("per_floor", 0))
        if per_floor > 0:                          # only so many windows to shoot from
            t0, nb = self._win_count.get(b, (-1, 0))
            nb = nb if t0 == sim.tick else 0
            if nb >= per_floor * max(1, int(sim.world.b["floors"][b])):
                return
            self._win_count[b] = (sim.tick, nb + 1)
        # from a window, braced: rounds of fire out of what's in the magazine, at the ones on the walls
        # (right below: as good as point blank), then the ones out on the street (window.street_m), where
        # the range, the light and a clear line all count
        from .combat import Target, strike, put_down
        A = sim.arms
        w = A.gun(int(H.gun[i]))
        if w is None:
            return
        self.window_tick[i] = sim.tick
        fa = float(H.firearm[i])
        tough = float(sim.cfg.encounter.get("zombie_toughness", 1.0))
        shots = min(int(H.ammo[i]), (w.shots + (int(fa // w.per_skill) if w.per_skill > 0 else 0)) * int(wc.get("rounds", 2)),
                    w.mag or 999)
        night = 0.6 if sim.is_night else 1.0
        limbs = 1.0 - 0.3 * sim.wounds.limbs_out(i)[0]
        hm, am = A.steady(H, i) if A.nerves else (1.0, 1.0)
        p_wall = A.to_hit(w, fa, 10.0) * night * limbs * hm
        aim_wall = A.aim(w, fa, 1.0, 10.0, sim.is_night) * am
        rng = sim.rng
        dead, by = [], {}
        tg = {}
        order = [int(z) for z in pz]
        rng.shuffle(order)
        dist = {}
        street_m = float(wc.get("street_m", 0.0))
        if street_m > 0:
            reach = min(street_m, float(wc.get("night_m", 40.0)) if sim.is_night else street_m, w.max_m)
            far = self._street_dead(i, b, reach)
            dist = dict(far)
            order += [z for z, _d in far]
        x, y = float(H.x[i]), float(H.y[i])
        eye = None
        k = 0
        left = shots
        while left > 0:
            while k < len(order) and order[k] in dead:
                k += 1
            if k >= len(order):
                break
            z = order[k]
            d = dist.get(z)
            if d is not None and z not in tg:
                # out on the street: is there a line on it from this window?
                if eye is None:
                    from .sight import EYE_M, eye_height
                    eye = eye_height(sim, i)
                h1 = 0.5 if Z.crawl[z] else EYE_M
                if rng.random() >= sim.watch.sight.p_clear(x, y, eye, float(Z.x[z]), float(Z.y[z]), h1):
                    k += 1
                    continue
            left -= 1
            H.ammo[i] -= 1
            sim.fired("window")
            if d is None:
                p_hit, aim, pen = p_wall, aim_wall, w.pen
            else:
                p_hit = A.to_hit(w, fa, d) * night * limbs * hm
                aim, pen = A.aim(w, fa, 1.0, d, sim.is_night) * am, A.pen_at(w, d)
            if rng.random() >= p_hit:
                continue
            t = tg.get(z) or tg.setdefault(z, Target(sim, z, tough))
            dn, _st, crip, thr = strike(sim, t, w, aim, pen)
            if thr:
                by.setdefault(z, []).append(i)
            if crip and not Z.crawl[z]:
                Z.crawl[z] = True
            if dn:
                dead.append(z)
        sim.gunshot(float(H.x[i]), float(H.y[i]), b, who=i)
        kills = len(dead)
        if kills:
            put_down(sim, dead, by, [i], b)
            H.kills[i] += kills
            H.recent_kills[i] += kills
            sim.on_zombies_destroyed(i, np.array(dead))
            H.firearm[i] = min(10.0, float(H.firearm[i]) + 0.002 * kills)
