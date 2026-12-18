"""B3b.1 review numbers: run `zsim population` on the bundled maps and seeds and summarise.

    cargo build --release --manifest-path rust/Cargo.toml
    python tools/phase3/population_seeds.py --out /tmp/b3b1            # review seeds
    python tools/phase3/population_seeds.py --out /tmp/b3b1 --holdout  # seeds 19, 73, 211 (final B3b only)

Writes one JSON per run plus summary.md (a table per map). Resident lists are never printed:
only aggregates, timings, peak RSS, violations, and with --describe the sample households.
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


def run(cfg: str, seed: int, describe: int) -> dict:
    cmd = [str(ZSIM), "population", "--config", cfg, "--set", f"run.seed={seed}", "--root", str(ROOT)]
    if describe:
        cmd += ["--describe", str(describe)]
    p = subprocess.run(cmd, capture_output=True, text=True, check=False)
    if p.returncode not in (0, 1):
        raise SystemExit(f"{cfg} seed {seed}: {p.stderr}")
    return json.loads(p.stdout)


def row(name: str, seed: int, d: dict) -> list[str]:
    s = d["summary"]
    nm = s["names"]
    k = s["kinds"]
    sz = s["household_sizes"]
    return [
        name, str(seed), str(s["residents"]), str(s["ordinary_households"]), f'{s["mean_household_size"]:.2f}',
        "/".join(str(sz.get(str(i), 0)) for i in range(1, 8)),
        f'{s["median_age"]:.1f}', f'{s["female_share"]:.3f}', f'{s["homes_with_minors_share"]:.3f}',
        str(s["adult_only_homes"]), str(s["one_guardian_homes"]), f'{s["one_guardian_female_share"]:.2f}',
        str(k.get("blended", 0)), str(k.get("multigenerational", 0)), str(k.get("grandparents", 0)),
        f'{nm["full_name_shared_share"]:.3f}', str(nm["within_home_collisions"]), str(nm["non_ascii_names"]),
        str(d["violations"]), f'{d["run"]["population_s"] * 1000:.0f}', f'{d["run"]["peak_rss_mib"]:.0f}',
    ]


HEAD = ["map", "seed", "residents", "homes", "mean", "sizes 1-7", "median age", "female", "minor homes",
        "adult-only", "1-guardian", "1-g female", "blended", "multigen", "grandparents", "full-name shared",
        "in-home dup", "non-ASCII", "violations", "gen ms", "peak MiB"]


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", type=Path, required=True)
    ap.add_argument("--holdout", action="store_true")
    ap.add_argument("--describe", type=int, default=0)
    a = ap.parse_args()
    a.out.mkdir(parents=True, exist_ok=True)
    seeds = HOLDOUT if a.holdout else REVIEW
    plan = [("small", "configs/small.yaml", [1]), ("east", "configs/navarro_east.yaml", [1]),
            ("navarro", "configs/navarro.yaml", seeds)]
    lines = ["| " + " | ".join(HEAD) + " |", "|" + "---|" * len(HEAD)]
    nav = []
    for name, cfg, ss in plan:
        for seed in ss:
            d = run(cfg, seed, a.describe)
            (a.out / f"{name}_s{seed}.json").write_text(json.dumps(d, indent=1, ensure_ascii=False), encoding="utf-8")
            lines.append("| " + " | ".join(row(name, seed, d)) + " |")
            if name == "navarro":
                nav.append(d)
    if nav:
        def agg(f):
            xs = [f(d) for d in nav]
            return f"{statistics.mean(xs):.3f} [{min(xs):.3f}, {max(xs):.3f}]"
        lines += ["", f"Navarro over seeds {seeds}: mean [min, max]", ""]
        for label, f in [
            ("median age", lambda d: d["summary"]["median_age"]),
            ("female share", lambda d: d["summary"]["female_share"]),
            ("homes with minors", lambda d: d["summary"]["homes_with_minors_share"]),
            ("one-guardian homes", lambda d: d["summary"]["one_guardian_homes"]),
            ("one-guardian female share", lambda d: d["summary"]["one_guardian_female_share"]),
            ("full-name shared share", lambda d: d["summary"]["names"]["full_name_shared_share"]),
            ("within-home name collisions", lambda d: d["summary"]["names"]["within_home_collisions"]),
            ("sibling-name retries", lambda d: d["summary"]["generation"]["sibling_name_retries"]),
            ("template fallbacks", lambda d: d["summary"]["generation"]["template_fallbacks"]),
            ("violations", lambda d: d["violations"]),
            ("generation ms", lambda d: d["run"]["population_s"] * 1000),
            ("peak RSS MiB", lambda d: d["run"]["peak_rss_mib"]),
        ]:
            lines.append(f"- {label}: {agg(f)}")
    (a.out / "summary.md").write_text("\n".join(lines) + "\n", encoding="utf-8")
    print("\n".join(lines))


if __name__ == "__main__":
    main()
