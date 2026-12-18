"""B3b.2 review numbers: weekly work, school and care plans on the bundled maps and seeds.

    cargo build --release --manifest-path rust/Cargo.toml
    python tools/phase3/schedule_seeds.py --out /tmp/b3b2             # review seeds
    python tools/phase3/schedule_seeds.py --out /tmp/b3b2 --holdout   # seeds 19, 73, 211 (final B3b only)

Writes one JSON per run plus summary.md: a table per run (staffing, schools, care, the Friday
10:00, Friday 20:00 and Saturday 10:00 snapshots, timings, peak RSS) and Navarro aggregates.
Only aggregates are printed; planned places, not live movement.
"""
from __future__ import annotations

import argparse
import json
import statistics
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
ZSIM = ROOT / "rust/target/release/zsim"
REVIEW = [1, 2, 3, 4, 5, 6, 7, 8, 11, 42]
HOLDOUT = [19, 73, 211]
SECTORS = ["industrial", "retail", "education", "health_care", "agriculture", "public_services",
           "logistics_trades", "other_services"]


def run(cfg: str, seed: int, households: str | None) -> dict:
    cmd = [str(ZSIM), "population", "--config", cfg, "--set", f"run.seed={seed}", "--root", str(ROOT)]
    if households:
        cmd += ["--households", households]
    p = subprocess.run(cmd, capture_output=True, text=True, check=False)
    if p.returncode not in (0, 1):
        raise SystemExit(f"{cfg} seed {seed}: {p.stderr}")
    return json.loads(p.stdout)


def row(name: str, seed: int, d: dict) -> list[str]:
    s = d["schedule"]
    sec = s["sectors"]
    sch = s["schools"]
    care = s["care"]
    rep = care["repairs"]
    snap = s["snapshots"]
    hosp = s["essential_min_on_shift"].get("hospital", ["-"] * 3)
    mobile = sum(sec[k]["mobile_or_remote"] for k in SECTORS) / max(1, s["workers"])
    return [
        name, str(seed), str(s["workers"]), f'{s["workers_share_of_residents"]:.3f}',
        "/".join(f'{sec[k]["share"] * 100:.0f}' for k in SECTORS), f"{mobile:.2f}",
        f'{s["commute_km"]["median"]:.1f}/{s["commute_km"]["p90"]:.1f}',
        "/".join(str(x) for x in hosp), f'{len(s["post_shortages"])}/{s["required_posts"]}',
        str(len(s["empty_critical_sites"])),
        f'{sch["enrolled"]}/{sch["seats"]}', str(sch["unplaced"]), str(sch["band_fallbacks"]), str(sch["siblings_split"]),
        f'{sch["distance_km"]["median"]:.1f}', str(s["childcare"]["children"]),
        f'{rep["school_care"]}/{rep["childcare_center"]}/{rep["shift_swap"]}/{rep["neighbor_or_relative"]}/{rep["stopped_working"]}/{rep["backfilled"]}',
        str(care["unresolved_steps"]),
        "/".join(f'{snap[t]["households_apart_share"]:.2f}' for t in ("fri_10", "fri_20", "sat_10")),
        "/".join(f'{snap[t]["dependents_covered"]}={snap[t]["dependents_needing_an_adult"]}' for t in ("fri_10", "fri_20", "sat_10")),
        str(d["schedule_violations"]), f'{d["run"]["schedule_s"] * 1000:.0f}', f'{d["run"]["peak_rss_mib"]:.0f}',
    ]


