"""Footprints for a map that has no real building outlines (the synthetic county).

The sim knows each building only as a point. To draw it, the viewer gives it a
rectangle of the right size for its use, turned to face its road. On its own that
puts some houses on the road or on top of a neighbour where streets meet, so each
rectangle is nudged a few metres clear (never far from where the sim has it) and,
if that is not enough, made a little smaller. Drawing only: the sim is untouched.
"""
from __future__ import annotations

import math

import numpy as np
from scipy.spatial import cKDTree

# footprint (width along the road, depth) in metres by building type
FOOT = {0: (13, 10), 1: (34, 18), 2: (16, 12), 3: (9, 7), 4: (45, 30), 5: (16, 12), 6: (18, 14),
        7: (14, 12), 8: (90, 55), 9: (22, 16), 10: (70, 40), 11: (24, 16), 12: (22, 16), 13: (90, 50),
        14: (130, 70), 15: (32, 22), 16: (24, 18), 17: (20, 14), 18: (18, 14), 19: (16, 12), 20: (40, 14),
        21: (50, 24), 22: (6, 6), 23: (6, 5), 24: (12, 6)}
HIDDEN = {22, 23}            # bunkers and sheds are drawn with their building
HOMES = {0, 2, 3}            # houses, farmhouses, cabins: sized by household, with some variety
ROAD_HALF = {0: 6.0, 1: 4.5, 2: 3.5, 3: 3.0, 4: 2.0}   # half the drawn width, by road class
CLEAR = 1.5                  # metres kept clear of the road edge
MAX_SHIFT = 10.0             # how far a footprint may move from the sim's point
MIN_SCALE = 0.55


def _hash01(i: np.ndarray, salt: float) -> np.ndarray:
    """A steady pseudo-random number in [0, 1) per building."""
    v = np.sin(i * 12.9898 + salt * 78.233) * 43758.5453
    return v - np.floor(v)


def _corners(x, y, a, w, d):
    c, s = math.cos(a), math.sin(a)
    out = []
    for u, v in ((-w / 2, -d / 2), (w / 2, -d / 2), (w / 2, d / 2), (-w / 2, d / 2)):
        out.append((x + u * c - v * s, y + u * s + v * c))
    return np.array(out)


def _samples(x, y, a, w, d):
    """Corners, edge midpoints and the middle of a footprint."""
    k = _corners(x, y, a, w, d)
    mids = (k + np.roll(k, -1, axis=0)) / 2
    return np.vstack([k, mids, [[x, y]]])


def _overlap(p, q) -> bool:
    """Do two convex quadrilaterals overlap (separating axis test)?"""
    for poly in (p, q):
        for k in range(4):
            ex, ey = poly[(k + 1) % 4] - poly[k]
            nx, ny = -ey, ex
            pa = p @ (nx, ny)
            qa = q @ (nx, ny)
            if pa.max() <= qa.min() or qa.max() <= pa.min():
                return False
    return True


