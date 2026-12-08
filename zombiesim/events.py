"""Event log (gzipped JSONL) and position snapshots for the viewer.

Every line is one event: {"t": tick, "k": kind, ...}. Person ids are "a",
other people "b", buildings "bld", zombies "z", vehicles "v". The viewer and
the story miner only ever read these files.
"""
from __future__ import annotations

import gzip
import json
from pathlib import Path

import numpy as np


def _np_default(o):
    if isinstance(o, np.bool_):
        return bool(o)
    if isinstance(o, np.integer):
        return int(o)
    if isinstance(o, np.floating):
        return round(float(o), 2)
    if isinstance(o, (np.ndarray, set, tuple)):
        return [_np_default(x) if isinstance(x, np.generic) else x for x in list(o)]
    raise TypeError(type(o).__name__)


class EventLog:
    def __init__(self, out_dir: Path | None, clock, append: bool = False):
        self.clock = clock
        self.n = 0
        self.counts: dict[str, int] = {}
        self._f = None
        self._buf: list[str] = []
        if out_dir is not None:
            out_dir.mkdir(parents=True, exist_ok=True)
            # append: a branched run continues the log its parent wrote (a second gzip member).
            # Light compression: the log is written far more often than it is read.
            self._f = gzip.open(out_dir / "events.jsonl.gz", "at" if append else "wt", encoding="utf-8", compresslevel=1)

    def ev(self, _k: str, **kw) -> None:
        kind = _k
        self.n += 1
        self.counts[kind] = self.counts.get(kind, 0) + 1
        if self._f is None:
            return
        rec = {"t": self.clock(), "k": kind}
        for k, v in kw.items():
            if v is None:
                continue
            if isinstance(v, (np.integer,)):
                v = int(v)
            elif isinstance(v, (np.floating,)):
                v = round(float(v), 2)
            elif isinstance(v, float):
                v = round(v, 2)
            rec[k] = v
        self._buf.append(json.dumps(rec, separators=(",", ":"), default=_np_default))
        if len(self._buf) >= 4096:
            self.flush()

    def flush(self) -> None:
        """Hand the buffered lines to the file (the file itself may still hold them in memory)."""
        if self._f is not None and self._buf:
            self._buf.append("")
            self._f.write("\n".join(self._buf))
        self._buf = []

    def close(self) -> None:
        if self._f is not None:
            self.flush()
            self._f.close()
            self._f = None


