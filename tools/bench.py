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
    # compare runs: one table, and where their logs part
    python tools/bench.py compare bench/s1_2500 bench/s1_150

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
    return {"cpu": cpu, "cores": os.cpu_count(), "python": platform.python_version(), "numpy": numpy.__version__,
            "scipy": scipy.__version__, "platform": platform.platform(),
            "threads": {k: os.environ.get(k) for k in THREAD_VARS},
            "git_sha": git("rev-parse", "HEAD"), "git_dirty": bool(git("status", "--porcelain", "--untracked-files=no"))}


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
        saves = [v for k, v in m["phases"].items() if k.startswith("save")]
        loads = [v for k, v in m["phases"].items() if k.startswith("load")]
        st = m.get("steps") or {}
        ev = m.get("events") or {}
        print(f"| {p.name} | {m.get('cache_trees_effective', m.get('cache_trees'))} | {m['status']} | {st.get('sum_s')} | "
              f"{st.get('p95_ms')} | {st.get('max_ms')} | {m.get('peak_rss_sim_mib', m.get('peak_rss_mib'))} | "
              f"{', '.join(str(s['s']) for s in saves) or '-'} | {', '.join(str(s.get('mb')) for s in saves) or '-'} | "
              f"{', '.join(str(s['s']) for s in loads) or '-'} | {ev.get('lines')} | {str(ev.get('sha256'))[:12]} |")
    del keys
    if a.events and len(ms) >= 2:
        from zombiesim import replay
        base = ms[0][0]
        la = []
        for d in log_segments(base):
            la += replay.read_events(d)
        for p, _ in ms[1:]:
            lb = []
            for d in log_segments(p):
                lb += replay.read_events(d)
            if a.since is not None:
                la2 = [x for x in la if replay._tick(x) >= a.since]
                lb = [x for x in lb if replay._tick(x) >= a.since]
            else:
                la2 = la
            d = replay.first_difference(la2, lb)
            print(f"\n{base.name} vs {p.name}: " + ("same events" if d is None else json.dumps(d, indent=1)))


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
    a = ap.parse_args(argv)
    {"run": cmd_run, "wake": cmd_wake, "compare": cmd_compare}[a.cmd](a)


if __name__ == "__main__":
    main()
