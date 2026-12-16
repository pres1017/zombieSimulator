"""Files that survive a crash: written whole or not at all, checksummed, kept in two generations.

A phone app (or a long benchmark) can be stopped at any moment: the battery dies, the system
kills the process, the container goes away. Whatever was on disk before must still be usable
afterwards, so nothing is ever overwritten in place:

  * write_atomic / copy_atomic: the bytes go to a temporary file in the same folder (the same
    filesystem, so the rename cannot turn into a copy), are flushed to the disk, and only then
    renamed over the target. A reader sees the old file or the new one, never half of either.
  * Generations: numbered restart points (a checkpoint plus a small JSON record of where the
    run stood). A new one is verified (its checksum read back, its gzip stream read to the end)
    before the oldest is retired, so there are always `keep` good generations on disk, and the
    JSON record is written last: a generation without its record was never finished.

    gens = Generations(folder, keep=2)
    rec = gens.commit(1440, write=lambda tmp: checkpoint.save(sim, tmp), info={...})
    rec, skipped = gens.newest_valid()      # falls back past a truncated or damaged newest file
"""
from __future__ import annotations

import gzip
import hashlib
import json
import os
import shutil
from pathlib import Path
from typing import Callable

CHUNK = 1 << 20


def fsync_dir(path: Path) -> None:
    """Make a rename in this folder durable (a no-op where folders can't be opened, e.g. Windows)."""
    try:
        fd = os.open(str(path), os.O_RDONLY)
    except OSError:
        return
    try:
        os.fsync(fd)
    except OSError:
        pass
    finally:
        os.close(fd)


def _replace(tmp: Path, dst: Path) -> None:
    from .events import replace_file          # retried on Windows, where a reader can hold the target
    replace_file(tmp, dst)
    fsync_dir(dst.parent)


def tmp_path(dst: Path) -> Path:
    return dst.with_name(f".{dst.name}.{os.getpid()}.tmp")


def write_atomic(dst, data: bytes | str) -> Path:
    dst = Path(dst)
    dst.parent.mkdir(parents=True, exist_ok=True)
    tmp = tmp_path(dst)
    with open(tmp, "wb") as f:
        f.write(data.encode("utf-8") if isinstance(data, str) else data)
        f.flush()
        os.fsync(f.fileno())
    _replace(tmp, dst)
    return dst


def write_json_atomic(dst, obj) -> Path:
    return write_atomic(dst, json.dumps(obj, indent=1, default=str))


def sha256_file(path) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as f:
        while True:
            b = f.read(CHUNK)
            if not b:
                break
            h.update(b)
    return h.hexdigest()


def copy_atomic(src, dst, sha256: str | None = None) -> str:
    """Copy src to dst through a temporary file; verify the copy's checksum (against sha256 if
    given, else against src) before it replaces dst. Returns the checksum."""
    src, dst = Path(src), Path(dst)
    dst.parent.mkdir(parents=True, exist_ok=True)
    want = sha256 or sha256_file(src)
    tmp = tmp_path(dst)
    with open(src, "rb") as fi, open(tmp, "wb") as fo:
        shutil.copyfileobj(fi, fo, CHUNK)
        fo.flush()
        os.fsync(fo.fileno())
    got = sha256_file(tmp)
    if got != want:
        tmp.unlink(missing_ok=True)
        raise IOError(f"copy of {src} to {dst} does not match its checksum")
    _replace(tmp, dst)
    return got


def gzip_readable(path) -> bool:
    """Is the gzip stream whole? Reading to the end checks every member's CRC and length."""
    try:
        with gzip.open(path, "rb") as f:
            while f.read(CHUNK):
                pass
        return True
    except (OSError, EOFError, gzip.BadGzipFile, ValueError):
        return False


