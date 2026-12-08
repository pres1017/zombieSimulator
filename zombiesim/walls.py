"""Building walls, as far as a 5-minute tick can honor them.

A walker covers 135-400 m between ticks, so walls can't steer every step without sub-stepping;
what this keeps true is where people and the dead *stand*: nobody outdoors comes to rest on a
roof. The dead pressing on a house stand around its walls (on the side they came from), the
dead wandering out of a breached house come out through a wall, and anyone stopped outdoors
inside a footprint (other than the building they are trying to get into) is moved to its
nearest wall.

Footprints are each building's oriented rectangle from the map (`world.foot`: fw, fd, fang).
A world without footprints (the synthetic test county) has no walls.
"""
from __future__ import annotations

import numpy as np
from scipy.spatial import cKDTree


class Walls:
    def __init__(self, world):
        foot = getattr(world, "foot", None) or {}
        n = int(world.n_b)
        self.on = bool(foot) and n > 0 and all(len(foot.get(k, ())) == n for k in ("fw", "fd"))
        if not self.on:
            return
        b = world.b
        self.cx = b["x"].astype(np.float64)
        self.cy = b["y"].astype(np.float64)
        ang = foot["fang"].astype(np.float64) if "fang" in foot else np.zeros(n)
        self.c = np.cos(ang)
        self.s = np.sin(ang)
        self.hw = np.maximum(0.5, foot["fw"].astype(np.float64) / 2.0)
        self.hd = np.maximum(0.5, foot["fd"].astype(np.float64) / 2.0)
        diag = np.hypot(self.hw, self.hd)
        self.rmax = float(min(200.0, np.percentile(diag, 99.9))) if n else 0.0
        self.tree = cKDTree(np.column_stack([self.cx, self.cy]))
        self.n = n

    def _local(self, x, y, b):
        dx, dy = x - self.cx[b], y - self.cy[b]
        return dx * self.c[b] + dy * self.s[b], -dx * self.s[b] + dy * self.c[b]

    def _world(self, u, v, b):
        return (self.cx[b] + u * self.c[b] - v * self.s[b], self.cy[b] + u * self.s[b] + v * self.c[b])

    def push_out(self, x, y, skip=None, margin: float = 1.0, k: int = 3):
        """Move points that stand inside a footprint (other than `skip`, per point) to its nearest wall.
        Returns new (x, y) arrays and a mask of the points moved."""
        x = np.asarray(x, np.float64).copy()
        y = np.asarray(y, np.float64).copy()
        moved = np.zeros(len(x), bool)
        if not self.on or len(x) == 0:
            return x, y, moved
        _, idx = self.tree.query(np.column_stack([x, y]), k=k, distance_upper_bound=self.rmax)
        idx = idx.reshape(len(x), -1)
        for col in range(idx.shape[1]):
            bi = idx[:, col]
            ok = bi < self.n
            if skip is not None:
                ok &= bi != skip
            if not ok.any():
                continue
            pi = np.flatnonzero(ok)
            b = bi[ok]
            u, v = self._local(x[pi], y[pi], b)
            pu, pv = self.hw[b] - np.abs(u), self.hd[b] - np.abs(v)
            ins = (pu > 0) & (pv > 0)
            if not ins.any():
                continue
            pi, b, u, v, pu, pv = pi[ins], b[ins], u[ins], v[ins], pu[ins], pv[ins]
            # out through the nearer face
            alu = pu <= pv
            su = np.where(u >= 0, 1.0, -1.0)
            sv = np.where(v >= 0, 1.0, -1.0)
            u = np.where(alu, su * (self.hw[b] + margin), u)
            v = np.where(alu, v, sv * (self.hd[b] + margin))
            x[pi], y[pi] = self._world(u, v, b)
            moved[pi] = True
        return x, y, moved

    def at_wall(self, b, fx, fy, rng, spread: float = 3.0):
        """Points just outside building(s) b's walls, on the side facing (fx, fy): where the dead
        coming from there stand to press on it."""
        b = np.asarray(b, np.int64)
        fx = np.asarray(fx, np.float64)
        fy = np.asarray(fy, np.float64)
        if not self.on or len(b) == 0:
            return fx, fy
        u, v = self._local(fx, fy, b)
        dead_center = (np.abs(u) < 1e-3) & (np.abs(v) < 1e-3)
        u = np.where(dead_center, rng.uniform(-1, 1, len(b)) * self.hw[b] + 1e-3, u)
        # scale the direction from the center out to the rectangle's edge
        t = 1.0 / np.maximum(np.maximum(np.abs(u) / self.hw[b], np.abs(v) / self.hd[b]), 1e-6)
        u, v = u * t, v * t
        # a little way off the wall, a little along it
        out = rng.uniform(0.5, spread, len(b))
        n_u = np.where(np.abs(u) / self.hw[b] >= np.abs(v) / self.hd[b], np.sign(u), 0.0)
        n_v = np.where(n_u == 0, np.sign(v), 0.0)
        u = u + n_u * out + (n_u == 0) * rng.normal(0, spread, len(b))
        v = v + n_v * out + (n_v == 0) * rng.normal(0, spread, len(b))
        return self._world(u, v, b)
