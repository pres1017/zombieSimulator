"""Repeatable engine measurements: time, memory, saves, loads, and whether replays match.

One process per trial (memory numbers are the process's own). Rows every 12 ticks
(an hour of sim time, 15 real minutes at 4x) go to <out>/rows.csv as they happen;
every tick's duration goes to <out>/ticks.csv; <out>/manifest.json says what ran,
where, on which code, and what came out. Event logs are compared by the SHA-256
of the decompressed, ordered lines.

    # a run: seed 1, five elapsed days, a save at tick 1,440 and the 12 ticks after it compared
    python tools/bench.py run -c configs/navarro.yaml --seed 1 --ticks 1452 --save-at 1440 \
        --cache-trees 150 -o bench/s1_150
    # ...the same, carrying on from the reloaded checkpoint instead of the live run
    python tools/bench.py run ... --save-at 1440 --reload -o bench/s1_150_reload
    # a cold wake: a fresh process loads a checkpoint, steps 12 ticks, saves (repeat it)
    python tools/bench.py wake bench/s1_150/ck_1440.pkl.gz --ticks 12 -o bench/wake_150_r1
    # compare runs: one table, and where their logs part (exits nonzero if they differ)
    python tools/bench.py compare bench/s1_2500 bench/s1_150 --events
    # a long run that survives being stopped: daily restart points (two generations, checksummed),
    # its event log in numbered segments, everything copied to persistent storage each day
    python tools/bench.py soak -c configs/navarro.yaml --seed 1 --days 100 --cache-trees 150 \
        -o bench/soak_s1_150 --mirror /mnt/project-files/engine-phase2/soak_s1_150
    python tools/bench.py soak --resume bench/soak_s1_150      # after a stop: carries on from the newest good day
    # do two trials hold the same events? streaming, in order, segment by segment; nonzero if not
    python tools/bench.py verify bench/soak_s1_150 bench/soak_s1_2500

Memory: MiB (2**20). File sizes: MB (10**6). Set OPENBLAS_NUM_THREADS=1 (and the
other thread variables) before Python starts; the runner records what they were.
Use a fresh -o folder for each trial; the runner refuses one that holds a manifest.
"""
from __future__ import annotations

import argparse
import csv
import gzip
import hashlib
import json
import os
import platform
import resource
import subprocess
import sys
import time
import tempfile
import uuid
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))

THREAD_VARS = ("OPENBLAS_NUM_THREADS", "OMP_NUM_THREADS", "MKL_NUM_THREADS", "NUMEXPR_NUM_THREADS", "PYTHONHASHSEED")


# ------------------------------------------------------------ process and host
def rss_mib() -> tuple[float, float]:
    """(current, peak) resident memory of this process, MiB."""
    cur = peak = 0.0
    try:
        with open("/proc/self/status") as f:
            for line in f:
                if line.startswith("VmRSS:"):
                    cur = int(line.split()[1]) / 1024
                elif line.startswith("VmHWM:"):
                    peak = int(line.split()[1]) / 1024
    except OSError:                                   # not Linux: peak only
        peak = resource.getrusage(resource.RUSAGE_SELF).ru_maxrss / 1024
    return round(cur, 1), round(peak, 1)


def host_info() -> dict:
    cpu = platform.processor()
    try:
        with open("/proc/cpuinfo") as f:
            cpu = next((ln.split(":", 1)[1].strip() for ln in f if ln.startswith("model name")), cpu)
    except OSError:
        pass
    import numpy
    import scipy
    def git(*a):
        try:
            return subprocess.run(["git", "-C", str(ROOT), *a], capture_output=True, text=True, check=True).stdout.strip()
        except Exception:
            return None
    from importlib import metadata
    pkgs = {}
    for name in ("numpy", "scipy", "PyYAML", "zombiesim", "matplotlib"):
        try:
            pkgs[name] = metadata.version(name)
        except metadata.PackageNotFoundError:
            pkgs[name] = None
    try:
        affinity = len(os.sched_getaffinity(0))
    except AttributeError:
        affinity = None
    dirty = git("status", "--porcelain", "--untracked-files=no")
    return {"cpu": cpu, "cores": os.cpu_count(), "cores_usable": affinity, "python": platform.python_version(),
            "numpy": numpy.__version__, "scipy": scipy.__version__, "packages": pkgs, "platform": platform.platform(),
            "threads": {k: os.environ.get(k) for k in THREAD_VARS}, "loadavg_start": _loadavg(),
            "git_sha": git("rev-parse", "HEAD"), "git_branch": git("rev-parse", "--abbrev-ref", "HEAD"),
            "git_dirty": bool(dirty), "git_dirty_files": dirty.splitlines() if dirty else []}


def _loadavg():
    try:
        return [round(x, 2) for x in os.getloadavg()]
    except (AttributeError, OSError):
        return None


def write_json(path: Path, obj) -> None:
    """Atomically: a reader never sees half a file."""
    tmp = path.with_suffix(path.suffix + ".tmp")
    tmp.write_text(json.dumps(obj, indent=1, default=str))
    os.replace(tmp, path)


def file_mb(path) -> float:
    return round(Path(path).stat().st_size / 1e6, 2)


def events_digest(run_dir: Path, since_tick: int | None = None) -> dict:
    from zombiesim import replay
    lines = replay.read_events(run_dir, since_tick=since_tick)
    return {"sha256": replay.events_sha256(lines), "lines": len(lines), "since_tick": since_tick}


def pct(xs, q):
    if not xs:
        return None
    s = sorted(xs)
    return s[min(len(s) - 1, int(round(q / 100 * (len(s) - 1))))]


def summarize(ms: list[float]) -> dict:
    return {"n": len(ms), "median_ms": round(pct(ms, 50), 2) if ms else None, "p95_ms": round(pct(ms, 95), 2) if ms else None,
            "max_ms": round(max(ms), 2) if ms else None, "sum_s": round(sum(ms) / 1000, 2)}


