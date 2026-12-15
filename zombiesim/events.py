"""Event log (gzipped JSONL) and position snapshots for the viewer.

Every line is one event: {"t": tick, "k": kind, ...}. Person ids are "a",
other people "b", buildings "bld", zombies "z", vehicles "v". The viewer and
the story miner only ever read these files.

While a run goes on, its output can be read as it grows (the live viewer):
the event log is closed off every sim hour as its own gzip member, listed in
`events.idx` (where it starts, how long, first and last tick), and the
frames go out every sim hour as their own file (`frames/day_NNN_hHH.npz`,
lightly compressed). Every file is written once, under a temporary name, then
renamed into place, so a reader never has open a file the run is replacing.
(The writing stays on the simulation's own thread: a writer thread was tried
and cost more, fighting the simulation for the interpreter, than it saved.)
"""
from __future__ import annotations

import gzip
import json
import os
import re
import time
import zipfile
from pathlib import Path

import numpy as np


def replace_file(tmp: Path, dst: Path, tries: int = 40) -> None:
    """os.replace, retried: on Windows it fails while a reader has the target open."""
    for k in range(tries):
        try:
            os.replace(tmp, dst)
            return
        except PermissionError:
            if k == tries - 1:
                raise
            time.sleep(0.05)


def write_json(path: Path, obj, **kw) -> None:
    tmp = path.with_name(path.name + ".tmp")
    tmp.write_text(json.dumps(obj, **kw), encoding="utf-8")
    replace_file(tmp, path)


def save_npz(path: Path, arrays: dict, level: int = 1) -> None:
    """np.savez_compressed with a chosen zlib level, written atomically (np.load reads it as usual)."""
    tmp = path.with_name(path.name + ".tmp")
    with zipfile.ZipFile(tmp, "w", zipfile.ZIP_DEFLATED, compresslevel=level) as z:
        for k, v in arrays.items():
            with z.open(k + ".npy", "w", force_zip64=True) as fh:
                np.lib.format.write_array(fh, np.asanyarray(v), allow_pickle=False)
    replace_file(tmp, path)


_FRAME = re.compile(r"^day_(\d+)(?:_h(\d+))?\.npz$")


def frame_files(frames_dir: Path) -> dict[int, list[Path]]:
    """day -> its frame files in order: the whole day's file (older runs, or a run without live
    output), or its hourly parts."""
    out: dict[int, list] = {}
    if not frames_dir.exists():
        return {}
    for p in frames_dir.iterdir():
        m = _FRAME.match(p.name)
        if m:
            out.setdefault(int(m.group(1)), []).append((int(m.group(2) or -1), p))
    return {d: [p for _, p in sorted(v)] for d, v in sorted(out.items())}


def load_frames(paths) -> dict[str, np.ndarray]:
    """A day's frames from its file or parts, read into memory and the files closed at once."""
    out: dict[str, np.ndarray] = {}
    for p in paths:
        with np.load(p) as f:
            for k in f.files:
                out[k] = f[k]
    return out


def read_members(f, offset: int, length: int) -> bytes:
    """Decompress the gzip member(s) in bytes [offset, offset + length) of an open file."""
    import zlib
    f.seek(offset)
    data = f.read(length)
    out = []
    while data:
        d = zlib.decompressobj(31)
        out.append(d.decompress(data))
        out.append(d.flush())
        data = d.unused_data
    return b"".join(out)


def read_index(run_dir: Path) -> list[dict]:
    p = Path(run_dir) / "events.idx"
    if not p.exists():
        return []
    rows = []
    with open(p, encoding="utf-8") as f:
        for line in f:
            if line.endswith("\n"):          # a line still being written is left for next time
                rows.append(json.loads(line))
    return rows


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
        self._raw = None
        self._idx = None
        self._buf: list[str] = []
        self._t0 = self._t1 = None
        self._ne = 0
        if out_dir is not None:
            out_dir.mkdir(parents=True, exist_ok=True)
            # append: a branched run continues the log its parent wrote (more gzip members).
            # Light compression: the log is written far more often than it is read.
            path = out_dir / "events.jsonl.gz"
            self._raw = open(path, "ab" if append else "wb")
            self._idx = open(out_dir / "events.idx", "a" if append else "w", encoding="utf-8")
            if append and self._raw.tell() > 0 and (out_dir / "events.idx").stat().st_size == 0:
                # the parent's story up to the branch, as one piece
                self._idx_line(0, self._raw.tell(), None, None, None)
            self._open_member()

    def _open_member(self) -> None:
        self._start = self._raw.tell()
        self._f = gzip.GzipFile(filename="", fileobj=self._raw, mode="wb", compresslevel=1, mtime=0)
        self._t0 = self._t1 = None
        self._ne = 0

    def _idx_line(self, o, n, t0, t1, e) -> None:
        self._idx.write(json.dumps({"o": o, "n": n, "t0": t0, "t1": t1, "e": e}, separators=(",", ":")) + "\n")
        self._idx.flush()

    def ev(self, _k: str, **kw) -> None:
        kind = _k
        self.n += 1
        self.counts[kind] = self.counts.get(kind, 0) + 1
        if self._f is None:
            return
        t = self.clock()
        if self._t0 is None:
            self._t0 = t
        self._t1 = t
        self._ne += 1
        rec = {"t": t, "k": kind}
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
            # lines end as a text-mode file ends them on this OS (\r\n on Windows), as the log always has
            self._f.write(os.linesep.join(self._buf).encode("utf-8"))
        self._buf = []

    def piece(self) -> None:
        """Close off what has been logged since the last piece as a gzip member of its own, listed in
        events.idx, so it can be read while the run goes on. The decompressed log is the same."""
        if self._f is None or not self._ne:
            return
        self.flush()
        self._f.close()                     # the member's trailer; the file itself stays open
        self._raw.flush()
        end = self._raw.tell()
        self._idx_line(self._start, end - self._start, self._t0, self._t1, self._ne)
        self._open_member()

    def close(self) -> None:
        if self._f is not None:
            self.piece()
            self._f.close()
            self._f = None
            self._raw.close()
            self._idx.close()


