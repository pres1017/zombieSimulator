"""The dead: cheap vectorized agents.

Rules, in order of priority each tick:
  1. A zombie that sees a living person outdoors chases them.
  2. Otherwise it walks toward the loudest sound it hears (remembering it, with
     interest that fades), and at night toward light if it hears nothing.
  3. With nothing to hear it stands still, unless the zombies around it are
     moving, in which case it may fall in and drift with them (flocking).
  4. Walking into water drowns it.
  5. At a building it has heard noise from, it presses on the walls. Enough
     pressure breaks the barricade, and then it goes inside.
"""
from __future__ import annotations

import math

import numpy as np

from .constants import (Z_CONTAINED, Z_DRIFT, Z_IDLE, Z_INSIDE, Z_PRESS, Z_PURSUE, Z_SEEK,
                        M_VEHICLE, M_WALK, B_BUNKER)


class Zombies:
    def __init__(self, cap: int, rng=None):
        self.cap = cap
        self.n = 0
        self.x = np.zeros(cap, np.float32)
        self.y = np.zeros(cap, np.float32)
        self.alive = np.zeros(cap, bool)
        self.state = np.zeros(cap, np.int8)
        self.tx = np.zeros(cap, np.float32)
        self.ty = np.zeros(cap, np.float32)
        self.tb = np.full(cap, -1, np.int32)      # target building
        self.th = np.full(cap, -1, np.int32)      # pursued human
        self.interest = np.zeros(cap, np.float32)
        self.b = np.full(cap, -1, np.int32)       # inside building
        self.floor = np.zeros(cap, np.int8)
        self.hx = np.zeros(cap, np.float32)
        self.hy = np.zeros(cap, np.float32)
        self.drift_ticks = np.zeros(cap, np.int16)
        self.person = np.full(cap, -1, np.int32)
        self.turned_tick = np.zeros(cap, np.int32)
        self.kills = np.zeros(cap, np.int32)
        self.bites_this_tick = np.zeros(cap, np.int8)
        self.horde = np.full(cap, -1, np.int32)   # the horde it was last counted in (see hordes.py)
        # the last sound or light that set it walking: kind, where, when
        self.lure_k = np.full(cap, -1, np.int16)
        self.lure_x = np.zeros(cap, np.float32)
        self.lure_y = np.zeros(cap, np.float32)
        self.lure_t = np.full(cap, -10**6, np.int32)
        self.lure_b = np.full(cap, -1, np.int32)
        # rot: condition runs from 1 (fresh) down; below `collapse` the body gives out (see decay())
        self.cond = np.ones(cap, np.float32)
        rng = rng if rng is not None else np.random.default_rng(0)
        self._frail = np.exp(0.35 * rng.normal(size=cap)).astype(np.float32)   # drawn up front: spawning uses no dice
        self.frail = np.ones(cap, np.float32)
        # what it is and how much it takes to put down (a head hit takes one point; see combat.py)
        self.kind = np.zeros(cap, np.int8)
        self.hp = np.ones(cap, np.float32)
        # legs shot or smashed out from under it: still dangerous, but it crawls
        self.crawl = np.zeros(cap, bool)
        # hope: the last time it had any sign of the living (saw, chased, heard, smelled, pressed on them).
        # A crowd that has gone a day without one stops moaning; the restless among it wander off.
        self.fed_t = np.zeros(cap, np.int32)
        # age: the newly dead are the fastest and strongest (see fresh()); as they rot their legs go,
        # down to a floor pace or, for some bodies, out from under them (see decay())
        self._legs_u = rng.random(cap).astype(np.float32)
        # the body it rose in (specials.on_rise): a child's is small and weak, a strong adult's strong;
        # the old and the bedridden rise already unable to walk
        self.body = np.ones(cap, np.float32)      # strength: grip, weight on a door
        # damage taken, part by part (body.py), and what it had on (a hard hat, a vest)
        self.dmg = np.zeros((cap, 6), np.float32)
        self.gear = np.zeros(cap, np.int8)
        self.stride = np.ones(cap, np.float32)    # pace
        self.now = 0                     # the current tick and the fresh burst (boost, ticks), set by step()
        self.fresh_cfg = (0.0, 1.0)
        self._restless = np.where(rng.random(cap) < 0.3, 0.1, np.exp(0.5 * rng.normal(size=cap))).astype(np.float32)
        self.restless = np.ones(cap, np.float32)

    def spawn(self, x, y, b, floor, person, tick) -> int:
        i = self.n
        if i >= self.cap:
            raise RuntimeError("zombie capacity exceeded")
        self.n += 1
        self.x[i], self.y[i] = x, y
        self.alive[i] = True
        self.b[i] = b
        self.floor[i] = floor
        self.state[i] = Z_INSIDE if b >= 0 else Z_IDLE
        self.person[i] = person
        self.turned_tick[i] = tick
        self.tb[i] = -1
        self.th[i] = -1
        self.interest[i] = 0.0
        self.cond[i] = 1.0
        self.kind[i] = 0
        self.hp[i] = 1.0
        self.crawl[i] = False
        self.frail[i] = self._frail[i]
        self.fed_t[i] = tick
        self.restless[i] = self._restless[i]
        self.body[i] = 1.0
        self.stride[i] = 1.0
        self.dmg[i] = 0.0
        self.gear[i] = 0
        return i

    def count_alive(self) -> int:
        return int(self.alive[:self.n].sum())


