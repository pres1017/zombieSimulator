"""Vehicles on the road graph.

Each directed edge holds a queue of vehicles ordered front to back. A vehicle
can only move up to the one ahead of it, and can only leave the edge if the
next edge has room, is not blocked by a crash, and the per-tick flow limit is
not used up. That is enough for a single crash on the interstate to back up
thousands of cars, and for every one of those idling engines to be heard.
"""
from __future__ import annotations

import math
from collections import deque

import numpy as np

from .constants import (M_INSIDE, M_VEHICLE, V_ABANDONED, V_CRASHED, V_EXITED, V_MOVING,
                        V_OFFROAD, V_PARKED, V_PICKUP, V_SEMI, V_STUCK, D_CRASH)

SEATS = {0: 5, 1: 3, 2: 2}
TANK = {0: 45.0, 1: 70.0, 2: 450.0}
BURN_KM = {0: 0.08, 1: 0.12, 2: 0.35}
BURN_IDLE_H = {0: 0.8, 1: 1.1, 2: 2.5}
CAR_LEN = 7.5
FLOW_PER_LANE_TICK = 140


class Vehicles:
    def __init__(self, specs, world, rng):
        n = len(specs)
        self.n = n
        self.kind = np.array([s[0] for s in specs], np.int8)
        self.b = np.array([s[1] for s in specs], np.int32)
        self.hh = np.array([s[2] for s in specs], np.int32)
        self.owner = np.array([s[3] for s in specs], np.int32)
        self.x = world.b["x"][self.b].astype(np.float32) + rng.uniform(-8, 8, n).astype(np.float32)
        self.y = world.b["y"][self.b].astype(np.float32) + rng.uniform(-8, 8, n).astype(np.float32)
        self.state = np.full(n, V_PARKED, np.int8)
        self.edge = np.full(n, -1, np.int32)
        self.off = np.zeros(n, np.float32)
        self.fuel = np.array([TANK[int(k)] * rng.uniform(0.25, 1.0) for k in self.kind], np.float32)
        self.engine = np.zeros(n, bool)
        self.speed = np.zeros(n, np.float32)
        self.stuck = np.zeros(n, np.int32)
        self.dest_b = np.full(n, -1, np.int32)
        self.dest_exit = np.full(n, -1, np.int32)
        self.ox = np.zeros(n, np.float32)
        self.oy = np.zeros(n, np.float32)
        self.route: dict[int, deque] = {}
        self.occ: dict[int, list[int]] = {}
        self.parked_at: dict[int, list[int]] = {}
        for v in range(n):
            self.parked_at.setdefault(int(self.b[v]), []).append(v)
        self.horn = np.zeros(n, bool)

    def seats(self, v: int) -> int:
        return SEATS[int(self.kind[v])]