# ------------------------------------------------------------ the trial
class Trial:
    def __init__(self, out: Path, argv: list[str]):
        self.out = out
        out.mkdir(parents=True, exist_ok=True)
        if (out / "manifest.json").exists():
            sys.exit(f"{out} already holds a trial: use a fresh folder")
        self.m = {"id": out.name, "argv": argv, "started": time.strftime("%Y-%m-%dT%H:%M:%S%z"),
                  "host": host_info(), "phases": {}, "status": "running"}
        self.rows = open(out / "rows.csv", "w", newline="")
        self.rw = csv.writer(self.rows)
        self.rw.writerow(["section", "tick", "alive", "uninfected_in_county", "zombies", "events", "cache_entries",
                          "rss_mib", "peak_rss_mib", "cpu_s", "wall_s", "ticks_ms_sum", "tick_ms_max"])
        self.ticks = open(out / "ticks.csv", "w", newline="")
        self.tw = csv.writer(self.ticks)
        self.tw.writerow(["section", "tick", "ms"])
        self.t0w, self.t0c = time.perf_counter(), time.process_time()
        self.save()

    def save(self):
        write_json(self.out / "manifest.json", self.m)

    def phase(self, name, seconds, **extra):
        self.m["phases"][name] = {"s": round(seconds, 3), **extra}
        self.save()

    def row(self, section, sim, window_ms):
        from zombiesim.replay import census
        c = census(sim)
        cur, peak = rss_mib()
        self.rw.writerow([section, c["tick"], c["alive"], c["alive_uninfected_in_county"], c["zombies"], c["events"],
                          len(sim.router._cache), cur, peak, round(time.process_time() - self.t0c, 2),
                          round(time.perf_counter() - self.t0w, 2), round(sum(window_ms), 1), round(max(window_ms), 1)])
        self.rows.flush()

    def steps(self, sim, n, section, every=12):
        ms_all, window = [], []
        for _ in range(n):
            t = time.perf_counter()
            sim.step()
            ms = (time.perf_counter() - t) * 1000
            ms_all.append(ms)
            window.append(ms)
            self.tw.writerow([section, sim.tick, round(ms, 2)])
            if sim.tick % every == 0:
                self.row(section, sim, window)
                window = []
                self.ticks.flush()
        if window:
            self.row(section, sim, window)
        self.ticks.flush()
        return ms_all

    def done(self, status="ok"):
        cur, peak = rss_mib()
        self.m.update(status=status, finished=time.strftime("%Y-%m-%dT%H:%M:%S%z"), rss_end_mib=cur, peak_rss_mib=peak,
                      cpu_s=round(time.process_time() - self.t0c, 2), wall_s=round(time.perf_counter() - self.t0w, 2))
        self.save()
        self.rows.close()
        self.ticks.close()


def _overrides(a) -> list[str]:
    ov = list(a.set or [])
    ov += [f"run.seed={a.seed}", "run.snapshot_every_ticks=0", "run.live_every_ticks=0", "run.progress_every_ticks=0"]
    return ov


def set_cache(sim, trees):
    """The route cache's size: the setting where the engine has one, else the attribute."""
    if trees is None:
        return
    r = sim.router
    if "routing_cache_trees" in sim.cfg.run:
        sim.cfg.run.routing_cache_trees = int(trees)
    if hasattr(r, "set_capacity"):
        r.set_capacity(int(trees))
    else:
        r.max_cache = int(trees)
        while len(r._cache) > r.max_cache:
            r._cache.popitem(last=False)


def log_segments(out: Path):
    """Always replay segments in simulation order, even after a copy or restore."""
    yield out / "run"
    parts = [p for p in out.glob("run_after_*") if p.is_dir() and p.name[10:].isdigit()]
    yield from sorted(parts, key=lambda p: int(p.name[10:]))


def cmd_run(a):
    from zombiesim import checkpoint, replay
    from zombiesim.config import load_config
    from zombiesim.sim import Sim
    saves = sorted(set(a.save_at or []))
    if a.ticks < 0 or any(t < 0 or t > a.ticks for t in saves):
        raise SystemExit("require 0 <= save tick <= final tick")
    out = Path(a.out)
    tr = Trial(out, sys.argv)
    ov = _overrides(a)
    tr.m.update(config=a.config, overrides=ov, seed=a.seed, cache_trees=a.cache_trees, ticks=a.ticks,
                save_at=a.save_at, reload=a.reload)
    try:
        t = time.perf_counter()
        cfg = load_config(a.config, ov)
        sim = Sim(cfg, out_dir=out / "run", verbose=False)
        set_cache(sim, a.cache_trees)
        tr.m["strain"] = getattr(sim, "strain", None)
        tr.m["cache_trees_effective"] = getattr(sim.router, "max_cache", None)
        tr.phase("init", time.perf_counter() - t, start_tick=int(sim.tick))
        all_ms, section, cycles = [], "live", 0
        for at in sorted(set(saves) | {a.ticks}):
            if at > sim.tick:
                all_ms += tr.steps(sim, at - sim.tick, section)
            if at == a.ticks and at not in saves:
                break
            ck = out / f"ck_{at}.pkl.gz"
            tr.m.setdefault("events_at_save", {})[str(at)] = int(sim.log.n)   # lines logged before the save
            _, peak0 = rss_mib()
            t = time.perf_counter()
            checkpoint.save(sim, ck)
            cycles += 1
            tr.phase(f"save_{at}", time.perf_counter() - t, mb=file_mb(ck), peak_rss_before_mib=peak0,
                     peak_rss_after_mib=rss_mib()[1], cache_entries=len(sim.router._cache))
            if a.reload:
                sim.log.close()
                t = time.perf_counter()
                meta, sim = checkpoint.load(ck)
                set_cache(sim, a.cache_trees)
                checkpoint.attach(sim, out / f"run_after_{at}", meta)
                tr.phase(f"load_{at}", time.perf_counter() - t, start_tick=int(sim.tick))
                section = f"after_load_{at}"
        tr.m["peak_rss_sim_mib"] = rss_mib()[1]          # before the log is read back for hashing (that costs memory too)
        tr.m["serialization_cycles"] = cycles
        tr.m["steps"] = summarize(all_ms)
        tr.m["census_end"] = replay.census(sim)
        t = time.perf_counter()
        sim.log.close()
        sim.snap.close()
        tr.phase("finalize", time.perf_counter() - t)
        runs = list(log_segments(out))
        tr.m["log_mb"] = round(sum(file_mb(p / "events.jsonl.gz") for p in runs), 2)
        # what came out after each save: the comparable stretch (from a live run or a reloaded one)
        lines = []
        for p in runs:
            lines += replay.read_events(p)
        tr.m["events"] = {"sha256": replay.events_sha256(lines), "lines": len(lines)}
        for at in saves:
            # what was logged after the save (a tick's first lines can come before it: the day's summary)
            after = lines[tr.m["events_at_save"][str(at)]:]
            tr.m["events"][f"after_{at}"] = {"sha256": replay.events_sha256(after), "lines": len(after)}
        tr.m["state_digest_end"] = replay.state_digest(sim)
        tr.m["rng_end"] = replay.rng_states(sim)
        tr.done()
    except BaseException as e:
        tr.m["error"] = repr(e)
        tr.done("error")
        raise