def pace(sim, ids):
    """Special infected move at their own pace: runners fast, brutes a little slower."""
    Z = sim.Z
    sc = sim.cfg.get("specials") or {}
    k = Z.kind[ids]
    crawl = Z.crawl[ids]
    base = 1.0 if not k.any() else np.where(k == 4, float(sc.get("runner_speed", 2.0)), np.where(k == 1, 0.8, 1.0))
    if not crawl.any():
        return base
    # a crawler drags itself along: it falls behind any crowd on the move
    return np.where(crawl, float(sim.cfg.zombies.get("crawl_pace", 0.2)), base)


def fresh(Z, ids):
    """The newly dead are at their worst: still warm, still whole, a burst on top of their pace and
    grip that fades over their first days (`zombies.fresh_boost`, `zombies.fresh_days`)."""
    boost, ticks = Z.fresh_cfg
    if boost <= 0:
        return 1.0
    age = np.maximum(0, Z.now - Z.turned_tick[ids])
    return 1.0 + boost * np.exp(-age / ticks)


def vigor(Z, ids):
    """How much of a fresh zombie's strength is left (its grip, its weight on a door, its nose):
    the fresh burst on top, then 1 whole down to 0.35 nearly rotted through."""
    return fresh(Z, ids) * Z.body[ids] * (0.35 + 0.65 * Z.cond[ids])


def gait(sim, ids):
    """How fast it can still go, as a share of a whole body's pace: the fresh burst, then down with
    its condition to a floor (`zombies.speed_floor`, a brute's `specials.floor`) by the time it
    gives out. A crawler's pace is pace()'s business."""
    Z = sim.Z
    cfg = sim.cfg.zombies
    col = float(cfg.get("decay_collapse", 0.12))
    floor = np.full(len(np.atleast_1d(ids)), float(cfg.get("speed_floor", 0.35)), np.float32)
    k = Z.kind[ids]
    if k.any():
        per = (sim.cfg.get("specials") or {}).get("floor") or {}
        for name, kid in KIND_IDS.items():
            if name in per:
                floor = np.where(k == kid, float(per[name]), floor)
    legs = np.clip((Z.cond[ids] - col) / (1.0 - col), 0.0, 1.0)
    return fresh(Z, ids) * Z.stride[ids] * (floor + (1.0 - floor) * legs)


KIND_IDS = {"brute": 1, "howler": 2, "lurker": 3, "runner": 4}


def legs_odds(sim, ids):
    """Each body's chance its legs give out before the rest of it does, and the condition where they
    go: the strain's (`zombies.legs_fail`, `zombies.legs_cond`), or its kind's (`specials.legs_fail`,
    `specials.legs_cond`: a brute's frame holds; a runner burns its legs out early)."""
    Z = sim.Z
    cfg = sim.cfg.zombies
    n = len(ids)
    p = np.full(n, float(cfg.get("legs_fail", 0.0)), np.float32)
    at = np.full(n, float(cfg.get("legs_cond", 0.45)), np.float32)
    k = Z.kind[ids]
    if k.any():
        sp = sim.cfg.get("specials") or {}
        pf, pc = sp.get("legs_fail") or {}, sp.get("legs_cond") or {}
        for name, kid in KIND_IDS.items():
            if name in pf:
                p = np.where(k == kid, float(pf[name]), p)
            if name in pc:
                at = np.where(k == kid, float(pc[name]), at)
    return p, at


def decay(sim) -> None:
    """Once a day: the dead rot. Condition halves every `decay_halflife_days` (each body at its own rate);
    a body whose condition falls below `decay_collapse` gives out for good."""
    Z = sim.Z
    n = Z.n
    if n == 0:
        return
    cfg = sim.cfg.zombies
    hl = float(cfg.get("decay_halflife_days", 0) or 0)
    if hl <= 0:
        return
    al = np.flatnonzero(Z.alive[:n])
    if len(al) == 0:
        return
    age = (sim.tick - Z.turned_tick[al]) / sim.ticks_per_day
    Z.cond[al] = np.power(0.5, age / (hl * Z.frail[al])).astype(np.float32)
    # legs that can't carry it any more: down on the ground for what time it has left
    walk = al[~Z.crawl[al]]
    if len(walk):
        p, at = legs_odds(sim, walk)
        go = walk[(Z.cond[walk] < at) & (Z._legs_u[walk] < p)]
        if len(go):
            Z.crawl[go] = True
            sim.counters["legs_gone"] = sim.counters.get("legs_gone", 0) + len(go)
            sim.log.ev("legs_gone", n=len(go), crawling=int(Z.crawl[al].sum()))
    gone = al[Z.cond[al] < float(cfg.get("decay_collapse", 0.12))]
    if len(gone):
        Z.alive[gone] = False
        sim.counters["rotted"] = sim.counters.get("rotted", 0) + len(gone)
        sim.log.ev("rotted", n=len(gone), left=int(Z.alive[:n].sum()), mean_cond=round(float(Z.cond[al].mean()), 2))


def _box3(g: np.ndarray) -> np.ndarray:
    """Sum over each cell's 3x3 neighborhood (2D array)."""
    p = np.pad(g, 1)
    return (p[:-2, :-2] + p[:-2, 1:-1] + p[:-2, 2:] + p[1:-1, :-2] + p[1:-1, 1:-1] + p[1:-1, 2:]
            + p[2:, :-2] + p[2:, 1:-1] + p[2:, 2:])


