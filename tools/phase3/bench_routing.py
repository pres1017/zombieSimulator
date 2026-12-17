"""Time the Python and Rust routers on the same recorded routing workload (Phase 3, milestone A).

Each run is a fresh process answering a routing fixture's calls (tools/phase3/export_routing.py
replay for Python, `zsim replay` for Rust), so both start from the same state with the same
inputs on the same machine. Runs alternate Python and Rust, `--repeat` times per scenario.
Reading the fixture, building the router and answering the calls are timed separately;
only answering counts as the kernel's time. Results are written after every run.

    cargo build --release --manifest-path rust/Cargo.toml
    OPENBLAS_NUM_THREADS=1 python tools/phase3/bench_routing.py FIXTURE --out DIR [--repeat 3]

Scenarios (cache = trees kept; cold = from --spike-tick with no trees, warm = the whole trace):
cold and warm at caches 150 and 2,500, both engines; and for Rust alone, whole-map trees stored
densely (Python's layout) and each tick's calls answered together by destination ("batched").
"""
from __future__ import annotations

import argparse
import json
import os
import platform
import statistics
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


def scenarios(spike: int):
    both = []
    for cache in (150, 2500):
        both.append({"name": f"cold{cache}", "cache": cache, "from_tick": spike})
        both.append({"name": f"warm{cache}", "cache": cache, "from_tick": None})
    rust_only = [
        {"name": "warm150_dense", "cache": 150, "from_tick": None, "rust": ["--store", "dense"]},
        {"name": "warm2500_dense", "cache": 2500, "from_tick": None, "rust": ["--store", "dense"]},
        {"name": "cold_batched", "cache": 0, "from_tick": spike, "rust": ["--batch"]},
        {"name": "warm_batched", "cache": 0, "from_tick": None, "rust": ["--batch"]},
    ]
    return both, rust_only


def run_python(fixture, sc, tmp):
    out = tmp / "py.json"
    cmd = [sys.executable, str(ROOT / "tools/phase3/export_routing.py"), "replay", str(fixture), "--cache", str(sc["cache"]), "--json", str(out)]
    if sc["from_tick"] is not None:
        cmd += ["--from-tick", str(sc["from_tick"])]
    t = time.perf_counter()
    p = subprocess.run(cmd, capture_output=True, text=True, env={**os.environ, "OPENBLAS_NUM_THREADS": "1"})
    proc_s = time.perf_counter() - t
    if p.returncode not in (0,):
        raise SystemExit(f"python replay failed ({p.returncode}): {p.stdout[-500:]} {p.stderr[-2000:]}")
    r = json.loads(out.read_text())
    return {"engine": "python", "process_s": proc_s, "parse_s": r["parse_s"], "build_s": r["build_s"][0],
            "run_wall_s": r["seconds"][0], "run_cpu_s": r["cpu_s"][0], "searches": r["searches"],
            "answers_match": r["first_mismatch"] is None, "peak_rss_mib": r["peak_rss_mib"],
            "per_tick_ms": dict((int(t), ms) for t, ms in r["per_tick_ms"])}


def run_rust(zsim, fixture, sc, tmp):
    out = tmp / "rs.json"
    cmd = [str(zsim), "replay", str(fixture), "--cache", str(sc["cache"]), "--json", str(out), *sc.get("rust", [])]
    if sc["from_tick"] is not None:
        cmd += ["--from-tick", str(sc["from_tick"])]
    t = time.perf_counter()
    p = subprocess.run(cmd, capture_output=True, text=True)
    proc_s = time.perf_counter() - t
    if p.returncode not in (0,):
        raise SystemExit(f"zsim replay failed ({p.returncode}): {p.stdout[-2000:]} {p.stderr[-2000:]}")
    r = json.loads(out.read_text())
    x = r["runs"][0]
    return {"engine": "rust", "process_s": proc_s, "parse_s": r["parse"]["wall_s"], "build_s": x["build"]["wall_s"],
            "run_wall_s": x["run"]["wall_s"], "run_cpu_s": x["run"]["cpu_s"], "searches": x["searches"],
            "hits": x["hits"], "retries": x["retries"], "edges_relaxed": x["edges_relaxed"],
            "run_allocs": x["run"]["allocs"], "run_alloc_mib": x["run"]["alloc_mib"], "run_heap_peak_mib": x["run"]["heap_peak_mib"],
            "cache_mib_end": x["cache_bytes_end"] / 1048576, "answers_match": r["answers_match"],
            "search_counts_match": r["search_counts_match"], "peak_rss_mib": r["peak_rss_mib"],
            "build_profile": r["build_profile"], "per_tick_ms": dict((int(t), ms) for t, ms in r["per_tick_ms"])}