def cmd_wake(a):
    """A player comes back: a fresh process loads the checkpoint, catches up, saves."""
    from zombiesim import checkpoint, replay
    out = Path(a.out)
    tr = Trial(out, sys.argv)
    tr.m.update(checkpoint=str(a.checkpoint), ticks=a.ticks, cache_trees=a.cache_trees)
    try:
        tr.m["checkpoint_mb"] = file_mb(a.checkpoint)
        t = time.perf_counter()
        meta, sim = checkpoint.load(a.checkpoint)
        set_cache(sim, a.cache_trees)
        checkpoint.attach(sim, out / "run", meta)
        tr.phase("load", time.perf_counter() - t, start_tick=int(sim.tick), rss_mib=rss_mib()[0])
        ms = tr.steps(sim, a.ticks, "wake")
        tr.m["steps"] = summarize(ms)
        t = time.perf_counter()
        ck = checkpoint.save(sim, out / "after.pkl.gz")
        tr.m["peak_rss_sim_mib"] = rss_mib()[1]
        tr.phase("save", time.perf_counter() - t, mb=file_mb(ck))
        sim.log.close()
        tr.m["events"] = events_digest(out / "run")
        tr.m["census_end"] = replay.census(sim)
        tr.m["state_digest_end"] = replay.state_digest(sim)
        tr.m["wake_total_s"] = round(sum(p["s"] for p in tr.m["phases"].values()) + sum(ms) / 1000, 2)
        tr.done()
    except BaseException as e:
        tr.m["error"] = repr(e)
        tr.done("error")
        raise


def cmd_compare(a):
    """One row per trial, and whether their events match."""
    ms = [(Path(p), json.loads((Path(p) / "manifest.json").read_text())) for p in a.trials]
    keys = ["cache_trees", "serialization_cycles"]
    print("| trial | trees | status | step time s | p95 tick ms | max tick ms | peak RSS MiB (sim) | save s | ckpt MB | load s | events | sha (first 12) |")
    print("|---|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---|")
    for p, m in ms:
        saves = [v for k, v in m.get("phases", {}).items() if k.startswith("save")]
        loads = [v for k, v in m.get("phases", {}).items() if k.startswith("load")]
        st = m.get("steps") or {}
        ev = m.get("events") or {}
        print(f"| {p.name} | {m.get('cache_trees_effective', m.get('cache_trees'))} | {m['status']} | {st.get('sum_s')} | "
              f"{st.get('p95_ms')} | {st.get('max_ms')} | {m.get('peak_rss_sim_mib', m.get('peak_rss_mib'))} | "
              f"{', '.join(str(s['s']) for s in saves) or '-'} | {', '.join(str(s.get('mb')) for s in saves) or '-'} | "
              f"{', '.join(str(s['s']) for s in loads) or '-'} | {ev.get('lines')} | {str(ev.get('sha256'))[:12]} |")
    del keys
    bad = [p for p, m in ms if m.get("status") != "ok"]
    for p in bad:
        print(f"\nPROBLEM: {p.name} did not finish ({ms[[q for q, _ in ms].index(p)][1].get('status')})")
    differ = False
    if a.events and len(ms) >= 2:
        base = ms[0][0]
        for p, m in ms[1:]:
            frm = 0
            if a.since is not None:
                # a save's tick: compare from the event count saved there (a day's summary can carry that tick
                # yet come before the save), else from the first event at or after it
                at = (ms[0][1].get("events_at_save") or {}).get(str(a.since))
                frm = int(at) if at is not None else _first_index_at(base, a.since)
            try:
                r = stream_compare(base, p, frm)
            except LogProblem as e:
                print(f"\nPROBLEM: {e}")
                differ = True
                continue
            differ |= not r["same"]
            print(f"\n{base.name} vs {p.name}: " + ("same events" if r["same"] else json.dumps(r["first_difference"], indent=1)))
    return 1 if (bad or differ) else 0


def _first_index_at(out: Path, tick: int) -> int:
    from zombiesim import replay
    for i, line in iter_events(out):
        if replay._tick(line) >= tick:
            return i
    return 0

# ------------------------------------------------------------ event logs, streamed
class LogProblem(Exception):
    """A trial's log is missing a segment, has a damaged one, or its pieces don't join up."""


def _seg_dirs(out: Path) -> list[Path]:
    root = out / "seg"
    if not root.exists():
        return []
    return sorted((p for p in root.iterdir() if p.is_dir() and p.name.isdigit()), key=lambda p: int(p.name))


def segments(out: Path) -> list[dict]:
    """The trial's event segments in simulation order, each {"dir", "seq", "start_n", "end_n", ...}.
    A soak's segments carry their own record (segment.json: numbered, with the event count where
    each starts and ends); a `run` trial's are run/ and run_after_<tick>/, joined by the event
    counts its manifest saved at each save. Order is by number and saved count, never by tick:
    a day's summary carries the same tick as the interval after it."""
    out = Path(out)
    man = json.loads((out / "manifest.json").read_text()) if (out / "manifest.json").exists() else {}
    if (out / "seg").exists():
        segs = []
        for d in _seg_dirs(out):
            rec = d / "segment.json"
            if not rec.exists():
                raise LogProblem(f"{d}: segment was never closed (no segment.json)")
            segs.append({**json.loads(rec.read_text()), "dir": d})
        want = man.get("segments_closed")
        if want is not None and len(segs) < want:
            raise LogProblem(f"{out}: {want} segments recorded, {len(segs)} found")
        for k, sg in enumerate(segs):
            if sg["seq"] != k:
                raise LogProblem(f"{out}: segment {k} is missing (found {sg['seq']} in its place)")
            if k and sg["start_n"] != segs[k - 1]["end_n"]:
                raise LogProblem(f"{out}: segment {k} starts at event {sg['start_n']}, the one before ends at {segs[k - 1]['end_n']}")
        return segs
    dirs = list(log_segments(out))
    saves = man.get("events_at_save") or {}
    reload_ = bool(man.get("reload"))
    segs, n0 = [], 0
    for k, d in enumerate(dirs):
        if not (d / "events.jsonl.gz").exists():
            raise LogProblem(f"{d}: no event log")
        segs.append({"dir": d, "seq": k, "start_n": n0, "end_n": None})
        if k + 1 < len(dirs):
            at = dirs[k + 1].name[10:]
            n0 = int(saves[at]) if at in saves else None
    if reload_ and saves and len(dirs) != 1 + len(saves):
        raise LogProblem(f"{out}: {len(saves)} saves with reloads, {len(dirs) - 1} later segments found")
    return segs


def iter_events(out: Path, drop_kinds=("branch",)):
    """(index, line) for every event of a trial, decompressed and in order, one segment at a time,
    checking each soak segment's checksum and line count on the way."""
    drop = {f'"k":"{k}"' for k in drop_kinds}
    idx = 0                                       # every line counts, dropped or not: indexes match event counts
    manifest = json.loads((out / "manifest.json").read_text())
    expected = manifest.get("events")
    digest = hashlib.sha256()
    kept = 0
    for sg in segments(out):
        p = sg["dir"] / "events.jsonl.gz"
        if sg.get("gz_sha256"):
            from zombiesim.durable import sha256_file
            if not p.exists() or sha256_file(p) != sg["gz_sha256"]:
                raise LogProblem(f"{p}: damaged or replaced (checksum differs from segment.json)")
        if sg.get("start_n") is not None and idx != sg["start_n"]:
            raise LogProblem(f"{p}: starts at event {sg['start_n']}, the segments before hold {idx}")
        n = 0
        try:
            with gzip.open(p, "rt", encoding="utf-8") as f:
                for line in f:
                    n += 1
                    idx += 1
                    if drop and any(d in line for d in drop):
                        continue
                    line = line.rstrip("\n")
                    if expected is not None:
                        digest.update(line.encode())
                        digest.update(b"\n")
                        kept += 1
                    yield idx - 1, line
        except (OSError, EOFError) as e:
            raise LogProblem(f"{p}: unreadable after {n} lines ({e})") from e
        if sg.get("end_n") is not None and n != sg["end_n"] - sg["start_n"]:
            raise LogProblem(f"{p}: {n} lines, segment.json says {sg['end_n'] - sg['start_n']}")

    if expected is not None and (kept != expected["lines"] or digest.hexdigest() != expected["sha256"]):
        raise LogProblem(f"{out}: event count or checksum differs from manifest")