def box3_at(g: np.ndarray, cells: np.ndarray) -> np.ndarray:
    """_box3(g).ravel()[cells], summed only at those cells (in the same order, so the
    floats come out the same)."""
    ny, nx = g.shape
    gf = g.ravel()
    cy, cx = np.divmod(cells, nx)
    zero = np.zeros((), g.dtype)
    tot = None
    for dy in (-1, 0, 1):
        yy = cy + dy
        oky = (yy >= 0) & (yy < ny)
        for dx in (-1, 0, 1):
            xx = cx + dx
            ok = oky & (xx >= 0) & (xx < nx)
            v = np.where(ok, gf[np.where(ok, yy * nx + xx, 0)], zero)
            tot = v if tot is None else tot + v
    return tot


def box3(grid: np.ndarray) -> np.ndarray:
    """Sum over each cell's 3x3 window, clipped at the map's edge (box_sums(grid, (1,))[1], cheaper)."""
    P = np.pad(grid, 1)
    rows = P[:-2] + P[1:-1] + P[2:]
    return rows[:, :-2] + rows[:, 1:-1] + rows[:, 2:]


def box_sums(grid: np.ndarray, radii) -> dict:
    """Sum over each cell's (2r+1)^2 window, for every r in radii, from one summed-area
    table. Counts stay exact in float32 (up to 16 million in all)."""
    ny, nx = grid.shape
    S = np.zeros((ny + 1, nx + 1), np.float32)
    S[1:, 1:] = grid.cumsum(0).cumsum(1)
    out = {}
    for r in radii:
        # the table padded by r on each side with its edge values: a window clipped at the
        # map's edge reads the edge row or column, as clipping the indices would
        P = np.pad(S, r, mode="edge")
        k = 2 * r + 1
        out[r] = P[k:k + ny, k:k + nx] - P[:ny, k:k + nx] - P[k:k + ny, :nx] + P[:ny, :nx]
    return out


def step(sim) -> None:
    Z = sim.Z
    n = Z.n
    if n == 0:
        return
    cfg = sim.cfg.zombies
    rng = sim.rng
    dt = sim.dt_s
    world = sim.world
    H = sim.H

    Z.now = sim.tick
    Z.fresh_cfg = (float(cfg.get("fresh_boost", 0.0)), max(1.0, float(cfg.get("fresh_days", 3.0)) * sim.ticks_per_day))
    alive = Z.alive[:n]
    outdoors = alive & (Z.b[:n] < 0) & (Z.state[:n] != Z_CONTAINED)
    io = np.flatnonzero(outdoors)

    # ------------------------------------------------------------ hearing
    if len(io):
        Z.interest[io] *= cfg.interest_decay_per_tick
        lev, sx, sy, sb, sk = sim.sound.sample(Z.x[io], Z.y[io])
        st = Z.state[io]
        hear = (lev > cfg.hear_threshold) & (lev > Z.interest[io] * 1.05) & (st != Z_PURSUE)
        hear &= (Z.kind[io] != 3) | (lev > 4 * cfg.hear_threshold)      # a lurker waits for something loud
        same = (st == Z_PRESS) & (sb >= 0) & (sb == Z.tb[io]) & (lev > cfg.hear_threshold)
        Z.interest[io[same]] = np.maximum(Z.interest[io[same]], lev[same])
        Z.fed_t[io[same]] = sim.tick
        new = hear & ~same
        ii = io[new]
        if len(ii):
            Z.fed_t[ii] = sim.tick
            jit = rng.normal(0.0, 22.0, (len(ii), 2)).astype(np.float32)
            Z.tx[ii] = sx[new] + jit[:, 0]
            Z.ty[ii] = sy[new] + jit[:, 1]
            Z.tb[ii] = sb[new]
            Z.interest[ii] = lev[new]
            Z.state[ii] = Z_SEEK
            Z.lure_k[ii] = sk[new]
            Z.lure_x[ii] = sx[new]
            Z.lure_y[ii] = sy[new]
            Z.lure_t[ii] = sim.tick
            Z.lure_b[ii] = sb[new]
        if sim.is_night:
            quiet = (~hear) & ((st == Z_IDLE) | (st == Z_DRIFT)) & (lev < cfg.hear_threshold)
            iq = io[quiet]
            if len(iq):
                ll, lx, ly, lb, lk = sim.light.sample(Z.x[iq], Z.y[iq])
                see = ll > cfg.hear_threshold
                jj = iq[see]
                if len(jj):
                    Z.fed_t[jj] = sim.tick
                    Z.tx[jj] = lx[see] + rng.normal(0, 15, len(jj)).astype(np.float32)
                    Z.ty[jj] = ly[see] + rng.normal(0, 15, len(jj)).astype(np.float32)
                    Z.tb[jj] = lb[see]
                    Z.interest[jj] = ll[see] * 0.5
                    Z.state[jj] = Z_SEEK
                    Z.lure_k[jj] = lk[see]
                    Z.lure_x[jj] = lx[see]
                    Z.lure_y[jj] = ly[see]
                    Z.lure_t[jj] = sim.tick
                    Z.lure_b[jj] = lb[see]
        # last of all, the moan of a crowd somewhere else: the lowest-priority sound there is
        st2 = Z.state[io]
        calm = (~hear) & ((st2 == Z_IDLE) | (st2 == Z_DRIFT)) & (lev < cfg.hear_threshold)
        im = io[calm]
        if len(im):
            ml, mx, my, _, mk = sim.moan.sample(Z.x[im], Z.y[im])
            # not my own crowd: the bigger the crowd, the farther out its own members can wander
            # without being called back, so a big crowd can still drift off as one mass
            ignore = np.maximum(cfg.moan_ignore_m, cfg.moan_ignore_frac * mk.astype(np.float32) * 10.0)
            far = np.hypot(mx - Z.x[im], my - Z.y[im]) > ignore
            go = (ml > cfg.hear_threshold) & far
            jj = im[go]
            if len(jj):
                Z.tx[jj] = mx[go] + rng.normal(0, 40, len(jj)).astype(np.float32)
                Z.ty[jj] = my[go] + rng.normal(0, 40, len(jj)).astype(np.float32)
                Z.tb[jj] = -1
                Z.interest[jj] = ml[go] * cfg.moan_interest
                Z.state[jj] = Z_SEEK

    # ------------------------------------------------------------ sight
    _sight(sim, io)

    # ------------------------------------------------------------ movement
    st = Z.state[io]
    mv = io[(st == Z_SEEK) | (st == Z_PURSUE)]
    if len(mv):
        spd = np.where(Z.state[mv] == Z_PURSUE, cfg.pursue_mps, cfg.shamble_mps) * dt * gait(sim, mv) * pace(sim, mv)
        dx = Z.tx[mv] - Z.x[mv]
        dy = Z.ty[mv] - Z.y[mv]
        d = np.hypot(dx, dy) + 1e-6
        stepd = np.minimum(d, spd)
        nx_ = Z.x[mv] + dx / d * stepd
        ny_ = Z.y[mv] + dy / d * stepd
        Z.hx[mv] = dx / d
        Z.hy[mv] = dy / d
        _move_and_drown(sim, mv, nx_, ny_)
        arrived = mv[(d - stepd) <= cfg.arrive_radius_m]
        arrived = arrived[Z.alive[arrived] & (Z.state[arrived] == Z_SEEK)]
        if len(arrived):
            tb = Z.tb[arrived]
            press = tb >= 0
            pr = arrived[press]
            if len(pr):
                tbp = Z.tb[pr]
                # never press on a sealed bunker: press on the building above it
                bunk = world.b["type"][tbp] == B_BUNKER
                tbp = np.where(bunk, world.b["parent"][tbp], tbp)
                Z.tb[pr] = tbp
                Z.state[pr] = Z_PRESS
                # they stand around the walls, on the side they came from, not on the roof
                if sim.walls.on:
                    wx, wy = sim.walls.at_wall(tbp, Z.x[pr], Z.y[pr], rng)
                    Z.x[pr] = wx
                    Z.y[pr] = wy
            idl = arrived[~press]
            Z.state[idl] = Z_IDLE
            if len(idl) and sim.walls.on:
                wx, wy, _ = sim.walls.push_out(Z.x[idl], Z.y[idl])
                Z.x[idl] = wx
                Z.y[idl] = wy
    dr = io[Z.state[io] == Z_DRIFT]
    if len(dr):
        stepd = cfg.drift_mps * dt * gait(sim, dr) * pace(sim, dr)
        _move_and_drown(sim, dr, Z.x[dr] + Z.hx[dr] * stepd, Z.y[dr] + Z.hy[dr] * stepd)
        Z.drift_ticks[dr] += 1

    # ------------------------------------------------------------ flocking
    _flock(sim)

    # ------------------------------------------------------------ inside buildings
    _inside(sim)
    scent(sim)