HEAD = ["map", "seed", "workers", "share", "sector % (ind/ret/edu/hlth/ag/pub/log/oth)", "mobile+remote",
        "commute km med/p90", "hospital min day/swing/night", "posts short/required", "empty critical", "students/seats", "unplaced",
        "band fallbacks", "siblings split", "school km", "childcare kids",
        "repairs ext/center/swap/backup/quit/backfill", "care gaps", "homes apart F10/F20/S10",
        "covered=needing F10/F20/S10", "violations", "sched ms", "peak MiB"]


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", type=Path, required=True)
    ap.add_argument("--holdout", action="store_true")
    ap.add_argument("--households", default="19388,11968,15018,20375,1238",
                    help="Navarro seed-1 households to describe (the PR 8 sample)")
    a = ap.parse_args()
    a.out.mkdir(parents=True, exist_ok=True)
    seeds = HOLDOUT if a.holdout else REVIEW
    plan = [("small", "configs/small.yaml", [1]), ("east", "configs/navarro_east.yaml", [1]),
            ("navarro", "configs/navarro.yaml", seeds)]
    lines = ["| " + " | ".join(HEAD) + " |", "|" + "---|" * len(HEAD)]
    nav = []
    for name, cfg, ss in plan:
        for seed in ss:
            hh = a.households if (name == "navarro" and seed == 1 and not a.holdout) else None
            d = run(cfg, seed, hh)
            (a.out / f"{name}_s{seed}.json").write_text(json.dumps(d, indent=1, ensure_ascii=False), encoding="utf-8")
            lines.append("| " + " | ".join(row(name, seed, d)) + " |")
            if name == "navarro":
                nav.append(d)
    if nav:
        def agg(f, fmt="{:.3f}"):
            xs = [f(d) for d in nav]
            return f"{fmt.format(statistics.mean(xs))} [{fmt.format(min(xs))}, {fmt.format(max(xs))}]"
        lines += ["", f"Navarro over seeds {seeds}: mean [min, max]", ""]
        for label, f in [
            ("workers share", lambda d: d["schedule"]["workers_share_of_residents"]),
            *[(f"{k} share", (lambda k: lambda d: d["schedule"]["sectors"][k]["share"])(k)) for k in SECTORS],
            ("commute km median", lambda d: d["schedule"]["commute_km"]["median"]),
            ("school km median", lambda d: d["schedule"]["schools"]["distance_km"]["median"]),
            ("band fallbacks", lambda d: d["schedule"]["schools"]["band_fallbacks"]),
            ("unplaced students", lambda d: d["schedule"]["schools"]["unplaced"]),
            ("childcare children", lambda d: d["schedule"]["childcare"]["children"]),
            ("neighbor/relative handoffs", lambda d: d["schedule"]["care"]["repairs"]["neighbor_or_relative"]),
            ("shift swaps", lambda d: d["schedule"]["care"]["repairs"]["shift_swap"]),
            ("stopped working", lambda d: d["schedule"]["care"]["repairs"]["stopped_working"]),
            ("unresolved care steps", lambda d: d["schedule"]["care"]["unresolved_steps"]),
            ("homes apart Fri 10:00", lambda d: d["schedule"]["snapshots"]["fri_10"]["households_apart_share"]),
            ("homes apart Fri 20:00", lambda d: d["schedule"]["snapshots"]["fri_20"]["households_apart_share"]),
            ("homes apart Sat 10:00", lambda d: d["schedule"]["snapshots"]["sat_10"]["households_apart_share"]),
            ("schedule violations", lambda d: d["schedule_violations"]),
            ("schedule ms", lambda d: d["run"]["schedule_s"] * 1000),
            ("schedule check ms", lambda d: d["run"]["schedule_check_s"] * 1000),
            ("peak RSS MiB", lambda d: d["run"]["peak_rss_mib"]),
        ]:
            lines.append(f"- {label}: {agg(f)}")
        first = nav[0]
        if "named_households" in first:
            lines += ["", "Sample households (Navarro seed 1):", "", "```"] + [
                x.rstrip() for x in first["named_households"][1::2]] + ["```"]
    (a.out / "summary.md").write_text("\n".join(lines) + "\n", encoding="utf-8")
    print("\n".join(lines))


if __name__ == "__main__":
    main()