ENTITY_KEYS = ("a", "b", "bld", "z", "v", "g")


def _seg_of(out: Path, index: int) -> dict | None:
    try:
        for sg in segments(out):
            if sg.get("end_n") is None or index < sg["end_n"]:
                return sg
    except LogProblem:
        return None
    return None


def stream_compare(a: Path, b: Path, from_event: int = 0) -> dict:
    """Compare two trials' ordered events without holding either log: digests, line counts and,
    if they part, the first differing record with its tick, the entities on each side and the
    random generators' positions at the start of the segment it falls in."""
    ha, hb = hashlib.sha256(), hashlib.sha256()
    ia, ib = iter_events(a), iter_events(b)
    first, na, nb = None, 0, 0
    sentinel = (None, None)
    while True:
        xa = next(ia, sentinel)
        xb = next(ib, sentinel)
        if xa is sentinel and xb is sentinel:
            break
        for (i, line), h in ((xa, ha), (xb, hb)):
            if line is not None and i >= from_event:
                h.update(line.encode())
                h.update(b"\n")
        la, lb = xa[1], xb[1]
        na += la is not None and xa[0] >= from_event
        nb += lb is not None and xb[0] >= from_event
        if first is None and la != lb and (xa[0] if la is not None else xb[0]) >= from_event:
            i = xa[0] if la is not None else xb[0]
            ra = json.loads(la) if la is not None else {}
            rb = json.loads(lb) if lb is not None else {}
            first = {"index": i, "tick": (ra or rb).get("t"), "a": la, "b": lb,
                     "fields": {k: (ra.get(k), rb.get(k)) for k in sorted(ra.keys() | rb.keys()) if ra.get(k) != rb.get(k)},
                     "entities": {"a": {k: ra[k] for k in ENTITY_KEYS if k in ra}, "b": {k: rb[k] for k in ENTITY_KEYS if k in rb}}}
            sa, sb = _seg_of(a, i), _seg_of(b, i)
            ga, gb = (sa or {}).get("rng_start"), (sb or {}).get("rng_start")
            first["segment"] = {"a": (sa or {}).get("seq"), "b": (sb or {}).get("seq")}
            if ga and gb:
                first["rng_at_segment_start"] = {"same": ga == gb, "differ": sorted(k for k in ga.keys() | gb.keys() if ga.get(k) != gb.get(k))}
    return {"same": first is None and na == nb, "lines_a": na, "lines_b": nb, "sha256_a": ha.hexdigest(),
            "sha256_b": hb.hexdigest(), "first_difference": first}


def cmd_verify(a):
    """Exit 0 only if every trial is finished, every log is whole, and all hold the same events."""
    trials = [Path(p) for p in a.trials]
    problems = []
    for p in trials:
        try:
            m = json.loads((p / "manifest.json").read_text())
        except (OSError, ValueError):
            problems.append(f"{p}: no readable manifest")
            continue
        if m.get("status") != "ok":
            problems.append(f"{p}: status {m.get('status')!r}" + (f" ({m.get('error')})" if m.get("error") else ""))
    results = []
    base = trials[0]
    for p in trials[1:]:
        try:
            r = stream_compare(base, p, a.from_event)
        except LogProblem as e:
            problems.append(str(e))
            continue
        results.append({"a": str(base), "b": str(p), **r})
        print(f"{base.name} vs {p.name}: " + ("same events" if r["same"] else "DIFFERENT")
              + f" ({r['lines_a']} vs {r['lines_b']} lines, from event {a.from_event})")
        if not r["same"]:
            problems.append(f"{base.name} vs {p.name}: events differ")
            print(json.dumps(r["first_difference"], indent=1))
    if len(trials) == 1:
        try:
            n = sum(1 for _ in iter_events(base))
            print(f"{base.name}: {n} events, every segment whole")
        except LogProblem as e:
            problems.append(str(e))
    for x in problems:
        print("PROBLEM:", x)
    if a.json:
        write_json(Path(a.json), {"results": results, "problems": problems})
    return 1 if problems else 0


# ------------------------------------------------------------ long runs that survive a stop
CRASH_ENV = "ZOMBIESIM_BENCH_CRASH"            # tests: "tick:N", "write:N" or "renamed:N" stops the process there