def scent(sim) -> None:
    """Every half hour: the dead standing or drifting by an occupied house may know someone is in there,
    however quiet they keep. How often is the strain's (`scent_prob`, per half hour within `scent_m`);
    rot dulls it. Those that do go to the door and stay at it."""
    cfg = sim.cfg.zombies
    r, p = float(cfg.get("scent_m", 0) or 0), float(cfg.get("scent_prob", 0) or 0)
    if r <= 0 or p <= 0 or sim.tick % 6:
        return
    if getattr(sim, "b_scent_tick", None) is None:
        sim.b_scent_tick = np.full(sim.world.n_b, -10**6, np.int64)
    Z = sim.Z
    n = Z.n
    st = Z.state[:n]
    idle = np.flatnonzero(Z.alive[:n] & (Z.b[:n] < 0) & ((st == Z_IDLE) | (st == Z_DRIFT)))
    if len(idle) == 0:
        return
    d, b = sim.world.b_tree.query(np.c_[Z.x[idle], Z.y[idle]], k=1, distance_upper_bound=r)
    ok = np.isfinite(d)
    idle, b = idle[ok], b[ok].astype(np.int64)
    if len(idle) == 0:
        return
    hit = (sim.b_occ[b] > 0) & (sim.rng.random(len(idle)) < p * vigor(Z, idle))
    z, b = idle[hit], b[hit]
    if len(z) == 0:
        return
    wb = sim.world.b
    Z.state[z] = Z_SEEK
    Z.tb[z] = b
    Z.tx[z] = wb["x"][b]
    Z.ty[z] = wb["y"][b]
    Z.interest[z] = np.maximum(Z.interest[z], 2.0 * float(cfg.hear_threshold))
    Z.fed_t[z] = sim.tick
    sim.b_scent_tick[b] = sim.tick


def _move_and_drown(sim, ids, nx_, ny_) -> None:
    """Move the dead. They don't breathe: deep water doesn't drown them, it slows them to a walk
    along the bottom (`zombies.water_pace` of their pace)."""
    Z = sim.Z
    w = sim.world
    nx_ = np.clip(nx_, 1.0, w.width - 1.0)
    ny_ = np.clip(ny_, 1.0, w.height - 1.0)
    x0, y0 = Z.x[ids], Z.y[ids]
    wet = np.zeros(len(ids), bool)
    for t in (0.25, 0.5, 0.75, 1.0):
        wet |= w.deep_at(x0 + (nx_ - x0) * t, y0 + (ny_ - y0) * t)
    if wet.any():
        wp = float(sim.cfg.zombies.get("water_pace", 0.3))
        nx_ = np.where(wet, x0 + (nx_ - x0) * wp, nx_)
        ny_ = np.where(wet, y0 + (ny_ - y0) * wp, ny_)
    Z.x[ids] = nx_
    Z.y[ids] = ny_


