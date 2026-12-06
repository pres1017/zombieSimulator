"""Hordes: crowds of the dead tracked as things with a name and a history.

Every few hours the outdoor dead are counted on a coarse grid; touching cells
with a few zombies each form a crowd, and a crowd of `horde_min_size` or more
is a horde. Hordes keep their id from one count to the next by who is in them,
so the log can say that horde 12 formed east of Kerens, was drawn west by
gunshots that Dale Ruiz fired, merged with horde 15, laid siege to the church
and broke in, and finally thinned out on day 40.

Events: horde_formed, horde_split, horde_merged, horde_grew, horde_moved,
horde_siege, horde_dispersed. Bites, zombie kills and breaches carry the horde
id (`h`) of the dead involved, which is how the director links a death to the
noise that brought the horde.
"""
from __future__ import annotations

import math

import numpy as np
from scipy import ndimage

from .constants import Z_PRESS

MILESTONES = (100, 250, 500, 1000, 2500, 5000, 10000)


class Hordes:
    EVERY = 36                       # ticks between counts (3 hours)

    def __init__(self, sim):
        self.sim = sim
        zc = sim.cfg.zombies
        self.min_size = int(zc.get("horde_min_size", 40))
        self.cell = float(zc.get("horde_cell_m", 250.0))
        self.min_cell = int(zc.get("horde_cell_min", 3))
        self.move_log_m = float(zc.get("horde_move_log_m", 2000.0))
        self.next_id = 1
        self.h: dict[int, dict] = {}         # live hordes
        self.sieges: set = set()             # (horde, building) already logged
        w = sim.world
        self.nx = int(math.ceil(w.width / self.cell))
        self.ny = int(math.ceil(w.height / self.cell))
        self.snd_name = {v: k for k, v in sim.SND.items()}

    # ------------------------------------------------------------ queries
    def of_zombie(self, z: int) -> int:
        return int(self.sim.Z.horde[z]) if z >= 0 else -1

    def at_building(self, b: int) -> int:
        """The horde most of the dead pressing on building b belong to, or -1."""
        Z = self.sim.Z
        n = Z.n
        m = Z.alive[:n] & (Z.tb[:n] == b) & (Z.horde[:n] >= 0)
        if not m.any():
            return -1
        v, c = np.unique(Z.horde[:n][m], return_counts=True)
        return int(v[np.argmax(c)])

    def drawn_by(self, members: np.ndarray, since: int):
        """What set most of these dead walking since tick `since`: a dict for the log, or None."""
        sim = self.sim
        Z = sim.Z
        m = members[(Z.lure_t[members] >= since) & (Z.lure_k[members] >= 0)]
        if len(m) < max(5, len(members) // 10):
            return None
        keys = Z.lure_k[m].astype(np.int64) * 1_000_003 + (Z.lure_b[m].astype(np.int64) + 1)
        v, c = np.unique(keys, return_counts=True)
        top = int(v[np.argmax(c)])
        k, b = top // 1_000_003, top % 1_000_003 - 1
        pick = m[keys == top]
        z = int(pick[np.argmax(Z.lure_t[pick])])
        out = {"sound": self.snd_name.get(int(k), "noise"), "n": int(c.max())}
        if b >= 0:
            out["bld"] = int(b)
        src = sim.noise_source(int(k), float(Z.lure_x[z]), float(Z.lure_y[z]), int(Z.lure_t[z]))
        if src is not None and src[0] >= 0:
            out["by"] = int(src[0])
        out["x"], out["y"] = round(float(Z.lure_x[z])), round(float(Z.lure_y[z]))
        return out

    # ------------------------------------------------------------ the count
    def step(self) -> None:
        sim = self.sim
        if sim.tick % self.EVERY:
            return
        Z = sim.Z
        n = Z.n
        if n == 0:
            return
        out = np.flatnonzero(Z.alive[:n] & (Z.b[:n] < 0))
        old = Z.horde[out].copy()
        comps = []
        keep = max(10, self.min_size // 2)        # an existing horde lives on down to half the size
        if len(out) >= keep:
            cx = np.clip((Z.x[out] / self.cell).astype(np.int64), 0, self.nx - 1)
            cy = np.clip((Z.y[out] / self.cell).astype(np.int64), 0, self.ny - 1)
            cnt = np.zeros((self.ny, self.nx), np.int32)
            np.add.at(cnt, (cy, cx), 1)
            lab, nl = ndimage.label(cnt >= self.min_cell, structure=np.ones((3, 3), int))
            zl = lab[cy, cx]
            sizes = np.bincount(zl, minlength=nl + 1)
            sizes[0] = 0
            order = np.argsort(zl, kind="stable")
            starts = np.searchsorted(zl[order], np.arange(nl + 2))
            for L in np.flatnonzero(sizes >= keep):
                sel = order[starts[L]:starts[L + 1]]
                comps.append((out[sel], old[sel]))
        comps.sort(key=lambda c: -len(c[0]))
        claimed: dict[int, int] = {}
        found = []
        for members, prev in comps:
            pv = prev[prev >= 0]
            hid, parent = None, None
            if len(pv):
                vals, cts = np.unique(pv, return_counts=True)
                for k in np.argsort(-cts):
                    h = int(vals[k])
                    if h not in self.h:
                        continue
                    if h in claimed:
                        parent = parent or h
                        continue
                    if cts[k] >= 0.25 * min(len(members), self.h[h]["n"]):
                        hid = h
                        break
            if hid is None:
                if len(members) < self.min_size:
                    continue
                hid = self._new(members, parent)
            claimed[hid] = len(members)
            Z.horde[members] = hid
            found.append((hid, members, prev))
        # hordes that were absorbed into another, or thinned out (missing from two counts running)
        for h in [h for h in self.h if h not in claimed]:
            info = self.h[h]
            info["miss"] = info.get("miss", 0) + 1
            if info["miss"] < 2:
                continue
            self.h.pop(h)
            if not info["ok"]:
                continue
            into = -1
            for hid, members, prev in found:
                if (prev == h).sum() >= 0.4 * info["n"]:
                    into = hid
                    break
            day = round(sim.tick / sim.ticks_per_day, 1)
            if into >= 0 and self.h.get(into, {}).get("ok"):
                sim.log.ev("horde_merged", h=h, into=into, n=info["n"], place=self._place(info["x"], info["y"]))
            else:
                sim.log.ev("horde_dispersed", h=h, peak=info["peak"], n=info["n"],
                           days=round(day - info["born"] / sim.ticks_per_day, 1), place=self._place(info["x"], info["y"]))
        for hid, members, prev in found:
            self._update(hid, members)

    def _place(self, x: float, y: float) -> str:
        return self.sim.world.describe_place(float(x), float(y))

    def _new(self, members, parent) -> int:
        sim = self.sim
        Z = sim.Z
        hid = self.next_id
        self.next_id += 1
        x, y = float(Z.x[members].mean()), float(Z.y[members].mean())
        self.h[hid] = {"n": len(members), "peak": len(members), "x": x, "y": y, "lx": x, "ly": y,
                       "born": sim.tick, "moved": sim.tick, "mile": 0, "ok": False, "seen": 0,
                       "parent": parent, "why": self.drawn_by(members, sim.tick - 2 * self.EVERY)}
        return hid

    def _announce(self, hid: int) -> None:
        """A horde that held together for two counts gets its first log line."""
        sim = self.sim
        info = self.h[hid]
        info["ok"] = True
        ev = {"h": hid, "n": info["n"], "x": round(info["x"]), "y": round(info["y"]),
              "place": self._place(info["x"], info["y"])}
        if info["why"]:
            ev["drawn"] = info["why"]
        par = info["parent"]
        if par is not None and self.h.get(par, {}).get("ok"):
            sim.log.ev("horde_split", frm=par, **ev)
        else:
            sim.log.ev("horde_formed", **ev)

    def _update(self, hid: int, members) -> None:
        sim = self.sim
        Z = sim.Z
        info = self.h[hid]
        n = len(members)
        x, y = float(Z.x[members].mean()), float(Z.y[members].mean())
        info.update(n=n, x=x, y=y, peak=max(info["peak"], n), miss=0)
        info["seen"] += 1
        if not info["ok"]:
            if info["seen"] >= 2 and n >= self.min_size:
                self._announce(hid)
            else:
                return
        while info["mile"] < len(MILESTONES) and n >= MILESTONES[info["mile"]]:
            if MILESTONES[info["mile"]] > info.get("logged_peak", 0) and n >= 2 * self.min_size:
                sim.log.ev("horde_grew", h=hid, n=n, size=MILESTONES[info["mile"]], place=self._place(x, y))
                info["logged_peak"] = MILESTONES[info["mile"]]
            info["mile"] += 1
        d = math.hypot(x - info["lx"], y - info["ly"])
        if d >= self.move_log_m:
            ev = {"h": hid, "n": n, "km": round(d / 1000, 1), "frm": self._place(info["lx"], info["ly"]),
                  "to": self._place(x, y), "x": round(x), "y": round(y),
                  "hours": round((sim.tick - info["moved"]) * sim.dt_min / 60)}
            why = self.drawn_by(members, info["moved"])
            if why:
                ev["drawn"] = why
            sim.log.ev("horde_moved", **ev)
            info.update(lx=x, ly=y, moved=sim.tick)
        # at the walls of a building with people in it
        pr = members[Z.state[members] == Z_PRESS]
        if len(pr) >= 20:
            v, c = np.unique(Z.tb[pr], return_counts=True)
            k = int(np.argmax(c))
            b = int(v[k])
            if b >= 0 and c[k] >= 20 and sim.b_occ[b] > 0 and (hid, b) not in self.sieges:
                self.sieges.add((hid, b))
                ev = {"h": hid, "bld": b, "n": int(c[k]), "inside": int(sim.b_occ[b]),
                      "name": sim.world.building_label(b)}
                why = self.drawn_by(pr[Z.tb[pr] == b], sim.tick - 2 * sim.ticks_per_day)
                if why:
                    ev["drawn"] = why
                sim.log.ev("horde_siege", **ev)