def layout(bx, by, btype, bcap, node_x, node_y, e_u, e_v, e_class):
    """x, y, angle, width, depth of a footprint for every building."""
    n = len(bx)
    bx = np.asarray(bx, np.float64)
    by = np.asarray(by, np.float64)
    t = np.asarray(btype).astype(int)
    m = np.asarray(e_u) < np.asarray(e_v)
    ax, ay = node_x[e_u[m]].astype(np.float64), node_y[e_u[m]].astype(np.float64)
    bx2, by2 = node_x[e_v[m]].astype(np.float64), node_y[e_v[m]].astype(np.float64)
    half = np.array([ROAD_HALF.get(int(c), 3.0) for c in e_class[m]]) + CLEAR
    # points every 20 m along each road, to find the roads near a building quickly
    sx, sy, sid = [], [], []
    for k in range(len(ax)):
        L = math.hypot(bx2[k] - ax[k], by2[k] - ay[k])
        q = max(2, int(L / 20) + 1)
        f = np.linspace(0, 1, q)
        sx.append(ax[k] + (bx2[k] - ax[k]) * f)
        sy.append(ay[k] + (by2[k] - ay[k]) * f)
        sid.append(np.full(q, k))
    seg_tree = cKDTree(np.column_stack([np.concatenate(sx), np.concatenate(sy)]))
    seg_of = np.concatenate(sid)

    def near_segs(x, y, r):
        return np.unique(seg_of[seg_tree.query_ball_point((x, y), r + 15)])

    def seg_dist(px, py, segs):
        """Distance from points to segments: (points x segs) distances and nearest points."""
        dx, dy = bx2[segs] - ax[segs], by2[segs] - ay[segs]
        L2 = np.maximum(dx * dx + dy * dy, 1e-9)
        f = np.clip(((px[:, None] - ax[segs]) * dx + (py[:, None] - ay[segs]) * dy) / L2, 0, 1)
        qx, qy = ax[segs] + dx * f, ay[segs] + dy * f
        return np.hypot(px[:, None] - qx, py[:, None] - qy), qx, qy

    # size and heading
    w = np.array([FOOT.get(int(k), (12, 10))[0] for k in t], np.float64)
    d = np.array([FOOT.get(int(k), (12, 10))[1] for k in t], np.float64)
    ids = np.arange(n, dtype=np.float64)
    home = np.isin(t, list(HOMES))
    hh = np.clip(np.sqrt(np.maximum(np.asarray(bcap, np.float64), 1) / 6.0), 0.85, 1.2)
    size = np.where(home, hh * (0.88 + 0.24 * _hash01(ids, 1)), 0.95 + 0.1 * _hash01(ids, 1))
    w *= size
    d *= np.where(home, 0.9 + 0.2 * _hash01(ids, 2), 1.0) * size
    ang = np.zeros(n)
    for i in range(n):
        segs = near_segs(bx[i], by[i], 60)
        if not len(segs):
            _, k = seg_tree.query((bx[i], by[i]))
            segs = np.array([seg_of[k]])
        dist, _, _ = seg_dist(np.array([bx[i]]), np.array([by[i]]), segs)
        s = segs[int(dist[0].argmin())]
        ang[i] = math.atan2(by2[s] - ay[s], bx2[s] - ax[s])

    x, y = bx.copy(), by.copy()
    scale = np.ones(n)
    live = np.array([k not in HIDDEN and k != 24 for k in t])     # docks sit on the water's edge
    radius = np.hypot(w, d) / 2
    for _ in range(16):
        moved = False
        # off the road
        for i in np.flatnonzero(live):
            W_, D_ = w[i] * scale[i], d[i] * scale[i]
            segs = near_segs(x[i], y[i], radius[i] * scale[i])
            if not len(segs):
                continue
            pts = _samples(x[i], y[i], ang[i], W_, D_)
            dist, qx, qy = seg_dist(pts[:, 0], pts[:, 1], segs)
            pen = half[segs][None, :] - dist
            if pen.max() <= 0:
                continue
            p, s = np.unravel_index(pen.argmax(), pen.shape)
            vx, vy = x[i] - qx[p, s], y[i] - qy[p, s]
            nv = math.hypot(vx, vy)
            if nv < 1e-6:     # sitting on the road's centre line: step off to the side it faces
                vx, vy, nv = -math.sin(ang[i]), math.cos(ang[i]), 1.0
            step = min(pen[p, s] + 0.2, 1.6 * MAX_SHIFT - math.hypot(x[i] - bx[i], y[i] - by[i]))
            if step > 0.05:
                x[i] += vx / nv * step
                y[i] += vy / nv * step
            elif scale[i] > MIN_SCALE:
                scale[i] = max(MIN_SCALE, scale[i] * 0.9)
            moved = True
        # off each other: the smaller one gives way
        tree = cKDTree(np.column_stack([x, y]))
        for i, j in tree.query_pairs(float((radius * 2).max())):
            if not (live[i] and live[j]) or math.hypot(x[i] - x[j], y[i] - y[j]) > (radius[i] * scale[i] + radius[j] * scale[j]):
                continue
            pi = _corners(x[i], y[i], ang[i], w[i] * scale[i], d[i] * scale[i])
            pj = _corners(x[j], y[j], ang[j], w[j] * scale[j], d[j] * scale[j])
            if not _overlap(pi, pj):
                continue
            k, o = (i, j) if w[i] * d[i] * scale[i] ** 2 <= w[j] * d[j] * scale[j] ** 2 else (j, i)
            vx, vy = x[k] - x[o], y[k] - y[o]
            nv = math.hypot(vx, vy) or 1.0
            # a house in a school's or factory's yard may step further aside
            big = w[o] * d[o] * scale[o] ** 2 > 5 * w[k] * d[k] * scale[k] ** 2
            room = (2.5 if big else 1.0) * MAX_SHIFT - math.hypot(x[k] - bx[k], y[k] - by[k])
            if room > 1.0:
                x[k] += vx / nv * 1.5
                y[k] += vy / nv * 1.5
            elif scale[k] > MIN_SCALE:
                scale[k] = max(MIN_SCALE, scale[k] * 0.9)
            moved = True
        if not moved:
            break
    return x, y, ang, w * scale, d * scale
