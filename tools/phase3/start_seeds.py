"""B3c review numbers: the native start (`zsim start`) on the bundled maps and seeds.

    cargo build --release --manifest-path rust/Cargo.toml
    python tools/phase3/start_seeds.py --out /tmp/b3c            # small, East, Navarro seed 1 + review sweep
    python tools/phase3/start_seeds.py --out /tmp/b3c --keep     # also keep seed 1's two files per map

Runs fully offline from the bundled maps, configs and name tables (no Python engine, no
snapshots, no recorded draws). Writes one JSON per run plus summary.md: a row per run with
hashes, invariant counts, stage timings, init and total peak RSS, the outbreak and the start's
aggregates, a Wednesday 10:30 row per map, and household traces for seed 1. Large files stay
outside Git (the output folder).
"""
from __future__ import annotations

import argparse
import json
import statistics
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
ZSIM = ROOT / "rust/target/release/zsim"
MAPS = [("small", "configs/small.yaml"), ("east", "configs/navarro_east.yaml"), ("navarro", "configs/navarro.yaml")]
REVIEW = [1, 2, 3, 4, 5, 6, 7, 8, 11, 42]
WEEKDAY = ["--set", "run.start_day_of_week=2", "--set", "run.start_hour=10.5"]
# review 6412473251: a start off the quarter hour, and Sunday 23:59 into Monday
EXTRA = [
    ("Wed 10:06", ["--set", "run.start_day_of_week=2", "--set", "run.start_hour=10.1"]),
    ("Sun 23:59", ["--set", "run.start_day_of_week=6", "--set", "run.start_hour=23.99"]),
]
TRACE = "0,1,2,3,4,5,6,7,8,9"


def run(cfg: str, seed: int, out: Path, tag: str, extra: list[str], keep: bool) -> dict:
    cmd = [str(ZSIM), "start", "--config", cfg, "--set", f"run.seed={seed}", "--root", str(ROOT)] + extra
    if keep:
        cmd += ["-o", str(out / f"{tag}.zsfx"), "--native", str(out / f"{tag}.native.zsfx")]
    p = subprocess.run(cmd, capture_output=True, text=True, check=False)
    if p.returncode not in (0, 1):
        raise SystemExit(f"{tag}: {p.stderr}")
    d = json.loads(p.stdout)
    d["exit"] = p.returncode
    (out / f"{tag}.json").write_text(json.dumps(d, indent=1))
    return d


def stage_times(d: dict) -> str:
    t = d["run"]["times_s"]
    keys = ["load_world_s", "population_s", "schedule_s", "cast_s", "start_s", "checks_s", "encode_s", "decode_s"]
    return " / ".join(f"{t.get(k, 0):.2f}" for k in keys)


def row(name: str, seed: int, when: str, d: dict) -> list[str]:
    s, v, r = d["summary"], d["violations"], d["run"]
    return [
        name, str(seed), when,
        "/".join(str(v[k]) for k in ("roster", "schedule", "cast", "start")),
        "yes" if d["roundtrip"] else "NO",
        str(s["people"]), str(s["inside"]), str(s["on_the_road"]), str(s["patients"]),
        str(s["patient_zero"]) if s["patient_zero"] is not None else "-", str(s["turn_tick"]),
        str(s["vehicles"]), str(s["vehicles_at_the_roadside"]), f'{s["fuel_litres"]:.0f}',
        str(s["water_operators"]), f'{s["food_person_days"]:.0f}', str(s["guns_at_home"]),
        f'{r["total"]["wall_s"]:.2f}', stage_times(d), f'{r["init_peak_rss_mib"]:.0f}', f'{r["peak_rss_mib"]:.0f}',
        d["tickzero_sha256"][:12], d["native_sha256"][:12],
    ]


HEAD = [
    "map", "seed", "start", "violations r/s/c/start", "round trip", "people", "inside", "road", "patients",
    "patient zero", "turn tick", "vehicles", "roadside", "fuel l", "operators", "food p-days", "guns",
    "wall s", "load/pop/sched/cast/start/checks/encode/decode s", "init RSS MiB", "peak RSS MiB",
    "tickzero sha", "native sha",
]


def table(rows: list[list[str]]) -> str:
    out = ["| " + " | ".join(HEAD) + " |", "|" + "---|" * len(HEAD)]
    out += ["| " + " | ".join(r) + " |" for r in rows]
    return "\n".join(out)


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", required=True)
    ap.add_argument("--keep", action="store_true", help="keep seed 1's tick-zero and native files")
    a = ap.parse_args()
    out = Path(a.out)
    out.mkdir(parents=True, exist_ok=True)
    rows, traces, weeks, nav = [], [], [], []
    for name, cfg in MAPS:
        for when, extra in (("Fri 20:00", []), ("Wed 10:30", WEEKDAY)):
            tag = f"{name}-s1-{'night' if not extra else 'weekday'}"
            d = run(cfg, 1, out, tag, extra + ["--households", TRACE, "--exceptions", "2"], a.keep)
            rows.append(row(name, 1, when, d))
            traces.append(f"### {name} seed 1, {when}\n\n```\n" + "\n".join(d["households"]) + "```\n")
            weeks.append(f"### {name} seed 1, {when}\n\n```\n" + "\n".join(d["exception_households"]) + "```\n")
            if name == "navarro" and not extra:
                nav.append(d)
        for when, extra in EXTRA:
            tag = f"{name}-s1-{when.split()[0].lower()}{when.split()[1].replace(':', '')}"
            rows.append(row(name, 1, when, run(cfg, 1, out, tag, extra, False)))
    for seed in REVIEW[1:]:
        d = run("configs/navarro.yaml", seed, out, f"navarro-s{seed}-night", [], False)
        rows.append(row("navarro", seed, "Fri 20:00", d))
        nav.append(d)
    bad = sum(sum(d["violations"].values()) for d in nav)
    agg = {
        k: (min(x), statistics.median(x), max(x))
        for k, x in {
            "wall s": [d["run"]["total"]["wall_s"] for d in nav],
            "init RSS MiB": [d["run"]["init_peak_rss_mib"] for d in nav],
            "peak RSS MiB": [d["run"]["peak_rss_mib"] for d in nav],
            "turn tick": [d["summary"]["turn_tick"] for d in nav],
            "vehicles away": [d["summary"]["vehicles_away_from_home"] for d in nav],
        }.items()
    }
    md = ["# B3c native start: bundled maps and the Navarro review seeds", ""]
    md += [f"zsim: `{ZSIM.relative_to(ROOT)}`; violations across the {len(nav)} Navarro night runs: {bad}", ""]
    md += [table(rows), "", "## Navarro review seeds (min / median / max)", ""]
    md += [f"- {k}: {lo:.2f} / {mid:.2f} / {hi:.2f}" for k, (lo, mid, hi) in agg.items()]
    md += ["", "## Start-week exceptions (patient zero's household first, then a minor's changed carer)", ""]
    md += weeks
    md += ["", "## Household traces (households 0-9, seed 1)", ""] + traces
    (out / "summary.md").write_text("\n".join(md))
    print((out / "summary.md").read_text()[:6000])


if __name__ == "__main__":
    main()
