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
    def __init__(self, out_dir: Path | None, clock):
        self.clock = clock
        self.n = 0
        self.counts: dict[str, int] = {}
        self._f = None
        if out_dir is not None:
            out_dir.mkdir(parents=True, exist_ok=True)
            self._f = gzip.open(out_dir / "events.jsonl.gz", "wt", encoding="utf-8", compresslevel=5)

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
        self._f.write(json.dumps(rec, separators=(",", ":"), default=_np_default))
        self._f.write("\n")

    def close(self) -> None:
        if self._f is not None:
            self._f.close()
            self._f = None


class Snapshots:
    """Positions every N ticks, delta-encoded, one compressed .npz per sim day.

    Each frame stores only the rows that changed since the previous frame:
      h_<tick>: int32 [id, x, y, action, infected, alive]   (people)
      z_<tick>: int32 [id, x, y, state, alive]               (the dead)
    The first frame of each file holds everyone, so a day file can be read alone.
    """

    def __init__(self, out_dir: Path | None, every: int):
        self.dir = None if out_dir is None or every <= 0 else out_dir / "frames"
        self.every = every
        self.buf: dict[str, np.ndarray] = {}
        self.day = None
        self.prev_h = None
        self.prev_z = None
        if self.dir is not None:
            self.dir.mkdir(parents=True, exist_ok=True)

    def maybe(self, sim) -> None:
        if self.dir is None or sim.tick % self.every:
            return
        day = sim.day
        if self.day is not None and day != self.day:
            self.flush()
            self.prev_h = self.prev_z = None
        self.day = day
        H, Z = sim.H, sim.Z
        t = sim.tick
        h = np.stack([np.arange(H.n), np.round(H.x).astype(np.int32), np.round(H.y).astype(np.int32),
                      H.action.astype(np.int32), H.infected.astype(np.int32),
                      (H.alive & (H.mode != 3)).astype(np.int32)], axis=1).astype(np.int32)
        n = Z.n
        z = np.stack([np.arange(n), np.round(Z.x[:n]).astype(np.int32), np.round(Z.y[:n]).astype(np.int32),
                      Z.state[:n].astype(np.int32), Z.alive[:n].astype(np.int32)], axis=1).astype(np.int32)
        if self.prev_h is None:
            hd = h[h[:, 5] == 1]
            zd = z[z[:, 4] == 1]
        else:
            ch = (np.abs(h[:, 1:3] - self.prev_h[:, 1:3]).max(axis=1) > 3) | (h[:, 3:] != self.prev_h[:, 3:]).any(axis=1)
            hd = h[ch]
            pz = self.prev_z
            zc = np.ones(n, bool)
            m = min(len(pz), n)
            zc[:m] = (np.abs(z[:m, 1:3] - pz[:m, 1:3]).max(axis=1) > 3) | (z[:m, 3:] != pz[:m, 3:]).any(axis=1)
            zd = z[zc]
        self.prev_h, self.prev_z = h, z
        self.buf[f"h_{t}"] = hd
        self.buf[f"z_{t}"] = zd

    def flush(self) -> None:
        if self.dir is None or not self.buf:
            return
        np.savez_compressed(self.dir / f"day_{self.day:03d}.npz", **self.buf)
        self.buf = {}