def _crash(kind: str, tick: int, path: Path | None = None) -> None:
    spec = os.environ.get(CRASH_ENV, "")
    if spec != f"{kind}:{tick}":
        return
    if kind == "write" and path is not None and path.exists():
        with open(path, "r+b") as f:              # half a file, as a power cut might leave it
            f.truncate(path.stat().st_size // 2)
    os._exit(17)


def clock_of(tick: int, tick_min: float = 5.0) -> str:
    m = int(round((20 * 60 + tick * tick_min) % 1440))
    return f"{m // 60:02d}:{m % 60:02d}"


class Instruments:
    """Per-tick counters that cost little: garbage collection, shortest-path searches, and the time
    spent writing the event log (output work, inside the step). Off with --no-instrument."""

    def __init__(self, on: bool = True):
        self.on = on
        self.reset()
        self._gc_t0 = None
        self._undo = []
        if not on:
            return
        import gc
        gc.callbacks.append(self._gc)
        self._undo.append(lambda: gc.callbacks.remove(self._gc))
        from zombiesim import events, world
        real_dij = world.dijkstra

        def dij(*args, **kw):
            t = time.perf_counter()
            try:
                return real_dij(*args, **kw)
            finally:
                self.trees += 1
                self.trees_s += time.perf_counter() - t
        world.dijkstra = dij
        self._undo.append(lambda: setattr(world, "dijkstra", real_dij))
        for name in ("ev", "flush", "piece"):
            real = getattr(events.EventLog, name)

            def timed(log, *args, _r=real, **kw):
                t = time.perf_counter()
                try:
                    return _r(log, *args, **kw)
                finally:
                    self.out_s += time.perf_counter() - t
            setattr(events.EventLog, name, timed)
            self._undo.append(lambda _n=name, _r=real: setattr(events.EventLog, _n, _r))

    def reset(self):
        self.gc_s = 0.0
        self.gc_runs = 0
        self.gc_gen2 = 0
        self.trees = 0
        self.trees_s = 0.0
        self.out_s = 0.0

    def _gc(self, phase, info):
        if phase == "start":
            self._gc_t0 = time.perf_counter()
        elif self._gc_t0 is not None:
            self.gc_s += time.perf_counter() - self._gc_t0
            self.gc_runs += 1
            self.gc_gen2 += info.get("generation") == 2
            self._gc_t0 = None

    def close(self):
        for f in reversed(self._undo):
            f()
        self._undo = []


SOAK_TICK_COLS = ["section", "tick", "clock", "ms", "gc_ms", "gc_runs", "gc_gen2", "trees", "trees_ms", "out_ms", "events"]
SOAK_ROW_COLS = ["section", "tick", "clock", "alive", "uninfected_in_county", "zombies", "groups", "largest_group",
                 "enclaves", "events", "cache_entries", "rss_mib", "peak_rss_mib", "cpu_s", "wall_s",
                 "ticks_ms_sum", "tick_ms_max", "loadavg_1m"]
MILESTONE_DAYS = (1, 2, 5, 10, 20, 50, 100)


class Soak:
    """A long trial in one folder:
        manifest.json      what ran, where, on which code; progress; recoveries; results
        rows.csv           every 12 ticks: census, groups, memory, CPU, the hour's tick times
        ticks.csv          every tick: time, garbage collection, path searches, log writing, events
        seg/NNNNNN/        the event log in numbered segments, one per restart interval
                           (segment.json: first and last event count, ticks, checksum, generators)
        restart/           restart points: gen_<tick>.ckpt.gz + gen_<tick>.json, two kept
                           (plus milestones and the start of any interval with a slow tick)
    With --mirror DIR, after each restart point the closed segments, the CSVs, the newest restart
    points and the manifest are copied (atomically, checksummed) to DIR, which outlives the machine."""

    def __init__(self, out: Path, spec: dict):
        from zombiesim.durable import Generations
        self.out = out
        self.spec = spec
        self.gens = Generations(out / "restart", keep=2)
        self.mirror = Path(spec["mirror"]) if spec.get("mirror") else None
        self.mgens = Generations(self.mirror / "restart", keep=2) if self.mirror else None

    # -- files
    def man_path(self):
        return self.out / "manifest.json"

    def save_manifest(self):
        from zombiesim.durable import write_json_atomic
        write_json_atomic(self.man_path(), self.m)

    def open_csvs(self, append: bool):
        mode = "a" if append else "w"
        self.rows_f = open(self.out / "rows.csv", mode, newline="")
        self.ticks_f = open(self.out / "ticks.csv", mode, newline="")
        self.rw, self.tw = csv.writer(self.rows_f), csv.writer(self.ticks_f)
        if not append:
            self.rw.writerow(SOAK_ROW_COLS)
            self.tw.writerow(SOAK_TICK_COLS)
            self.flush_csvs()

    def flush_csvs(self):
        for f in (self.rows_f, self.ticks_f):
            f.flush()
            os.fsync(f.fileno())

    def seg_dir(self, seq):
        return self.out / "seg" / f"{seq:06d}"

    # -- segments
    def open_segment(self, sim, seq, n, counts):
        from zombiesim import checkpoint, replay
        d = self.seg_dir(seq)
        if d.exists():
            import shutil
            shutil.rmtree(d)
        checkpoint.attach(sim, d, {"n": n, "counts": dict(counts)})
        self.seq = seq
        self.seg_start = {"seq": seq, "start_n": int(n), "start_tick": int(sim.tick), "rng_start": replay.rng_states(sim)}

    def close_segment(self, sim):
        from zombiesim.durable import sha256_file, write_json_atomic
        n, counts = sim.log.n, dict(sim.log.counts)
        sim.log.close()
        sim.snap.close()
        d = self.seg_dir(self.seq)
        gz = d / "events.jsonl.gz"
        with open(gz, "rb+") as f:
            os.fsync(f.fileno())
        rec = {**self.seg_start, "end_n": int(n), "end_tick": int(sim.tick), "gz_bytes": gz.stat().st_size,
               "gz_sha256": sha256_file(gz)}
        write_json_atomic(d / "segment.json", rec)
        self.m["segments_closed"] = self.seq + 1
        self.m.setdefault("segment_bytes", {})[str(self.seq)] = rec["gz_bytes"]
        return n, counts

    # -- the run
    def row(self, sim, section, window):
        from zombiesim.replay import census
        c = census(sim)
        cur, peak = rss_mib()
        groups = sim.social.groups
        sizes = [len(g.members) for g in groups.values()]
        la = _loadavg()
        self.rw.writerow([section, c["tick"], clock_of(c["tick"]), c["alive"], c["alive_uninfected_in_county"], c["zombies"],
                          len(groups), max(sizes, default=0), sum(1 for g in groups.values() if g.kind == "enclave"),
                          c["events"], len(sim.router._cache), cur, peak, round(time.process_time() - self.t0c, 2),
                          round(time.perf_counter() - self.t0w, 2), round(sum(window), 1), round(max(window), 1) if window else 0,
                          la[0] if la else None])
        self.m["peak_rss_mib"] = max(self.m.get("peak_rss_mib") or 0, peak)

    def boundary(self, sim, final=False):
        """Close the segment, write and verify a restart point, retire old ones, mirror, open the next."""
        from zombiesim import checkpoint
        tick = int(sim.tick)
        t0 = time.perf_counter()
        n, counts = self.close_segment(sim)
        self.flush_csvs()
        info = {"n": int(n), "seq_next": self.seq + 1, "rows_bytes": (self.out / "rows.csv").stat().st_size,
                "ticks_bytes": (self.out / "ticks.csv").stat().st_size, "day": tick // 288,
                "ended": sim.ended, "wall": time.strftime("%Y-%m-%dT%H:%M:%S%z")}
        day = tick // 288
        milestone = tick % 288 == 0 and day in MILESTONE_DAYS
        if milestone:
            self.gens.keep_also.add(tick)
        _, peak0 = rss_mib()
        ts = time.perf_counter()

        def write(tmp):
            checkpoint.save(sim, tmp)
            _crash("write", tick, tmp)
        rec = self.gens.commit(tick, write, info, crash_hook=lambda what, p: what == "renamed" and _crash("renamed", tick))
        save_s = time.perf_counter() - ts
        b = {"tick": tick, "clock": clock_of(tick), "close_and_save_s": round(time.perf_counter() - t0, 3), "save_s": round(save_s, 3),
             "ckpt_mb": round(rec["bytes"] / 1e6, 2), "peak_rss_before_mib": peak0, "peak_rss_after_mib": rss_mib()[1]}
        self.m["peak_rss_with_saves_mib"] = max(self.m.get("peak_rss_with_saves_mib") or 0, b["peak_rss_after_mib"])
        if milestone:
            from zombiesim.replay import census
            ms = self.m.setdefault("milestones", {})
            st = _tick_stats(self.out / "ticks.csv")
            ms[str(day)] = {"tick": tick, "census": census(sim), "ckpt_mb": b["ckpt_mb"], "save_s": b["save_s"],
                            "log_mb_so_far": round(sum(self.m["segment_bytes"].values()) / 1e6, 2),
                            "peak_rss_mib_so_far": self.m["peak_rss_mib"], "step_s_so_far": st["sum_s"],
                            "median_ms_so_far": st["median_ms"], "p95_ms_so_far": st["p95_ms"]}
        if sim.ended and "ended" not in self.m:
            self.m["ended"] = {**sim.ended, "seen_at_tick": tick}
        self.m["last_restart_tick"] = tick
        self.m["boundaries"].append(b)
        self.m["tick"] = tick
        self.m["steps_so_far"] = _tick_stats(self.out / "ticks.csv")
        if not final:
            self.open_segment(sim, self.seq + 1, n, counts)
        self.save_manifest()
        if self.mirror:
            tm = time.perf_counter()
            self.sync_mirror(rec)
            b["mirror_s"] = round(time.perf_counter() - tm, 3)
            self.save_manifest()
            from zombiesim.durable import copy_atomic
            copy_atomic(self.man_path(), self.mirror / "manifest.json")
        print(f"[{time.strftime('%H:%M:%S')}] {self.out.name}: tick {tick} (day {tick / 288:g}) saved "
              f"{b['ckpt_mb']} MB in {b['save_s']} s; peak {self.m['peak_rss_mib']} MiB", flush=True)

    def sync_mirror(self, rec):
        """Copy what is durable to the mirror: closed segments first, then the CSVs, then the restart
        point that refers to them, then the manifest. A mirror is always a consistent, older copy."""
        from zombiesim.durable import copy_atomic
        mm = self.m.setdefault("mirrored_segments", 0)
        for k in range(mm, self.m["segments_closed"]):
            d, md = self.seg_dir(k), self.mirror / "seg" / f"{k:06d}"
            seg = json.loads((d / "segment.json").read_text())
            copy_atomic(d / "events.jsonl.gz", md / "events.jsonl.gz", seg["gz_sha256"])
            copy_atomic(d / "events.idx", md / "events.idx")
            copy_atomic(d / "segment.json", md / "segment.json")
            self.m["mirrored_segments"] = k + 1
        for name in ("rows.csv", "ticks.csv"):
            copy_atomic(self.out / name, self.mirror / name)
        src = self.out / "restart" / rec["file"]

        def write(tmp):
            import shutil
            shutil.copyfile(src, tmp)
        self.mgens.keep_also = set()
        info = {k: v for k, v in rec.items() if k not in ("tick", "file", "sha256", "bytes")}
        mrec = self.mgens.commit(rec["tick"], write, info)
        if mrec["sha256"] != rec["sha256"]:
            raise IOError("mirrored restart point does not match its checksum")

    def run(self, sim, section):
        self.m["status"] = "running"
        every = int(self.spec["every"])
        last = int(self.spec["ticks"])
        slow_ms = float(self.spec.get("keep_slow_ms") or 0)
        ins = Instruments(not self.spec.get("no_instrument"))
        window, interval_slow, interval_start = [], False, int(sim.tick)
        stop_when_decided = bool(sim.cfg.run.get("stop_when_decided", False))
        from zombiesim.constants import M_ESCAPED as escaped
        try:
            while sim.tick < last:
                ins.reset()
                n0 = sim.log.n
                t = time.perf_counter()
                sim.step()
                ms = (time.perf_counter() - t) * 1000
                tick = int(sim.tick)
                self.tw.writerow([section, tick, clock_of(tick), round(ms, 2), round(ins.gc_s * 1000, 2), ins.gc_runs, ins.gc_gen2,
                                  ins.trees, round(ins.trees_s * 1000, 2), round(ins.out_s * 1000, 2), sim.log.n - n0])
                window.append(ms)
                if slow_ms and ms >= slow_ms:
                    interval_slow = True
                if tick % 12 == 0:
                    self.row(sim, section, window)
                    window = []
                    self.ticks_f.flush()
                _crash("tick", tick)
                extinct = (not sim.evacuation.queue and sim.living_count() == 0 and sim.Z.count_alive() == 0
                           and not (sim.H.alive & sim.H.infected & (sim.H.mode != escaped)).any())
                decided = sim.ended and not sim.evacuation.queue and stop_when_decided
                if sim.ended and "ended" not in self.m:
                    self.m["ended"] = {**sim.ended, "seen_at_tick": tick}
                if extinct or decided:
                    self.m["stopped_early"] = {"tick": tick, "day": tick / 288, "why": "extinct" if extinct else "decided"}
                    break
                if tick % every == 0 and tick < last:
                    if interval_slow:
                        self.gens.keep_also.add(interval_start)        # the restart point before a slow tick
                        self.m.setdefault("kept_for_slow_ticks", []).append(interval_start)
                    self.boundary(sim)
                    interval_slow, interval_start = False, tick
            if window:
                self.row(sim, section, window)
            if interval_slow:
                self.gens.keep_also.add(interval_start)
                self.m.setdefault("kept_for_slow_ticks", []).append(interval_start)
            self.boundary(sim, final=True)
        finally:
            ins.close()
        from zombiesim import replay
        self.m["census_end"] = replay.census(sim)
        self.m["rng_end"] = replay.rng_states(sim)
        self.m["state_digest_end"] = replay.state_digest(sim)
        self.finish()

    def fail(self, e):
        """Record the error, here and in the mirror, before the process goes."""
        import traceback
        self.m["error"] = repr(e)
        self.m["traceback"] = traceback.format_exc()[-4000:]
        self.m["status"] = "stopped" if isinstance(e, KeyboardInterrupt) else "error"
        self.save_manifest()
        if self.mirror:
            try:
                from zombiesim.durable import copy_atomic
                copy_atomic(self.man_path(), self.mirror / "manifest.json")
            except OSError:
                pass

    def finish(self):
        self.rows_f.close()
        self.ticks_f.close()
        self.m["steps"] = _tick_stats(self.out / "ticks.csv", top=10, rows=self.out / "rows.csv")
        self.m["log_mb"] = round(sum(self.m.get("segment_bytes", {}).values()) / 1e6, 2)
        self.m["daily_log_mb"] = _daily_log(self.out)
        self.m["status"] = "ok"
        self.m["finished"] = time.strftime("%Y-%m-%dT%H:%M:%S%z")
        self.save_manifest()
        if self.mirror:
            from zombiesim.durable import copy_atomic
            for name in ("rows.csv", "ticks.csv", "manifest.json"):
                copy_atomic(self.out / name, self.mirror / name)


def _read_ticks(path: Path):
    """Rows of a CSV this tool wrote; a last line cut short by a stop is left out."""
    with open(path, newline="") as f:
        for row in csv.DictReader(f):
            if None in row or any(v is None for v in row.values()):
                continue
            yield row


def _tick_stats(path: Path, top: int = 0, rows: Path | None = None) -> dict:
    """median, p95, p99, max and sum of tick times; the worst 12 ticks in a row; the slowest ticks
    with what else happened in them and the hour's counts around them."""
    ticks = []
    for r in _read_ticks(path):
        try:
            float(r["ms"])
        except (TypeError, ValueError):
            continue
        ticks.append(r)
    ms = [float(r["ms"]) for r in ticks]
    out = {"n": len(ms), "median_ms": round(pct(ms, 50), 2) if ms else None, "p95_ms": round(pct(ms, 95), 2) if ms else None,
           "p99_ms": round(pct(ms, 99), 2) if ms else None, "max_ms": round(max(ms), 2) if ms else None,
           "sum_s": round(sum(ms) / 1000, 2)}
    if len(ms) >= 12:
        w = sum(ms[:12])
        best, at = w, 11
        for i in range(12, len(ms)):
            w += ms[i] - ms[i - 12]
            if w > best:
                best, at = w, i
        out["worst_12_ticks"] = {"sum_s": round(best / 1000, 2), "from_tick": int(ticks[at - 11]["tick"]), "to_tick": int(ticks[at]["tick"])}
    if "gc_ms" in (ticks[0] if ticks else {}):
        out["gc_s"] = round(sum(float(r["gc_ms"] or 0) for r in ticks) / 1000, 2)
        out["trees"] = sum(int(r["trees"] or 0) for r in ticks)
        out["trees_s"] = round(sum(float(r["trees_ms"] or 0) for r in ticks) / 1000, 2)
        out["out_s"] = round(sum(float(r["out_ms"] or 0) for r in ticks) / 1000, 2)
    if top:
        hourly = {}
        if rows and rows.exists():
            for r in _read_ticks(rows):
                hourly[int(r["tick"])] = r
        slow = sorted(ticks, key=lambda r: -float(r["ms"]))[:top]
        out["slowest"] = []
        for r in slow:
            t = int(r["tick"])
            h = hourly.get(-(-t // 12) * 12) or {}
            out["slowest"].append({**{k: r[k] for k in r}, "tick": t, "day": round(t / 288, 2),
                                   "hour": {k: h.get(k) for k in ("alive", "zombies", "groups", "largest_group", "enclaves",
                                                                   "rss_mib", "loadavg_1m")}})
    return out


def _daily_log(out: Path) -> dict:
    """Compressed event log bytes per elapsed day (MB), from the segments' records."""
    days = {}
    for d in _seg_dirs(out):
        rec = d / "segment.json"
        if rec.exists():
            s = json.loads(rec.read_text())
            day = s["start_tick"] // 288
            days[day] = round(days.get(day, 0) + s["gz_bytes"] / 1e6, 3)
    return days


def _empty_target(p):
    if p.is_symlink() or (p.exists() and (not p.is_dir() or any(p.iterdir()))):
        raise SystemExit(f"{p}: use a new or empty directory")


def _check_mirror(out, mirror, run_id=None):
    a, b = out.resolve(), mirror.resolve()
    if a == b or a in b.parents or b in a.parents:
        raise SystemExit("output and mirror must be separate, non-overlapping directories")
    if run_id and (mirror / "manifest.json").is_file():
        other = json.loads((mirror / "manifest.json").read_text())
        if other.get("run_id") != run_id:
            raise SystemExit(f"{mirror}: mirror belongs to another trial")
    else:
        _empty_target(mirror)


def cmd_soak(a):
    from zombiesim.config import load_config
    from zombiesim.sim import Sim
    if a.resume:
        return soak_resume(Path(a.resume), a)
    if a.days is None and a.ticks is None:
        raise SystemExit("give --days or --ticks")
    ticks = a.ticks if a.ticks is not None else a.days * 288
    out = Path(a.out)
    if (out / "manifest.json").exists():
        sys.exit(f"{out} already holds a trial: carry it on with --resume {out}, or use a fresh folder")
    _empty_target(out)
    if a.mirror:
        _check_mirror(out, Path(a.mirror))
    out.mkdir(parents=True, exist_ok=True)
    spec = {"config": a.config, "seed": a.seed, "ticks": ticks, "every": a.every, "cache_trees": a.cache_trees,
            "set": a.set or [], "mirror": a.mirror, "keep_slow_ms": a.keep_slow_ms, "no_instrument": a.no_instrument}
    so = Soak(out, spec)
    ov = _overrides(a)
    so.m = {"id": out.name, "kind": "soak", "run_id": uuid.uuid4().hex, "argv": sys.argv, "spec": spec, "overrides": ov, "seed": a.seed,
            "cache_trees": a.cache_trees, "ticks": ticks, "started": time.strftime("%Y-%m-%dT%H:%M:%S%z"),
            "host": host_info(), "status": "starting", "boundaries": [], "recoveries": [], "processes": []}
    so.save_manifest()
    so.t0w, so.t0c = time.perf_counter(), time.process_time()
    so.open_csvs(append=False)
    try:
        t = time.perf_counter()
        # segment 0 is the run's own folder, as in `run`: the map and people files, and the events of setup
        sim = Sim(load_config(a.config, ov), out_dir=so.seg_dir(0), verbose=False)
        set_cache(sim, a.cache_trees)
        so.m["strain"] = getattr(sim, "strain", None)
        so.m["cache_trees_effective"] = getattr(sim.router, "max_cache", None)
        so.m["processes"].append({"started": so.m["started"], "from_tick": 0, "init_s": round(time.perf_counter() - t, 3),
                                  "host": host_info()})
        from zombiesim import replay
        so.seq = 0
        so.seg_start = {"seq": 0, "start_n": 0, "start_tick": int(sim.tick), "rng_start": replay.rng_states(sim)}
        so.save_manifest()
        so.run(sim, "live")
    except BaseException as e:
        so.fail(e)
        raise


def soak_resume(out: Path, a):
    """Carry a stopped soak on from its newest good restart point (restoring the folder from the
    mirror first if it is gone). Rows, tick times and event segments written after that point
    are dropped, so nothing is counted twice."""
    import shutil
    from zombiesim import checkpoint
    from zombiesim.durable import Generations
    mirror = Path(a.mirror) if a.mirror else None
    if not (out / "manifest.json").exists() or Generations(out / "restart").newest_valid()[0] is None:
        if mirror is None or not (mirror / "manifest.json").exists():
            sys.exit(f"{out}: nothing to resume from (and no mirror with a restart point)")
        _empty_target(out)
        source = json.loads((mirror / "manifest.json").read_text())
        if source.get("kind") != "soak" or source.get("status") == "ok":
            sys.exit(f"{mirror}: expected an unfinished soak")
        _check_mirror(out, mirror, source.get("run_id"))
        if Generations(mirror / "restart").newest_valid()[0] is None:
            sys.exit(f"{mirror}: no valid restart point")
        print(f"restoring {out} from the mirror {mirror}", flush=True)
        out.parent.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(dir=out.parent) as tmp:
            stage = Path(tmp) / "restore"
            shutil.copytree(mirror, stage)
            if Generations(stage / "restart").newest_valid()[0] is None:
                sys.exit("restored checkpoint failed verification")
            _empty_target(out)
            stage.replace(out)
        restored = True
    else:
        restored = False
    m = json.loads((out / "manifest.json").read_text())
    if m.get("kind") != "soak" or m.get("status") == "ok":
        sys.exit(f"{out}: expected an unfinished soak")
    spec = m["spec"]
    if mirror is None and spec.get("mirror"):
        mirror = Path(spec["mirror"])
    if mirror is not None:
        _check_mirror(out, mirror, m.get("run_id"))
        if not (mirror / "manifest.json").exists():
            m["mirrored_segments"] = 0
        spec["mirror"] = str(mirror)
    m.setdefault("run_id", uuid.uuid4().hex)
    so = Soak(out, spec)
    so.m = m
    rec, skipped = so.gens.newest_valid()
    if rec is None:
        sys.exit(f"{out}: no restart point passes its checks")
    # drop what came after the restart point
    for name, size in (("rows.csv", rec["rows_bytes"]), ("ticks.csv", rec["ticks_bytes"])):
        with open(out / name, "r+b") as f:
            f.truncate(size)
    dropped = [d.name for d in _seg_dirs(out) if int(d.name) >= rec["seq_next"]]
    for d in dropped:
        shutil.rmtree(out / "seg" / d)
    m["segments_closed"] = rec["seq_next"]
    m["segment_bytes"] = {k: v for k, v in m.get("segment_bytes", {}).items() if int(k) < rec["seq_next"]}
    m["mirrored_segments"] = min(m.get("mirrored_segments", 0), rec["seq_next"])
    m["boundaries"] = [b for b in m["boundaries"] if b["tick"] <= rec["tick"]]
    m["milestones"] = {k: v for k, v in m.get("milestones", {}).items() if v["tick"] <= rec["tick"]}
    for t in m.get("kept_for_slow_ticks", []):
        so.gens.keep_also.add(int(t))
    for d in MILESTONE_DAYS:
        if d * 288 <= rec["tick"]:
            so.gens.keep_also.add(d * 288)
    t = time.perf_counter()
    meta, sim = checkpoint.load(out / "restart" / rec["file"])
    set_cache(sim, spec.get("cache_trees"))
    load_s = time.perf_counter() - t
    if int(meta["n"]) != rec["n"] or int(sim.tick) != rec["tick"]:
        sys.exit(f"{out}: restart point at tick {rec['tick']} holds tick {sim.tick}, event {meta['n']}")
    started = time.strftime("%Y-%m-%dT%H:%M:%S%z")
    m["recoveries"].append({"at": started, "from_tick": rec["tick"], "skipped_damaged": [r["tick"] for r in skipped],
                            "segments_dropped": dropped, "load_s": round(load_s, 3), "restored_from_mirror": restored,
                            "reached_tick_before": m.get("tick")})
    m["processes"].append({"started": started, "from_tick": rec["tick"], "load_s": round(load_s, 3), "host": host_info()})
    so.t0w, so.t0c = time.perf_counter(), time.process_time()
    so.open_csvs(append=True)
    so.open_segment(sim, rec["seq_next"], meta["n"], meta["counts"])
    so.save_manifest()
    print(f"resumed {out.name} at tick {rec['tick']}" + (f" (skipped damaged {[r['tick'] for r in skipped]})" if skipped else ""), flush=True)
    try:
        so.run(sim, f"after_resume_{rec['tick']}")
    except BaseException as e:
        so.fail(e)
        raise


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="cmd", required=True)
    r = sub.add_parser("run", help="build a county, run it, time it")
    r.add_argument("-c", "--config", default=None)
    r.add_argument("--seed", type=int, default=1)
    r.add_argument("--ticks", type=int, required=True, help="stop at this tick (288 = one elapsed day)")
    r.add_argument("--save-at", type=int, action="append", help="save a checkpoint at this tick (repeatable)")
    r.add_argument("--reload", action="store_true", help="after each save, carry on from the loaded checkpoint")
    r.add_argument("--cache-trees", type=int, default=None, help="route cache size (default: the engine's)")
    r.add_argument("-s", "--set", action="append", help="config override key=value (repeatable)")
    r.add_argument("-o", "--out", required=True)
    w = sub.add_parser("wake", help="load a checkpoint in this fresh process, step, save")
    w.add_argument("checkpoint")
    w.add_argument("--ticks", type=int, default=12)
    w.add_argument("--cache-trees", type=int, default=None)
    w.add_argument("-o", "--out", required=True)
    c = sub.add_parser("compare", help="a table of trials; --events also compares their logs")
    c.add_argument("trials", nargs="+")
    c.add_argument("--events", action="store_true")
    c.add_argument("--since", type=int, default=None, help="compare events from this tick on")
    k = sub.add_parser("soak", help="a long run in restartable intervals, mirrored to persistent storage")
    k.add_argument("-c", "--config", default=None)
    k.add_argument("--seed", type=int, default=1)
    k.add_argument("--days", type=int, default=None, help="elapsed days (288 ticks each, from 20:00)")
    k.add_argument("--ticks", type=int, default=None)
    k.add_argument("--every", type=int, default=288, help="ticks between restart points (a day)")
    k.add_argument("--cache-trees", type=int, default=None)
    k.add_argument("--keep-slow-ms", type=float, default=3000.0, help="keep the restart point before any tick this slow")
    k.add_argument("--no-instrument", action="store_true", help="no per-tick gc, path-search or log-writing counters")
    k.add_argument("--mirror", default=None, help="persistent folder to copy each restart point to")
    k.add_argument("--resume", default=None, metavar="OUT", help="carry on a stopped soak in OUT")
    k.add_argument("-s", "--set", action="append", help="config override key=value (repeatable)")
    k.add_argument("-o", "--out", default=None)
    v = sub.add_parser("verify", help="are the trials finished, their logs whole, their events the same? (exit 1 if not)")
    v.add_argument("trials", nargs="+")
    v.add_argument("--from-event", type=int, default=0, help="compare from this event index (a save's event count)")
    v.add_argument("--json", default=None)
    a = ap.parse_args(argv)
    if a.cmd == "soak" and not a.resume and not a.out:
        ap.error("soak needs -o (or --resume)")
    rc = {"run": cmd_run, "wake": cmd_wake, "compare": cmd_compare, "soak": cmd_soak, "verify": cmd_verify}[a.cmd](a)
    return int(rc or 0)


if __name__ == "__main__":
    sys.exit(main())