def summary(runs, spike):
    def med(k):
        v = [r[k] for r in runs if r.get(k) is not None]
        return round(statistics.median(v), 4) if v else None
    s = {k: med(k) for k in ("process_s", "parse_s", "build_s", "run_wall_s", "run_cpu_s", "peak_rss_mib")}
    s["run_wall_s_all"] = [round(r["run_wall_s"], 4) for r in runs]
    s["spike_tick_ms"] = round(statistics.median(r["per_tick_ms"].get(spike, float("nan")) for r in runs), 1)
    for k in ("searches", "hits", "retries", "answers_match", "search_counts_match", "run_allocs", "run_alloc_mib",
              "run_heap_peak_mib", "cache_mib_end", "build_profile"):
        if k in runs[0]:
            s[k] = runs[0][k]
    return s


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("fixture")
    ap.add_argument("--zsim", default=str(ROOT / "rust/target/release/zsim"))
    ap.add_argument("--repeat", type=int, default=3)
    ap.add_argument("--spike-tick", type=int, default=5306)
    ap.add_argument("--only", nargs="*", help="scenario names to run")
    ap.add_argument("--out", required=True)
    a = ap.parse_args(argv)
    out = Path(a.out)
    out.mkdir(parents=True, exist_ok=True)
    tmp = out / ".tmp"
    tmp.mkdir(exist_ok=True)
    git = subprocess.run(["git", "-C", str(ROOT), "rev-parse", "HEAD"], capture_output=True, text=True).stdout.strip()
    res = {"fixture": a.fixture, "repeat": a.repeat, "spike_tick": a.spike_tick, "source_sha": git,
           "machine": {"python": platform.python_version(), "cpus": os.cpu_count(), "platform": platform.platform(),
                       "cpu": next((ln.split(":", 1)[1].strip() for ln in Path("/proc/cpuinfo").read_text().splitlines()
                                    if ln.startswith("model name")), None) if Path("/proc/cpuinfo").exists() else None},
           "started": time.strftime("%Y-%m-%dT%H:%M:%S%z"), "scenarios": {}}
    both, rust_only = scenarios(a.spike_tick)
    path = out / "bench_routing.json"
    for sc in both + rust_only:
        if a.only and sc["name"] not in a.only:
            continue
        runs = {"python": [], "rust": []}
        for i in range(a.repeat):
            if "rust" not in sc:
                runs["python"].append(run_python(a.fixture, sc, tmp))
            runs["rust"].append(run_rust(a.zsim, a.fixture, sc, tmp))
            res["scenarios"][sc["name"]] = {"config": sc, **{e: summary(r, a.spike_tick) for e, r in runs.items() if r}}
            path.write_text(json.dumps(res, indent=1))          # after every run: an interruption keeps what's done
            print(f"{sc['name']} run {i + 1}: " + ", ".join(f"{e} {r[-1]['run_wall_s']:.3f} s" for e, r in runs.items() if r), flush=True)
    res["finished"] = time.strftime("%Y-%m-%dT%H:%M:%S%z")
    path.write_text(json.dumps(res, indent=1))
    print(path)


if __name__ == "__main__":
    sys.exit(main())