class Generations:
    """Restart points in one folder: gen_<tick>.ckpt.gz and its record gen_<tick>.json.

    The record holds {"tick", "file", "sha256", "bytes", ...info}. Only a generation whose record
    exists, whose file matches the record's checksum and whose gzip stream reads to the end counts.
    `keep_also`: ticks whose generation must not be retired (milestones, the start of a slow day)."""

    def __init__(self, folder, keep: int = 2):
        self.dir = Path(folder)
        self.keep = max(1, int(keep))
        self.keep_also: set[int] = set()
        self._checked: dict[tuple, bool] = {}      # (file, size, mtime) -> verified, so a file is read once

    def ck(self, tick: int) -> Path:
        return self.dir / f"gen_{int(tick):07d}.ckpt.gz"

    def rec(self, tick: int) -> Path:
        return self.dir / f"gen_{int(tick):07d}.json"

    def records(self) -> list[dict]:
        """Every finished generation's record, newest first (whether or not its file is good)."""
        out = []
        for p in self.dir.glob("gen_*.json"):
            try:
                out.append(json.loads(p.read_text()))
            except (OSError, ValueError):
                continue                       # a record is written atomically: unreadable means foreign
        return sorted(out, key=lambda r: -int(r["tick"]))

    def valid(self, r: dict) -> bool:
        p = self.dir / r["file"]
        try:
            st = p.stat()
        except OSError:
            return False
        if st.st_size != r["bytes"]:
            return False
        key = (p.name, r["sha256"], st.st_size, st.st_mtime_ns)
        if key not in self._checked:
            self._checked[key] = sha256_file(p) == r["sha256"] and gzip_readable(p)
        return self._checked[key]

    def newest_valid(self) -> tuple[dict | None, list[dict]]:
        """(the newest good generation or None, the newer ones skipped as damaged)."""
        skipped = []
        for r in self.records():
            if self.valid(r):
                return r, skipped
            skipped.append(r)
        return None, skipped

    def commit(self, tick: int, write: Callable[[Path], object], info: dict | None = None,
               crash_hook: Callable[[str, Path], None] | None = None) -> dict:
        """Write a new generation through `write(tmp_path)`, verify it, make it visible, then retire
        what is no longer needed. Returns the record."""
        self.dir.mkdir(parents=True, exist_ok=True)
        dst = self.ck(tick)
        tmp = tmp_path(dst)
        write(tmp)
        with open(tmp, "rb+") as f:
            os.fsync(f.fileno())
        if crash_hook:
            crash_hook("written", tmp)
        sha, size = sha256_file(tmp), tmp.stat().st_size
        if not gzip_readable(tmp):
            tmp.unlink(missing_ok=True)
            raise IOError(f"the new restart point at tick {tick} does not read back")
        _replace(tmp, dst)
        st = dst.stat()
        self._checked[(dst.name, sha, st.st_size, st.st_mtime_ns)] = True
        rec = {"tick": int(tick), "file": dst.name, "sha256": sha, "bytes": size, **(info or {})}
        if crash_hook:
            crash_hook("renamed", dst)
        write_json_atomic(self.rec(tick), rec)          # the generation exists from here on
        self.retire()
        return rec

    def retire(self) -> list[int]:
        """Drop all but the newest `keep` good generations (and those in keep_also), plus any
        leftover temporary or orphaned files. Never drops a generation until a newer one is good."""
        recs = self.records()
        good = [r for r in recs if self.valid(r)]
        keep = {int(r["tick"]) for r in good[: self.keep]} | set(self.keep_also)
        gone = []
        for r in recs:
            t = int(r["tick"])
            if t in keep:
                continue
            if good and t > int(good[0]["tick"]):
                continue                        # newer than the newest good one: leave it for a look
            self.rec(t).unlink(missing_ok=True)
            self.ck(t).unlink(missing_ok=True)
            gone.append(t)
        known = {r["file"] for r in self.records()}
        for p in self.dir.glob("gen_*.ckpt.gz"):
            if p.name not in known:
                p.unlink(missing_ok=True)          # renamed but never recorded: an interrupted commit
        for p in self.dir.glob(".gen_*.tmp"):
            p.unlink(missing_ok=True)
        return gone