class Traffic:
    def __init__(self, sim):
        self.sim = sim
        w = sim.world
        self.w = w
        self.V = sim.V
        self.q: dict[int, deque] = {}
        self.cap = np.maximum(2, (w.e_len * w.e_lanes * sim.cfg.traffic.jam_density_veh_per_m)).astype(np.int32)
        self.blocked = np.zeros(w.n_edges, bool)        # crash or wreck
        self.roadblock = np.zeros(w.n_edges, bool)      # deputies inspecting
        self.flow_used = np.zeros(w.n_edges, np.int32)
        self.exit_nodes = {int(e["node"]): k for k, e in enumerate(w.exits)}
        self.cordon = False
        self.exited = 0
        self.active: set[int] = set()

    # ------------------------------------------------------------ helpers
    def pos_on_edge(self, e: int, off: float):
        w = self.w
        u, v = int(w.e_u[e]), int(w.e_v[e])
        L = float(w.e_len[e])
        t = min(1.0, max(0.0, off / L))
        return (w.node_x[u] + (w.node_x[v] - w.node_x[u]) * t, w.node_y[u] + (w.node_y[v] - w.node_y[u]) * t)

    def nodes_to_edges(self, nodes):
        eo = self.w.edge_of
        return deque(eo[(a, b)] for a, b in zip(nodes[:-1], nodes[1:]))

    def parked_vehicle(self, b: int, person: int):
        """A usable vehicle parked at building b, preferring one the person's household owns."""
        V = self.V
        best = None
        for v in self.V.parked_at.get(b, []):
            if V.state[v] != V_PARKED or V.fuel[v] < 2:
                continue
            if V.hh[v] == self.sim.H.hh[person] or V.owner[v] == person:
                return v
            if best is None:
                best = v
        return best

    # ------------------------------------------------------------ starting a trip
    def depart(self, v: int, people: list[int], dest_b: int = -1, dest_exit: int = -1) -> bool:
        sim, V, w = self.sim, self.V, self.w
        H = sim.H
        start_b = int(V.b[v])
        src = int(w.b["node"][start_b])
        if dest_exit >= 0:
            dn = int(w.exits[dest_exit]["node"])
        else:
            dn = int(w.b["node"][dest_b])
        nodes = sim.router.path(src, dn, drive=True)
        if nodes is None:
            return False
        lst = V.parked_at.get(start_b)
        if lst and v in lst:
            lst.remove(v)
        V.route[v] = self.nodes_to_edges(nodes)
        V.dest_b[v] = dest_b
        V.dest_exit[v] = dest_exit
        V.state[v] = V_MOVING
        V.engine[v] = True
        V.edge[v] = -1
        V.b[v] = -1
        V.stuck[v] = 0
        seats = V.seats(v)
        occ = list(people[:seats])
        V.occ[v] = occ
        for p in occ:
            H.mode[p] = M_VEHICLE
            H.veh[p] = v
            H.b[p] = -1
            H.floor[p] = 0
            H.moving[p] = True
        self.active.add(v)
        if not V.route[v]:
            self._arrive(v)
        return True

    def reroute(self, v: int) -> bool:
        """Find a new way from the current edge end to the destination."""
        sim, V, w = self.sim, self.V, self.w
        e = int(V.edge[v])
        if e < 0:
            return False
        here = int(w.e_v[e])
        dn = int(w.exits[V.dest_exit[v]]["node"]) if V.dest_exit[v] >= 0 else int(w.b["node"][V.dest_b[v]])
        nodes = sim.router.path(here, dn, drive=True)
        if nodes is None:
            return False
        V.route[v] = self.nodes_to_edges(nodes)
        return True

    # ------------------------------------------------------------ per tick
    def step(self) -> None:
        sim, V, w = self.sim, self.V, self.w
        dt = sim.dt_s
        self.flow_used[:] = 0
        if not self.active:
            return
        rng = sim.rng
        tcfg = sim.cfg.traffic
        moved = set()
        panic = 1.0 + 3.0 * float(sim.panic_level)
        # vehicles that have not yet entered the network
        for v in sorted(self.active):
            if V.state[v] == V_MOVING and V.edge[v] < 0:
                self._enter_network(v)
            elif V.state[v] == V_OFFROAD:
                self._offroad_step(v, dt)
        # process each edge that has a car still trying to move, front-to-back
        live_edges = sorted({int(V.edge[v]) for v in self.active if V.state[v] == V_MOVING and V.edge[v] >= 0})
        for e in live_edges:
            qe = self.q[e]
            if not qe:
                continue
            L = float(w.e_len[e])
            dens = len(qe) / self.cap[e]
            spd = float(w.e_speed[e]) * max(0.06, 1.0 - dens * dens)
            limit_ahead = None
            for k, v in enumerate(list(qe)):
                if v in moved:
                    limit_ahead = float(V.off[v]) - CAR_LEN
                    continue
                st = V.state[v]
                if st != V_MOVING:
                    limit_ahead = float(V.off[v]) - CAR_LEN
                    V.speed[v] = 0.0
                    continue
                end = L if limit_ahead is None else limit_ahead
                old = float(V.off[v])
                vs = min(spd, 1.4) if V.horn[v] else spd     # a decoy crawls so the dead keep up
                adv = min(vs * dt, max(0.0, end - old))
                V.off[v] = old + adv
                time_left = dt - adv / max(vs, 0.1)
                progressed = adv
                if V.off[v] >= L - 0.5 and limit_ahead is None:
                    progressed += self._try_transfer(v, e, time_left, moved)
                if V.state[v] == V_MOVING and V.edge[v] == e:
                    limit_ahead = float(V.off[v]) - CAR_LEN
                V.speed[v] = progressed / dt
                if progressed < 30.0:
                    V.stuck[v] += 1
                else:
                    V.stuck[v] = 0
                V.fuel[v] -= progressed / 1000.0 * BURN_KM[int(V.kind[v])]
                # crashes happen in dense, panicked, fast traffic
                if V.state[v] == V_MOVING and progressed > 50:
                    p = tcfg.crash_base * panic * min(1.5, dens * 3) * (1.5 - float(sim.H.driving[V.occ[v][0]]) / 10.0 if V.occ.get(v) else 1.0)
                    if rng.random() < p:
                        self._crash(v)
        # idling, fuel, positions (sorted: who runs dry first is logged first, the same after a reload)
        for v in sorted(self.active):
            st = V.state[v]
            if st in (V_MOVING, V_STUCK) and V.engine[v]:
                if V.speed[v] < 1.0:
                    V.fuel[v] -= BURN_IDLE_H[int(V.kind[v])] * dt / 3600.0
                if V.fuel[v] <= 0:
                    V.fuel[v] = 0
                    V.engine[v] = False
                    sim.log.ev("out_of_fuel", v=int(v), a=V.occ.get(v, [None])[0] if V.occ.get(v) else None)
                    self._siphon(v)
            if V.edge[v] >= 0 and st != V_OFFROAD and (V.speed[v] > 0 or v in moved):
                V.x[v], V.y[v] = self.pos_on_edge(int(V.edge[v]), float(V.off[v]))
            occ = V.occ.get(v)
            if occ:
                sim.H.x[occ] = V.x[v]
                sim.H.y[occ] = V.y[v]

    def _enter_network(self, v: int) -> None:
        V = self.V
        route = V.route.get(v)
        if not route:
            self._arrive(v)
            return
        e = route[0]
        qe = self.q.setdefault(e, deque())
        if self.blocked[e] or len(qe) >= self.cap[e]:
            V.stuck[v] += 1
            V.speed[v] = 0.0
            return
        route.popleft()
        qe.append(v)
        V.edge[v] = e
        if self.sim.snap.bends is not None and V.occ.get(v):
            # down the farm track or driveway, then onto the road
            _, px, py, _ = self.w.nearest_road_point(float(V.x[v]), float(V.y[v]))
            u = int(self.w.e_u[e])
            self.sim.snap.bend(V.occ[v], px, py)
            self.sim.snap.bend(V.occ[v], self.w.node_x[u], self.w.node_y[u])
        back = float(V.off[qe[-2]]) - CAR_LEN if len(qe) >= 2 else float(self.w.e_len[e])
        V.off[v] = max(0.0, min(back, 2.0))

    def _try_transfer(self, v: int, e: int, time_left: float, moved: set) -> float:
        """Front vehicle at the end of edge e: move on, park, or exit. Returns extra distance."""
        sim, V, w = self.sim, self.V, self.w
        route = V.route.get(v)
        if not route:
            node = int(w.e_v[e])
            if V.dest_exit[v] >= 0 or node in self.exit_nodes:
                name = w.exits[self.exit_nodes[node]]["name"] if node in self.exit_nodes else "county line"
                if self.cordon or sim.evacuation.blocked(name, V.occ.get(v, ())):
                    V.stuck[v] += 1
                    return 0.0
                self._exit(v, e)
                return 0.0
            self._arrive(v, e)
            return 0.0
        nxt = route[0]
        lanes = int(w.e_lanes[e])
        if self.blocked[nxt] or self.flow_used[e] >= FLOW_PER_LANE_TICK * lanes:
            return 0.0
        if self.roadblock[e] and self.flow_used[e] >= sim.cfg.traffic.roadblock_throughput:
            return 0.0
        qn = self.q.setdefault(nxt, deque())
        if len(qn) >= self.cap[nxt]:
            return 0.0
        if self.roadblock[e] and not sim.inspect_vehicle(v, e):
            return 0.0
        self.flow_used[e] += 1
        self.q[e].popleft()
        route.popleft()
        node = int(w.e_v[e])
        sim.snap.bend(V.occ.get(v, ()), w.node_x[node], w.node_y[node])
        back = float(V.off[qn[-1]]) - CAR_LEN if qn else float(w.e_len[nxt])
        spd = float(w.e_speed[nxt])
        adv = max(0.0, min(back, spd * max(0.0, time_left) * 0.5))
        qn.append(v)
        V.edge[v] = nxt
        V.off[v] = adv
        moved.add(v)
        return adv

    def _arrive(self, v: int, e: int = -1) -> None:
        sim, V = self.sim, self.V
        if e >= 0:
            node = int(self.w.e_v[e])
            sim.snap.bend(V.occ.get(v, ()), self.w.node_x[node], self.w.node_y[node])
            self.q[e].popleft() if self.q[e] and self.q[e][0] == v else self.q[e].remove(v)
        b = int(V.dest_b[v])
        if b < 0:
            b = int(self.w.b_tree.query((V.x[v], V.y[v]))[1])
        if e >= 0 and sim.snap.bends is not None and V.occ.get(v):
            # off the road and up the drive
            _, px, py, _ = self.w.nearest_road_point(float(self.w.b["x"][b]), float(self.w.b["y"][b]))
            sim.snap.bend(V.occ[v], px, py)
        V.state[v] = V_PARKED
        V.engine[v] = False
        V.edge[v] = -1
        V.b[v] = b
        V.x[v] = self.w.b["x"][b] + sim.rng.uniform(-10, 10)
        V.y[v] = self.w.b["y"][b] + sim.rng.uniform(-10, 10)
        V.parked_at.setdefault(b, []).append(v)
        occ = V.occ.pop(v, [])
        self.active.discard(v)
        for p in occ:
            if sim.H.alive[p] and sim.H.veh[p] == v:
                sim.H.veh[p] = -1
                sim.H.rode[p] = v
                sim.arrive_at_building(p, b)

    def _exit(self, v: int, e: int) -> None:
        sim, V = self.sim, self.V
        self.q[e].popleft()
        V.state[v] = V_EXITED
        V.engine[v] = False
        V.edge[v] = -1
        self.active.discard(v)
        occ = V.occ.pop(v, [])
        self.exited += len(occ)
        node = int(self.w.e_v[e])
        name = self.w.exits[self.exit_nodes[node]]["name"] if node in self.exit_nodes else "county line"
        party = tuple(int(p) for p in occ if sim.H.alive[p])
        for p in party:
            sim.H.x[p], sim.H.y[p] = self.w.node_x[node], self.w.node_y[node]
            sim.escape(p, name, party)

    def _crash(self, v: int) -> None:
        sim, V = self.sim, self.V
        e = int(V.edge[v])
        V.state[v] = V_CRASHED
        V.engine[v] = False
        V.speed[v] = 0.0
        self.blocked[e] = True
        # the wreck blocks this edge; routes that avoid it can still be found
        sim.router.set_blocked(e, True)
        sim.log.ev("crash", v=int(v), x=round(float(V.x[v])), y=round(float(V.y[v])), road=int(self.w.e_class[e]))
        sim.counters["crashes"] += 1
        sim.util.on_crash(float(V.x[v]), float(V.y[v]))
        for p in list(V.occ.get(v, [])):
            r = sim.rng.random()
            if r < 0.04:
                sim.kill(p, D_CRASH)
            elif r < 0.35:
                sim.wounds.hurt(p, float(sim.rng.uniform(1, 5)), cause="crash")
            sim.H.decide_now[p] = True
        sim.sound.emit(V.x[v], V.y[v], 500, 0.8, sim.SND["car_alarm"])

    # ------------------------------------------------------------ leaving the car
    def _siphon(self, v: int) -> bool:
        """Out of gas: someone who knows how takes it from a car left on the road nearby."""
        sim, V = self.sim, self.V
        H = sim.H
        occ = V.occ.get(v)
        if not occ:
            return False
        who = max(occ, key=lambda p: float(H.mechanic[p]) + float(H.survival[p]))
        if float(H.mechanic[who]) + float(H.survival[who]) < 6:
            return False
        n = V.n
        d = np.hypot(V.x[:n] - V.x[v], V.y[:n] - V.y[v])
        cand = np.flatnonzero((d < 400) & (V.fuel[:n] >= 5) & ((V.state[:n] == V_ABANDONED) | (V.state[:n] == V_PARKED)))
        cand = cand[cand != v]
        if len(cand) == 0:
            return False
        src = int(cand[np.argmin(d[cand])])
        got = float(min(V.fuel[src], 30.0))
        V.fuel[src] -= got
        V.fuel[v] += got
        V.engine[v] = True
        sim.log.ev("siphon", a=int(who), v=int(v), frm=int(src), liters=round(got), m=round(float(d[src])))
        return True

    def leave_vehicle(self, p: int, v: int) -> None:
        """Person p gets out of vehicle v where it stands."""
        sim, V = self.sim, self.V
        occ = V.occ.get(v, [])
        if p in occ:
            occ.remove(p)
        H = sim.H
        H.veh[p] = -1
        H.mode[p] = 1  # walking
        H.x[p], H.y[p] = V.x[v], V.y[v]
        if not occ:
            V.occ.pop(v, None)
            if V.state[v] in (V_MOVING, V_STUCK):
                V.state[v] = V_ABANDONED
                V.engine[v] = sim.rng.random() < 0.3   # some leave it running
                V.speed[v] = 0.0
            if V.state[v] == V_OFFROAD:
                V.state[v] = V_ABANDONED
            self.active.discard(v)

    def start_offroad(self, v: int) -> bool:
        """Drive across the fields to a quieter road (needs a pickup or truck)."""
        sim, V, w = self.sim, self.V, self.w
        e = int(V.edge[v])
        if e < 0:
            return False
        x, y = float(V.x[v]), float(V.y[v])
        d, ks = w.node_tree.query((x, y), k=60, distance_upper_bound=3000)
        best, bscore = None, 1e18
        for dist, k in zip(d, ks):
            if not np.isfinite(dist) or dist < 300 or k >= w.n_nodes:
                continue
            lo, hi = w.out_ptr[k], w.out_ptr[k + 1]
            outs = w.out_edges_sorted[lo:hi]
            if any(int(w.e_class[o]) <= 1 for o in outs):
                continue    # stay off the highways
            load = sum(len(self.q.get(int(o), ())) for o in outs)
            if load > 3 or w.line_crosses_water(x, y, float(w.node_x[k]), float(w.node_y[k])):
                continue
            score = dist + load * 500
            if score < bscore:
                best, bscore = int(k), score
        if best is None:
            return False
        qe = self.q.get(e)
        if qe and v in qe:
            qe.remove(v)
        V.edge[v] = -1
        V.state[v] = V_OFFROAD
        V.ox[v] = w.node_x[best]
        V.oy[v] = w.node_y[best]
        V.route[v] = deque()
        V.stuck[v] = 0
        sim.log.ev("offroad", v=int(v), a=int(V.occ[v][0]) if V.occ.get(v) else -1,
                   x=round(x), y=round(y), to_x=round(float(V.ox[v])), to_y=round(float(V.oy[v])))
        return True

    def _offroad_step(self, v: int, dt: float) -> None:
        sim, V, w = self.sim, self.V, self.w
        dx, dy = float(V.ox[v] - V.x[v]), float(V.oy[v] - V.y[v])
        d = math.hypot(dx, dy)
        stepd = min(d, 6.0 * dt)
        if d > 1:
            V.x[v] += dx / d * stepd
            V.y[v] += dy / d * stepd
        V.fuel[v] -= stepd / 1000.0 * BURN_KM[int(V.kind[v])] * 2
        V.speed[v] = stepd / dt
        if d - stepd < 5:
            node = w.nearest_node(float(V.x[v]), float(V.y[v]))
            dn = int(w.exits[V.dest_exit[v]]["node"]) if V.dest_exit[v] >= 0 else int(w.b["node"][V.dest_b[v]])
            nodes = sim.router.path(node, dn, drive=True)
            V.state[v] = V_MOVING
            V.edge[v] = -1
            V.route[v] = self.nodes_to_edges(nodes) if nodes else deque()
            if nodes is None:
                V.dest_exit[v] = -1
                V.dest_b[v] = int(w.b_tree.query((V.x[v], V.y[v]))[1])
                V.route[v] = deque()

    # ------------------------------------------------------------ sound
    def emit_engines(self) -> None:
        sim, V = self.sim, self.V
        if not self.active and not (V.engine & (V.state == V_ABANDONED)).any():
            return
        # cars left running burn down their tanks and fall silent
        idle = np.flatnonzero(V.engine & (V.state == V_ABANDONED))
        if len(idle):
            V.fuel[idle] -= 1.0 * sim.dt_s / 3600.0
            V.engine[idle[V.fuel[idle] <= 0]] = False
        on = np.flatnonzero(V.engine & ((V.state == V_MOVING) | (V.state == V_STUCK) | (V.state == V_OFFROAD) | (V.state == V_ABANDONED)))
        if len(on) == 0:
            return
        f = sim.sound
        cells = f.cells(V.x[on], V.y[on])
        uc, cnt = np.unique(cells, return_counts=True)
        cx = (uc % f.nx + 0.5) * f.cell
        cy = (uc // f.nx + 0.5) * f.cell
        r, loud = sim.cfg.sound.engine_idle
        f.emit_many(cx, cy, r, np.minimum(1.0, loud * (1.0 + 0.15 * np.log(cnt))), sim.SND["engine_idle"])
        horn = np.flatnonzero(V.horn[:V.n])
        if len(horn):
            r, loud = sim.cfg.sound.air_horn
            f.emit_many(V.x[horn], V.y[horn], r, loud, sim.SND["air_horn"])