def _sight(sim, io) -> None:
    """Zombies near people outdoors (walking, or sitting in a stopped car) chase them."""
    Z, H = sim.Z, sim.H
    cfg = sim.cfg.zombies
    vis = sim.visible_humans()
    if len(vis) == 0 or len(io) == 0:
        # pursuers lose their target
        pu = io[Z.state[io] == Z_PURSUE] if len(io) else io
        if len(pu):
            _update_pursuers(sim, pu)
        return
    sight = cfg.sight_m_night if sim.is_night else cfg.sight_m_day
    hx, hy = H.x[vis], H.y[vis]
    f = sim.sound
    cells = f.cells(hx, hy)
    near = sim.scratch_cells
    cx, cy = cells % f.nx, cells // f.nx
    marked = []
    for ddx in (-1, 0, 1):
        for ddy in (-1, 0, 1):
            c = np.clip(cy + ddy, 0, f.ny - 1) * f.nx + np.clip(cx + ddx, 0, f.nx - 1)
            marked.append(c)
    marked = np.concatenate(marked)
    near[marked] = True
    zc = f.cells(Z.x[io], Z.y[io])
    cand = io[near[zc] & (Z.state[io] != Z_PRESS)]
    near[marked] = False
    if len(cand):
        from scipy.spatial import cKDTree
        tree = cKDTree(np.column_stack([hx, hy]))
        if sim.stealth.on:
            zz, tgt = _sight_stealth(sim, tree, vis, cells, cand, sight)
        else:
            d, k = tree.query(np.column_stack([Z.x[cand], Z.y[cand]]), distance_upper_bound=sight)
            ok = np.isfinite(d)
            zz = cand[ok]
            tgt = vis[k[ok]] if len(zz) else None
        if len(zz):
            Z.th[zz] = tgt
            Z.state[zz] = Z_PURSUE
            Z.fed_t[zz] = sim.tick
            Z.tx[zz] = H.x[tgt]
            Z.ty[zz] = H.y[tgt]
            Z.tb[zz] = -1
    pu = io[Z.state[io] == Z_PURSUE]
    if len(pu):
        _update_pursuers(sim, pu)


def _sight_stealth(sim, tree, vis, cells, cand, sight):
    """Stealth (stealth.py): each of the undead in `cand` looks at the nearest few people in view and
    goes after the first that it notices; the careful are noticed only closer in, the rest as usual."""
    Z = sim.Z
    st = sim.stealth
    company = np.bincount(cells)[cells] - 1
    m = st.mult(vis, company=company)
    graded = st.careful(vis)
    # in a crowd of the undead there is no slipping by: seen as anyone would be
    crowd = sim.z_cnt1[cells] >= float(st.cfg.get("crowd_cell_n", 12))
    if crowd.any():
        m = np.where(crowd, np.maximum(m, 1.0), m)
        graded = graded & ~crowd
    kn = min(4, len(vis))
    d, k = tree.query(np.column_stack([Z.x[cand], Z.y[cand]]), k=kn, distance_upper_bound=sight * 1.5)
    if kn == 1:
        d, k = d[:, None], k[:, None]
    real = np.isfinite(d)
    kc = np.where(real, k, 0)
    reach = np.where(real, sight * m[kc], 0.0)
    seen = np.zeros(d.shape, bool)
    r = np.flatnonzero(real.ravel())
    if len(r):
        seen.ravel()[r] = st.notices(d.ravel()[r], reach.ravel()[r], graded[kc].ravel()[r])
    has = seen.any(axis=1)
    first = np.argmax(seen, axis=1)
    zz = cand[has]
    tgt = vis[kc[has, first[has]]]
    return zz, tgt


def _update_pursuers(sim, pu) -> None:
    Z, H = sim.Z, sim.H
    h = Z.th[pu]
    valid = h >= 0
    hh = np.where(valid, h, 0)
    alive = valid & H.alive[hh] & ~H.infected[hh]
    inside = alive & (H.b[hh] >= 0)
    outside = alive & (H.b[hh] < 0) & ((H.mode[hh] == M_WALK) | (H.mode[hh] == M_VEHICLE))
    lose = 3.0 * sim.cfg.zombies.sight_m_day
    d = np.hypot(H.x[hh] - Z.x[pu], H.y[hh] - Z.y[pu])
    track = outside & (d < lose)
    Z.fed_t[pu[track]] = sim.tick
    Z.tx[pu[track]] = H.x[hh[track]]
    Z.ty[pu[track]] = H.y[hh[track]]
    # target went indoors: walk to that building and press on it
    ins = pu[inside]
    if len(ins):
        Z.tb[ins] = H.b[hh[inside]]
        Z.tx[ins] = sim.world.b["x"][Z.tb[ins]]
        Z.ty[ins] = sim.world.b["y"][Z.tb[ins]]
        Z.state[ins] = Z_SEEK
        Z.interest[ins] = 0.6
        Z.th[ins] = -1
    gone = pu[~track & ~inside]
    if len(gone):
        Z.state[gone] = Z_SEEK        # walk to the last place they saw them
        Z.th[gone] = -1
        Z.tb[gone] = -1
        Z.interest[gone] = 0.3