class Snapshots:
    """Frames every N ticks, delta-encoded, one compressed .npz per sim day.

    Each frame stores only the rows that changed since the previous frame:
      h_<tick>: int32 [id, x, y, action, infected, alive, building, floor, in_car(, room)]   (people)
      z_<tick>: int32 [id, x, y, state, alive, building, floor, crawl(, room)]             (the dead)
                (room: with interiors on, the room on that floor, rooms.layout order; -1 outside)
      b_<tick>: int32 [building, occupants, pressing, barricade_hp, breached, dead_inside]
      s_<tick>: int32 [x, y, range_m, kind]   loud sounds since the previous frame (not delta)
      p_<tick>: int32 [id, x, y]   corners each person turned since the previous frame, in order
                (street corners, road junctions), so the viewer can follow the real path
    The first frame of each day holds every non-empty row, so a day can be read alone.

    With `part_every` (ticks, a sim hour by default; run.live_every_ticks), a day goes out in parts
    as it happens, day_NNN_hHH.npz, each holding the frames since the last; read together
    (frame_files, load_frames) they are the day's file. Without, one file at the end of the day.
    """

    H_COLS, Z_COLS, B_COLS = 9, 7, 6

    def __init__(self, out_dir: Path | None, every: int, part_every: int = 0):
        self.dir = None if out_dir is None or every <= 0 else out_dir / "frames"
        self.every = every
        self.part_every = int(part_every) if self.dir is not None else 0
        self.clock0, self.dt = 0.0, 5.0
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
        self.clock0, self.dt = sim.start_min, sim.dt_min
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
        rooms = getattr(sim, "interiors", None) is not None and sim.interiors.on
        if rooms:                                # interiors (rooms.py): which room, -1 outside
            h = np.concatenate([h, sim.interiors.h.astype(np.int32)[:, None]], axis=1)
        n = Z.n
        z = np.stack([np.arange(n), np.round(Z.x[:n]).astype(np.int32), np.round(Z.y[:n]).astype(np.int32),
                      Z.state[:n].astype(np.int32), Z.alive[:n].astype(np.int32),
                      Z.b[:n].astype(np.int32), Z.floor[:n].astype(np.int32),
                      Z.crawl[:n].astype(np.int32)], axis=1).astype(np.int32)
        if rooms:
            z = np.concatenate([z, sim.interiors.z[:n].astype(np.int32)[:, None]], axis=1)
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
            # compared with what was last written for each, not with the last tick: something creeping
            # a metre or two a tick still gets written once it has moved more than 3 m
            ph = self.prev_h
            # Compare columns without allocating N x K difference arrays or reducing
            # every short row. A dead/absent actor only needs the first removal row.
            def changes(rows, prev, live):
                changed = (np.abs(rows[:, 1] - prev[:, 1]) > 3) | (np.abs(rows[:, 2] - prev[:, 2]) > 3)
                for col in range(3, rows.shape[1]):
                    changed |= rows[:, col] != prev[:, col]
                return changed & ((prev[:, live] != 0) | (rows[:, live] != 0))

            ch = changes(h, ph, 5)
            hd = h[ch]
            ph[ch] = hd
            h = ph
            pz = self.prev_z
            m = min(len(pz), n)
            zc = np.ones(n, bool)
            zc[:m] = changes(z[:m], pz[:m], 4)
            zd = z[zc]
            if len(pz) == n:
                pz[zc] = zd
                z = pz
            else:
                z[:m][~zc[:m]] = pz[:m][~zc[:m]]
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
        buf, self.buf = self.buf, {}
        if self.part_every:
            t0 = min(int(k[2:]) for k in buf if k.startswith("h_"))
            minute = (self.clock0 + t0 * self.dt) % 1440
            path = self.dir / f"day_{self.day:03d}_h{int(minute // (self.part_every * self.dt)):02d}.npz"
        else:
            path = self.dir / f"day_{self.day:03d}.npz"
        if self.part_every:
            save_npz(path, buf, level=1)
        else:
            np.savez_compressed(path, **buf)

    def close(self) -> None:
        self.flush()
