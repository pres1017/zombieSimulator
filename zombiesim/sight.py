"""Line of sight across the county, for shooting at range.

A coarse grid (`sight.cell_m`, 50 m) built once from the buildings: how much of each cell is under a
roof, and how tall the tallest roof in it is (floors x 3.2 m, plus the roof). A sight line from an
eye (a window, a roof, a man standing in a field) to a target is walked cell by cell: wherever the
line runs below the roofs of a cell, the buildings there may stand in the way, as likely as they
cover the cell. Out past the buildings, the tree lines, fences, parked trucks and the roll of the
ground take their share too (`sight.clutter_m`): the county is flat, but not a billiard table.

It's a chance, not a ray cast: at five-minute ticks, a shooter takes the shot when the line is clear
and doesn't when it isn't, which is what matters.
"""
from __future__ import annotations

import math

import numpy as np

FLOOR_M = 3.2
EYE_M = 1.6


class Sight:
    def __init__(self, world, cfg=None):
        c = (cfg.get("sight") if cfg is not None else None) or {}
        self.cell = float(c.get("cell_m", 50.0))
        self.clutter = float(c.get("clutter_m", 900.0))
        self.block = float(c.get("block", 1.2))
        self.nx = int(math.ceil(world.width / self.cell))
        self.ny = int(math.ceil(world.height / self.cell))
        n = self.nx * self.ny
        self.cover = np.zeros(n, np.float32)
        self.roof = np.zeros(n, np.float32)
        b = world.b
        nb = int(world.n_b)
        if nb == 0:
            return
        foot = getattr(world, "foot", None) or {}
        if len(foot.get("fw", ())) == nb and len(foot.get("fd", ())) == nb:
            fw = foot["fw"].astype(np.float64)
            fd = foot["fd"].astype(np.float64)
        else:
            side = np.sqrt(np.maximum(40.0, b["cap"].astype(np.float64) * 25.0))
            fw = fd = side
        h = b["floors"].astype(np.float64) * FLOOR_M + 1.0
        area = fw * fd
        x, y = b["x"].astype(np.float64), b["y"].astype(np.float64)
        # a big building spreads over every cell its footprint touches
        r = np.maximum(fw, fd) / 2.0
        small = r <= self.cell / 2
        ci = self._cells(x[small], y[small])
        np.add.at(self.cover, ci, (area[small] / self.cell ** 2).astype(np.float32))
        np.maximum.at(self.roof, ci, h[small].astype(np.float32))
        for k in np.flatnonzero(~small).tolist():
            x0, x1 = int((x[k] - r[k]) // self.cell), int((x[k] + r[k]) // self.cell)
            y0, y1 = int((y[k] - r[k]) // self.cell), int((y[k] + r[k]) // self.cell)
            xs = np.arange(max(0, x0), min(self.nx - 1, x1) + 1)
            ys = np.arange(max(0, y0), min(self.ny - 1, y1) + 1)
            if not len(xs) or not len(ys):
                continue
            idx = (ys[:, None] * self.nx + xs[None, :]).ravel()
            share = area[k] / (len(idx) * self.cell ** 2)
            self.cover[idx] += np.float32(share)
            np.maximum.at(self.roof, idx, np.float32(h[k]))
        np.clip(self.cover, 0.0, 1.0, out=self.cover)

    def _cells(self, x, y):
        cx = np.clip((np.asarray(x) // self.cell).astype(np.int64), 0, self.nx - 1)
        cy = np.clip((np.asarray(y) // self.cell).astype(np.int64), 0, self.ny - 1)
        return cy * self.nx + cx

    def p_clear(self, x0: float, y0: float, h0: float, x1: float, y1: float, h1: float = EYE_M,
                skip0: float = 20.0, skip1: float = 8.0) -> float:
        """The chance the line from an eye at (x0, y0, h0 m up) to a target at (x1, y1, h1) is clear.
        The first `skip0` m (their own building, their own yard) and the last `skip1` don't count."""
        d = math.hypot(x1 - x0, y1 - y0)
        if d <= skip0 + skip1:
            return 1.0
        n = int((d - skip0 - skip1) // self.cell) + 1
        t = (skip0 + (np.arange(n) + 0.5) * ((d - skip0 - skip1) / n)) / d
        xs = x0 + (x1 - x0) * t
        ys = y0 + (y1 - y0) * t
        idx = self._cells(xs, ys)
        line = h0 + (h1 - h0) * t
        under = self.roof[idx] > line
        if under.any():
            blk = np.minimum(0.95, self.block * self.cover[idx][under])
            p = float(np.prod(1.0 - blk))
        else:
            p = 1.0
        # tree lines, fences, the lie of the ground: less of it in the way from up high
        lift = 1.0 + max(0.0, h0 - EYE_M) / 6.0
        return p * math.exp(-d / (self.clutter * lift))


def eye_height(sim, i: int, roof: bool = False) -> float:
    """How high person i's eyes are: on the ground, at a window on their floor, or up on the roof."""
    H = sim.H
    b = int(H.b[i])
    if b < 0 or H.mode[i] != 0:
        return EYE_M
    floors = int(sim.world.b["floors"][b])
    if roof:
        return floors * FLOOR_M + EYE_M
    return int(H.floor[i]) * FLOOR_M + EYE_M