def hope_of(sim, ids):
    """1 while a sign of the living is fresh, fading to nothing over `hope_days` after the last one."""
    Z = sim.Z
    days = (sim.tick - Z.fed_t[ids]) / float(sim.ticks_per_day)
    return np.exp(-np.maximum(0.0, days) / float(sim.cfg.zombies.get("hope_days", 1.0))).astype(np.float32)


def sweep_walls(sim) -> None:
    """Hourly: nobody standing outdoors stands on a roof (see walls.py)."""
    w = sim.walls
    if not w.on:
        return
    Z = sim.Z
    n = Z.n
    st = Z.state[:n]
    last = getattr(sim, "_swept", None)
    if last is None or len(last[0]) < Z.cap:
        last = sim._swept = (np.full(Z.cap, np.nan, np.float32), np.full(Z.cap, np.nan, np.float32))
    ids = np.flatnonzero(Z.alive[:n] & (Z.b[:n] < 0) & ((st == Z_IDLE) | (st == Z_PRESS))
                         & ((Z.x[:n] != last[0][:n]) | (Z.y[:n] != last[1][:n])))
    if len(ids):
        x, y, _ = w.push_out(Z.x[ids], Z.y[ids])
        Z.x[ids] = x
        Z.y[ids] = y
        last[0][ids] = Z.x[ids]
        last[1][ids] = Z.y[ids]
    H = sim.H
    hs = np.flatnonzero(H.alive & (H.mode == M_WALK) & ~H.moving)
    if len(hs):
        x, y, mv = w.push_out(H.x[hs], H.y[hs], skip=H.target_b[hs])
        H.x[hs[mv]] = x[mv]
        H.y[hs[mv]] = y[mv]


