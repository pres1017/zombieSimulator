"""Sound (and light) field.

Every tick, emitters are collected (engines, gunshots, dogs, screams, talking
that leaks out of a building...). Each emitter has a range; perceived
loudness falls off linearly to zero at that range. The field stores, per
cell, the loudest perceived sound and where it came from, so a zombie in that
cell knows which way to walk. Stamping is vectorized per range class.

Light uses the same machinery in a second field that zombies only consult at
night and only when they hear nothing.
"""
from __future__ import annotations

import math

import numpy as np


class Field:
    def __init__(self, width: float, height: float, cell: float, falloff: float = 0.8, record_min_range: float = 0.0):
        self.cell = cell
        self.record_min_range = record_min_range   # > 0: keep loud emitters for the viewer
        self.recorded: list = []
        self.falloff = falloff       # how fast loudness fades toward the edge of the range
        self.nx = int(math.ceil(width / cell))
        self.ny = int(math.ceil(height / cell))
        n = self.nx * self.ny
        self.level = np.zeros(n, dtype=np.float32)
        self.sx = np.zeros(n, dtype=np.float32)
        self.sy = np.zeros(n, dtype=np.float32)
        self.sb = np.full(n, -1, dtype=np.int32)     # source building (or -1)
        self.kind = np.zeros(n, dtype=np.int16)
        self._offsets: dict[int, tuple] = {}
        self._touched = np.zeros(0, dtype=np.int64)
        self.clear_emitters()

    # ---------------------------------------------------------------- emitters
    def clear_emitters(self) -> None:
        self.ex: list[float] = []
        self.ey: list[float] = []
        self.er: list[float] = []
        self.el: list[float] = []
        self.eb: list[int] = []
        self.ek: list[int] = []
        self.batches: list[tuple] = []

    def emit(self, x: float, y: float, rng_m: float, loud: float, kind: int = 0, src_b: int = -1) -> None:
        self.ex.append(float(x))
        self.ey.append(float(y))
        self.er.append(float(rng_m))
        self.el.append(float(loud))
        self.eb.append(int(src_b))
        self.ek.append(int(kind))

    def emit_many(self, xs, ys, rng_m: float, louds, kind: int = 0, src_b=None) -> None:
        xs = np.asarray(xs, dtype=np.float32)
        if len(xs) == 0:
            return
        ys = np.asarray(ys, dtype=np.float32)
        louds = np.broadcast_to(np.asarray(louds, dtype=np.float32), xs.shape)
        sb = np.full(xs.shape, -1, np.int32) if src_b is None else np.asarray(src_b, dtype=np.int32)
        self.batches.append((xs, ys, float(rng_m), louds, sb, int(kind)))

    # ---------------------------------------------------------------- build
    def _disk(self, r_m: float):
        rc = int(math.ceil(r_m / self.cell))
        hit = self._offsets.get(rc)
        if hit is None:
            dy, dx = np.mgrid[-rc:rc + 1, -rc:rc + 1]
            d = np.hypot(dx, dy) * self.cell
            m = d <= rc * self.cell + 1e-6
            hit = (dx[m].astype(np.int32), dy[m].astype(np.int32), d[m].astype(np.float32))
            self._offsets[rc] = hit
        return hit

    def build(self) -> int:
        """Stamp all emitters collected since the last build. Returns emitter count."""
        if len(self._touched):
            self.level[self._touched] = 0.0
            self.sb[self._touched] = -1
        groups: dict[float, list] = {}
        if self.ex:
            xs = np.array(self.ex, np.float32)
            ys = np.array(self.ey, np.float32)
            rs = np.array(self.er, np.float32)
            ls = np.array(self.el, np.float32)
            bs = np.array(self.eb, np.int32)
            ks = np.array(self.ek, np.int16)
            for r in np.unique(rs):
                m = rs == r
                groups.setdefault(float(r), []).append((xs[m], ys[m], ls[m], bs[m], ks[m]))
        for xs, ys, r, ls, bs, k in self.batches:
            groups.setdefault(r, []).append((xs, ys, ls, bs, np.full(xs.shape, k, np.int16)))
        if self.record_min_range > 0:
            for r, gl in groups.items():
                if r >= self.record_min_range:
                    for g in gl:
                        self.recorded.append(np.stack([g[0], g[1], np.full(len(g[0]), r, np.float32),
                                                       g[4].astype(np.float32)], axis=1))
        n_em = sum(len(g[0]) for gl in groups.values() for g in gl)
        if n_em == 0:
            self._touched = np.zeros(0, dtype=np.int64)
            self.clear_emitters()
            return 0
        all_idx, all_lev, all_sx, all_sy, all_sb, all_k = [], [], [], [], [], []
        for r, gl in groups.items():
            xs = np.concatenate([g[0] for g in gl])
            ys = np.concatenate([g[1] for g in gl])
            ls = np.concatenate([g[2] for g in gl])
            bs = np.concatenate([g[3] for g in gl])
            ks = np.concatenate([g[4] for g in gl])
            if r < self.cell * 0.75:
                # shorter than a cell: only its own cell, at reduced loudness
                dx = np.zeros(1, np.int32)
                dy = np.zeros(1, np.int32)
                dd = np.array([self.cell * 0.5], np.float32)
                fall = np.array([max(0.15, 1.0 - self.cell * 0.5 / max(r, 1.0))], np.float32)
            else:
                dx, dy, dd = self._disk(r)
                fall = np.clip(1.0 - dd / r, 0.0, 1.0) ** self.falloff
            cx = (xs / self.cell).astype(np.int32)
            cy = (ys / self.cell).astype(np.int32)
            gx = cx[:, None] + dx[None, :]
            gy = cy[:, None] + dy[None, :]
            lev = ls[:, None] * fall[None, :]
            ok = (gx >= 0) & (gx < self.nx) & (gy >= 0) & (gy < self.ny) & (lev > 0.0)
            idx = (gy * self.nx + gx)[ok]
            all_idx.append(idx)
            all_lev.append(lev[ok])
            rep = ok.sum(axis=1)
            all_sx.append(np.repeat(xs, rep))
            all_sy.append(np.repeat(ys, rep))
            all_sb.append(np.repeat(bs, rep))
            all_k.append(np.repeat(ks, rep))
        idx = np.concatenate(all_idx).astype(np.int64)
        lev = np.concatenate(all_lev)
        np.maximum.at(self.level, idx, lev)
        win = lev >= self.level[idx] - 1e-7
        widx = idx[win]
        self.sx[widx] = np.concatenate(all_sx)[win]
        self.sy[widx] = np.concatenate(all_sy)[win]
        self.sb[widx] = np.concatenate(all_sb)[win]
        self.kind[widx] = np.concatenate(all_k)[win]
        self._touched = idx
        self.clear_emitters()
        return n_em

    # ---------------------------------------------------------------- queries
    def cells(self, xs, ys) -> np.ndarray:
        if type(xs) in (float, int, np.float32, np.float64) and type(ys) in (float, int, np.float32, np.float64):
            # one point: plain Python is ~20x cheaper than the array path
            cx = min(self.nx - 1, max(0, int(xs / self.cell)))
            cy = min(self.ny - 1, max(0, int(ys / self.cell)))
            return cy * self.nx + cx
        cx = np.clip((np.asarray(xs) / self.cell).astype(np.int64), 0, self.nx - 1)
        cy = np.clip((np.asarray(ys) / self.cell).astype(np.int64), 0, self.ny - 1)
        return cy * self.nx + cx

    def sample(self, xs, ys):
        c = self.cells(xs, ys)
        return self.level[c], self.sx[c], self.sy[c], self.sb[c], self.kind[c]

    def level_at(self, x: float, y: float) -> float:
        return float(self.level[self.cells(x, y)])