class Snapshots:
    """Frames every N ticks, delta-encoded, one compressed .npz per sim day.

    Each frame stores only the rows that changed since the previous frame:
      h_<tick>: int32 [id, x, y, action, infected, alive, building, floor, in_car]   (people)
      z_<tick>: int32 [id, x, y, state, alive, building, floor]                     (the dead)
      b_<tick>: int32 [building, occupants, pressing, barricade_hp, breached, dead_inside]
      s_<tick>: int32 [x, y, range_m, kind]   loud sounds since the previous frame (not delta)
      p_<tick>: int32 [id, x, y]   corners each person turned since the previous frame, in order
                (street corners, road junctions), so the viewer can follow the real path
    The first frame of each file holds every non-empty row, so a day file can be read alone.
    """

    H_COLS, Z_COLS, B_COLS = 9, 7, 6

    def __init__(self, out_dir: Path | None, every: int):
        self.dir = None if out_dir is None or every <= 0 else out_dir / "frames"
        self.every = every
        self.buf: dict[str, np.ndarray] = {}
        self.day = None
        self.prev_h = self.prev_z = self.prev_b = None
        # person -> [(x, y), ...] corners turned since the last frame (None when not recording)
        self.bends: dict[int, list] | None = {} if self.dir is not None else None
        if self.dir is not None:
            self.dir.mkdir(parents=True, exist_ok=True)

    def bend(self, people, x: float, y: float) -> None:
        """People turned a corner at (x, y) on the way to where the next frame finds them."""
        if self.bends is None:
            return
        pt = (int(round(x)), int(round(y)))
        for p in people:
            self.bends.setdefault(int(p), []).append(pt)

    def maybe(self, sim) -> None:
        if self.dir is None or sim.tick % self.every:
            return
        day = sim.day
        if self.day is not None and day != self.day:
            self.flush()
            self.prev_h = self.prev_z = self.prev_b = None
        self.day = day
        H, Z = sim.H, sim.Z
        t = sim.tick
        alive_h = (H.alive & (H.mode != 3)).astype(np.int32)
        inside = (H.mode == 0) & (H.b >= 0)
        h = np.stack([np.arange(H.n), np.round(H.x).astype(np.int32), np.round(H.y).astype(np.int32),
                      H.action.astype(np.int32), H.infected.astype(np.int32), alive_h,
                      np.where(inside, H.b, -1).astype(np.int32), H.floor.astype(np.int32),
                      ((H.mode == 2) | sim.actions.commute).astype(np.int32)], axis=1).astype(np.int32)
        n = Z.n
        z = np.stack([np.arange(n), np.round(Z.x[:n]).astype(np.int32), np.round(Z.y[:n]).astype(np.int32),
                      Z.state[:n].astype(np.int32), Z.alive[:n].astype(np.int32),
                      Z.b[:n].astype(np.int32), Z.floor[:n].astype(np.int32),
                      Z.crawl[:n].astype(np.int32)], axis=1).astype(np.int32)
        wb = sim.world.b
        nb = sim.world.n_b
        b = np.stack([np.arange(nb), sim.b_occ.astype(np.int32), sim.b_pressure.astype(np.int32),
                      np.round(sim.b_hp).astype(np.int32), sim.b_breached.astype(np.int32),
                      sim.z_in_b.astype(np.int32)], axis=1).astype(np.int32)
        if self.prev_h is None:
            hd = h[h[:, 5] == 1]
            zd = z[z[:, 4] == 1]
            busy = (b[:, 1] > 0) | (b[:, 2] > 0) | (b[:, 4] > 0) | (b[:, 5] > 0) | (b[:, 3] != np.round(wb["hp"]))
            bd = b[busy]
        else:
            ch = (np.abs(h[:, 1:3] - self.prev_h[:, 1:3]).max(axis=1) > 3) | (h[:, 3:] != self.prev_h[:, 3:]).any(axis=1)
            hd = h[ch]
            pz = self.prev_z
            zc = np.ones(n, bool)
            m = min(len(pz), n)
            zc[:m] = (np.abs(z[:m, 1:3] - pz[:m, 1:3]).max(axis=1) > 3) | (z[:m, 3:] != pz[:m, 3:]).any(axis=1)
            zd = z[zc]
            bd = b[(b[:, 1:] != self.prev_b[:, 1:]).any(axis=1)]
        self.prev_h, self.prev_z, self.prev_b = h, z, b
        self.buf[f"h_{t}"] = hd
        self.buf[f"z_{t}"] = zd
        self.buf[f"b_{t}"] = bd
        rec = sim.sound.recorded
        if rec:
            snd = np.concatenate(rec).astype(np.int32)
            # one row per sound kind per 100 m cell is plenty for drawing
            key = (snd[:, 1] // 100).astype(np.int64) * 100000 + snd[:, 0] // 100 + snd[:, 3].astype(np.int64) * 10**10
            _, first = np.unique(key, return_index=True)
            self.buf[f"s_{t}"] = snd[first]
            sim.sound.recorded = []
        else:
            self.buf[f"s_{t}"] = np.zeros((0, 4), np.int32)
        rows = [(i, x, y) for i, pts in self.bends.items() for x, y in pts]
        self.buf[f"p_{t}"] = np.array(rows, np.int32).reshape(-1, 3)
        self.bends.clear()

    def flush(self) -> None:
        if self.dir is None or not self.buf:
            return
        np.savez_compressed(self.dir / f"day_{self.day:03d}.npz", **self.buf)
        self.buf = {}