def build_moans(sim) -> None:
    """Crowds moan. The bigger the crowd, the louder and farther it carries.

    Each 500 m block holding enough of the dead outdoors emits one moan from
    the crowd's center. Moans live in their own field, which zombies only
    listen to when they hear nothing else (see step), so they never compete
    with an engine, a gunshot or a generator."""
    cfg = sim.cfg.zombies
    if sim.tick % 3:
        return                          # the field from the last build stands
    f = sim.moan
    Z = sim.Z
    n = Z.n
    out = Z.alive[:n] & (Z.b[:n] < 0) & (Z.state[:n] != Z_CONTAINED)
    if cfg.moan_min_crowd <= 0 or not out.any():
        f.build()
        return
    x, y = Z.x[:n][out], Z.y[:n][out]
    # a crowd moans while it has reason to: each of the dead counts by how lately it had a sign of the living
    hope = hope_of(sim, np.flatnonzero(out))
    blk = 500.0
    nbx = int(math.ceil(sim.world.width / blk))
    nby = int(math.ceil(sim.world.height / blk))
    key = np.clip((y // blk).astype(np.int64), 0, nby - 1) * nbx + np.clip((x // blk).astype(np.int64), 0, nbx - 1)
    cnt = np.bincount(key, weights=hope, minlength=nbx * nby)
    # a crowd straddling block edges is still one crowd: size it over the neighboring blocks
    grid = cnt.reshape(nby, nbx).astype(np.float32)
    crowd = _box3(grid).ravel()
    # one moan per crowd, from its densest block (a local peak), sized by the blocks around it
    from scipy.ndimage import maximum_filter
    peak = (grid >= maximum_filter(grid, size=3, mode="constant")).ravel()
    big = np.flatnonzero((cnt >= cfg.moan_min_crowd) & peak)
    if len(big):
        own = cnt[big].astype(np.float32)
        c = crowd[big]
        cx = np.bincount(key, weights=x * hope, minlength=nbx * nby)[big] / own
        cy = np.bincount(key, weights=y * hope, minlength=nbx * nby)[big] / own
        rng_m = np.minimum(cfg.moan_max_m, cfg.moan_base_m + cfg.moan_per_sqrt_m * np.sqrt(c))
        rng_m = np.round(rng_m / 100.0) * 100.0         # few distinct ranges keeps stamping cheap
        loud = np.minimum(0.6, 0.12 + 0.07 * np.log(c))
        for r in np.unique(rng_m):
            m = rng_m == r
            # the field's "kind" slot carries the moan's range (in tens of meters) to the listener
            f.emit_many(cx[m], cy[m], float(r), loud[m], int(r // 10))
    f.build()


def _boxr(g: np.ndarray, r: int) -> np.ndarray:
    """Sum over a (2r+1)^2 window for every cell (summed-area table)."""
    ny, nx = g.shape
    S = np.zeros((ny + 1, nx + 1), np.float32)
    S[1:, 1:] = g.cumsum(0).cumsum(1)
    y0 = np.clip(np.arange(ny) - r, 0, ny)
    y1 = np.clip(np.arange(ny) + r + 1, 0, ny)
    x0 = np.clip(np.arange(nx) - r, 0, nx)
    x1 = np.clip(np.arange(nx) + r + 1, 0, nx)
    return S[y1][:, x1] - S[y0][:, x1] - S[y1][:, x0] + S[y0][:, x0]


def _cohere(sim, io, st, cells, cnt) -> np.ndarray:
    """Idle dead now and then start drifting toward where more of the dead are.

    Over days this pulls stragglers into crowds and crowds into hordes. It only
    runs every few ticks; the chance per check is scaled to match."""
    cfg = sim.cfg.zombies
    every = 6
    if sim.tick % every or cfg.cohesion_prob <= 0:
        return np.zeros(len(io), bool)
    f = sim.sound
    r = int(cfg.cohesion_radius_cells)
    D = _boxr(cnt, r)
    cx, cy = cells % f.nx, cells // f.nx
    xp, xm = np.minimum(f.nx - 1, cx + r), np.maximum(0, cx - r)
    yp, ym = np.minimum(f.ny - 1, cy + r), np.maximum(0, cy - r)
    gx = D[cy, xp] - D[cy, xm]
    gy = D[yp, cx] - D[ym, cx]
    mag = np.hypot(gx, gy)
    local = D[cy, cx]
    go = (st == Z_IDLE) & (mag >= cfg.cohesion_min_gradient) & (mag > 0.15 * local) & \
        (sim.rng.random(len(io)) < cfg.cohesion_prob * every)
    gi = io[go]
    if len(gi):
        ang = np.arctan2(gy[go], gx[go]) + sim.rng.normal(0.0, cfg.drift_noise_rad, len(gi))
        sim.Z.hx[gi] = np.cos(ang)
        sim.Z.hy[gi] = np.sin(ang)
        sim.Z.state[gi] = Z_DRIFT
        sim.Z.drift_ticks[gi] = 0
    return go


def _flock(sim) -> None:
    Z = sim.Z
    n = Z.n
    cfg = sim.cfg.zombies
    rng = sim.rng
    f = sim.sound
    out = Z.alive[:n] & (Z.b[:n] < 0)
    io = np.flatnonzero(out)
    if len(io) == 0:
        return
    st = Z.state[io]
    cells = f.cells(Z.x[io], Z.y[io])
    ncell = f.nx * f.ny
    movers = (st == Z_SEEK) | (st == Z_DRIFT) | (st == Z_PURSUE)
    cnt = np.bincount(cells, minlength=ncell).astype(np.float32).reshape(f.ny, f.nx)
    mc = cells[movers]
    cmv = np.bincount(mc, minlength=ncell).astype(np.float32).reshape(f.ny, f.nx)
    shx = np.bincount(mc, weights=Z.hx[io[movers]], minlength=ncell).astype(np.float32).reshape(f.ny, f.nx)
    shy = np.bincount(mc, weights=Z.hy[io[movers]], minlength=ncell).astype(np.float32).reshape(f.ny, f.nx)
    # only bother with neighborhoods where something is moving
    cnt3 = box3_at(cnt, cells)        # each zombie's own 3x3 neighborhood
    cmv3 = box3_at(cmv, cells)
    hx3 = box3_at(shx, cells)
    hy3 = box3_at(shy, cells)
    frac = cmv3 / np.maximum(cnt3, 1.0)
    # idle zombies fall in with moving neighbors
    idle = st == Z_IDLE
    join = idle & (cmv3 >= 2) & (frac > 0.12) & (rng.random(len(io)) < cfg.follow_prob * np.minimum(1.0, frac * 2.5))
    # the scattered drift toward the crowd
    cohere = _cohere(sim, io, st, cells, cnt)
    # spontaneous wander (the edge of a quiet crowd starts to move)
    # the hopeless get restless: a day or more with no sign of the living and most start to wander off
    # (some never do: they stand where the last of the living were)
    days = (sim.tick - Z.fed_t[io]) / float(sim.ticks_per_day)
    lost = np.maximum(0.0, days - float(cfg.get("hope_days", 1.0)))
    restless = 1.0 + Z.restless[io] * np.minimum(float(cfg.get("restless_max", 12.0)), float(cfg.get("restless_per_day", 4.0)) * lost)
    # ...but as they rot, the urge goes out of them: the long dead stand where they stopped (wander_rot)
    restless = restless * np.power(Z.cond[io], float(cfg.get("wander_rot", 0.0)))
    wander = idle & ~join & ~cohere & (rng.random(len(io)) < cfg.spontaneous_wander_prob * restless)
    noise = rng.normal(0.0, cfg.drift_noise_rad, len(io))
    ang = np.arctan2(hy3, hx3) + noise
    ji = io[join]
    if len(ji):
        Z.hx[ji] = np.cos(ang[join])
        Z.hy[ji] = np.sin(ang[join])
        Z.state[ji] = Z_DRIFT
        Z.drift_ticks[ji] = 0
    wi = io[wander]
    if len(wi):
        a = rng.uniform(0, 2 * math.pi, len(wi))
        Z.hx[wi] = np.cos(a)
        Z.hy[wi] = np.sin(a)
        Z.state[wi] = Z_DRIFT
        Z.drift_ticks[wi] = 0
    # drifting zombies align with neighbors and eventually stop
    drift = st == Z_DRIFT
    di = io[drift]
    if len(di):
        mag = np.hypot(hx3[drift], hy3[drift])
        has = mag > 0.5
        a2 = ang[drift]
        Z.hx[di[has]] = np.cos(a2[has])
        Z.hy[di[has]] = np.sin(a2[has])
        p_stop = cfg.drift_stop_prob * (1.0 + 4.0 * (1.0 - frac[drift]))
        alone = cnt3[drift] <= 3
        p_stop = np.where(alone, p_stop * 0.5, p_stop)
        p_stop = p_stop / np.minimum(3.0, restless[drift])     # and once moving, they keep going
        stop = (rng.random(len(di)) < p_stop) | (Z.drift_ticks[di] > 288)
        Z.state[di[stop]] = Z_IDLE


def _inside(sim) -> None:
    """Zombies inside buildings climb toward people or wander out of open doors."""
    Z = sim.Z
    n = Z.n
    ins = np.flatnonzero(Z.alive[:n] & (Z.b[:n] >= 0) & (Z.state[:n] == Z_INSIDE))
    if len(ins) == 0:
        return
    rng = sim.rng
    cfg = sim.cfg.zombies
    zb = Z.b[ins]
    occ = sim.b_occ[zb]
    # climb toward occupied floors
    has = occ > 0
    if has.any():
        hi = ins[has]
        for z in hi:
            b = int(Z.b[z])
            floors = sim.occupied_floors(b)
            if not floors:
                continue
            f = int(Z.floor[z])
            if f in floors:
                continue
            tgt = min(floors, key=lambda q: abs(q - f))
            if rng.random() < cfg.climb_floor_prob:
                Z.floor[z] = f + (1 if tgt > f else -1)
    # empty building: leave through an open door if something outside is loud
    empty = ins[~has]
    if len(empty):
        b = Z.b[empty]
        opened = sim.b_open[b]
        e2 = empty[opened]
        if len(e2):
            lev, sx, sy, sb, _ = sim.sound.sample(Z.x[e2], Z.y[e2])
            go = (lev > cfg.hear_threshold * 2) & (rng.random(len(e2)) < 0.25)
            g = e2[go]
            if len(g):
                Z.b[g] = -1
                Z.floor[g] = 0
                Z.state[g] = Z_SEEK
                Z.tx[g] = sx[go]
                Z.ty[g] = sy[go]
                Z.tb[g] = sb[go]
                Z.interest[g] = lev[go]
            # with nothing to hear, a few drift out of open doors over time
            stay = e2[~go]
            out = stay[rng.random(len(stay)) < 0.004]
            if len(out):
                Z.b[out] = -1
                Z.floor[out] = 0
                Z.state[out] = Z_IDLE
                Z.x[out] += rng.normal(0, 15, len(out)).astype(np.float32)
                Z.y[out] += rng.normal(0, 15, len(out)).astype(np.float32)
                if sim.walls.on:
                    wx, wy, _ = sim.walls.push_out(Z.x[out], Z.y[out])
                    Z.x[out] = wx
                    Z.y[out] = wy


def buildings_step(sim) -> None:
    """Pressure, barricade damage, breaches and entry."""
    Z = sim.Z
    n = Z.n
    cfg = sim.cfg.zombies
    wb = sim.world.b
    press = np.flatnonzero(Z.alive[:n] & (Z.state[:n] == Z_PRESS))
    sim.b_pressure[:] = 0
    if len(press) == 0:
        return
    tb = Z.tb[press]
    pressure = np.bincount(tb, minlength=sim.world.n_b)
    sim.b_pressure[:] = pressure
    # how hard they push: the strain's strength, worn down as they rot; a brute at the door pushes like a crowd
    kb = Z.kind[press] == 1
    wts = vigor(Z, press) * float(cfg.get("push_strength", 1.0))
    if kb.any():
        wts = np.where(kb, wts * float((sim.cfg.get('specials') or {}).get('brute_push', 8)), wts)
    push = np.bincount(tb, weights=wts, minlength=sim.world.n_b)
    bl = np.flatnonzero(pressure)
    recent = (sim.tick - sim.b_noise_tick[bl]) < 6
    sc = getattr(sim, "b_scent_tick", None)
    lately = ((sim.tick - sim.b_noise_tick[bl]) < 24) if sc is None else \
        (((sim.tick - sim.b_noise_tick[bl]) < 24) | ((sim.tick - sc[bl]) < 36))
    active = recent | (sim.b_occ[bl] > 0) & lately
    am = np.zeros(sim.world.n_b, bool)
    am[bl[active]] = True
    Z.fed_t[press[am[tb]]] = sim.tick
    # lose interest in silent, empty buildings
    stale = bl[~active & ((sim.tick - sim.b_noise_tick[bl]) > 36)]
    if len(stale):
        stale_mask = np.zeros(sim.world.n_b, bool)
        stale_mask[stale] = True
        drop = press[stale_mask[tb] & (sim.rng.random(len(press)) < 0.08)]
        Z.state[drop] = Z_IDLE
        Z.tb[drop] = -1
    ab = bl[active & ~sim.b_breached[bl]]
    if len(ab):
        p = push[ab].astype(np.float32)
        hold = wb["hold"][ab]
        # a few at the door wear a house down; a crowd above what the walls can hold breaks them
        dmg = cfg.breach_damage_rate * np.maximum(0.0, p - hold) + cfg.attrition_rate * p * (10.0 / hold)
        sim.b_hp[ab] -= dmg
        broke = ab[sim.b_hp[ab] <= 0]
        for b in broke:
            sim.on_breach(int(b))
            if kb.any():
                sim.specials.breach(int(b), press[tb == b])
    # pour into breached, occupied buildings
    entry = bl[sim.b_breached[bl] & (sim.b_occ[bl] > 0) & (sim.b_hold_until[bl] <= sim.tick)]
    if len(entry):
        emask = np.zeros(sim.world.n_b, bool)
        emask[entry] = True
        cand = press[emask[tb]]
        if len(cand):
            # cap entries per building per tick
            order = np.argsort(Z.tb[cand], kind="stable")
            cand = cand[order]
            tbc = Z.tb[cand]
            first = np.searchsorted(tbc, tbc)
            rank = np.arange(len(cand)) - first
            go = cand[rank < cfg.enter_rate_per_tick]
            Z.b[go] = Z.tb[go]
            Z.floor[go] = 0
            Z.state[go] = Z_INSIDE
            Z.x[go] = wb["x"][Z.b[go]]
            Z.y[go] = wb["y"][Z.b[go]]
