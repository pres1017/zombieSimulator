"""B3b.3 review numbers: the starting cast on the bundled maps and seeds.

    cargo build --release --manifest-path rust/Cargo.toml
    python tools/phase3/cast_seeds.py --out /tmp/b3b3             # review seeds
    python tools/phase3/cast_seeds.py --out /tmp/b3b3 --holdout   # seeds 19, 73, 211 (final B3b only)

Writes one JSON per run plus summary.md: a row per run at the configured start (Friday 20:00),
a Wednesday 10:30 row per map (people out at work and school), Navarro aggregates, rare cases,
and one fixed-seed family per map at both times. Only aggregates and the sample families are
printed.
"""
from __future__ import annotations

import argparse
import json
import re
import statistics
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
ZSIM = ROOT / "rust/target/release/zsim"
REVIEW = [1, 2, 3, 4, 5, 6, 7, 8, 11, 42]
HOLDOUT = [19, 73, 211]
WEEKDAY = ["--set", "run.start_day_of_week=2", "--set", "run.start_hour=10.5"]


def run(cfg: str, seed: int, extra: list[str] | None = None) -> dict:
    cmd = [str(ZSIM), "population", "--config", cfg, "--set", f"run.seed={seed}", "--root", str(ROOT)]
    cmd += extra or []
    p = subprocess.run(cmd, capture_output=True, text=True, check=False)
    if p.returncode not in (0, 1):
        raise SystemExit(f"{cfg} seed {seed}: {p.stderr}")
    return json.loads(p.stdout)


def row(name: str, seed: int, when: str, d: dict) -> list[str]:
    c = d["cast"]
    w = c["where"]
    h = c["hospital"]
    v = c["vehicles"]
    s = c["supplies"]
    out = sum(w.get(k, 0) for k in ("work", "school", "extended_care", "childcare", "college", "road"))
    return [
        name, str(seed), when, str(w.get("home", 0)), str(out), str(w.get("road", 0)), str(w.get("handoff", 0)),
        f'{c["away_from_home_km"]["median"]:.1f}/{c["away_from_home_km"]["p90"]:.1f}',
        f'{c["asleep_share"]:.2f}', f'{c["households_apart_share"]:.2f}',
        f'{h["inpatients"]}/{h["emergency"]}/{"yes" if h["patient_zero"] is not None else "no"}',
        "/".join(f"{k}:{n}" for k, n in sorted(h["inpatient_floors"].items())),
        f'{h["visitors"]}', f'{v["count"]}', f'{v["per_household"]:.2f}', str(v["households_without"]),
        str(v["households_sharing_one"]), str(v["away_with_driver"]), str(v["rides"]),
        f'{s["homes_with_guns"]}', str(s["buildings_shared_by_households"]), str(c["marina_known"]),
        str(c["chronic"]), str(c["veterans"]),
        str(d["violations"] + d["schedule_violations"] + d["cast_violations"]),
        f'{d["run"]["cast_s"] * 1000:.0f}', f'{d["run"]["cast_check_s"] * 1000:.0f}',
        f'{d["run"]["total"]["wall_s"]:.2f}', f'{d["run"]["peak_rss_mib"]:.0f}',
    ]


HEAD = ["map", "seed", "start", "home", "out (work/school/care/college/road)", "road", "handoff", "away km med/p90",
        "asleep", "homes apart", "inpatients/ER/pz", "inpatient floors", "visitors", "vehicles", "per home",
        "no car", "one shared car", "cars away", "rides", "gun homes", "shared bldgs", "marina known", "chronic",
        "veterans", "violations", "cast ms", "check ms", "total s", "peak MiB"]


def family(cfg: str, seed: int) -> int:
    """A fixed household with children: the review sampler's two-guardian (else one-guardian) pick."""
    d = run(cfg, seed, ["--describe", "12", "--no-summary"])
    by_kind = {}
    for text in d["households"]:
        m = re.match(r"Household (\d+) \((\w+)", text)
        if m:
            by_kind.setdefault(m.group(2), int(m.group(1)))
    for k in ("two_guardians", "one_guardian", "blended", "multigenerational"):
        if k in by_kind:
            return by_kind[k]
    return next(iter(by_kind.values()))


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", type=Path, required=True)
    ap.add_argument("--holdout", action="store_true")
    a = ap.parse_args()
    a.out.mkdir(parents=True, exist_ok=True)
    seeds = HOLDOUT if a.holdout else REVIEW
    plan = [("small", "configs/small.yaml", [1]), ("east", "configs/navarro_east.yaml", [1]),
            ("navarro", "configs/navarro.yaml", seeds)]
    lines = ["| " + " | ".join(HEAD) + " |", "|" + "---|" * len(HEAD)]
    nav = []
    families = []
    for name, cfg, ss in plan:
        for seed in ss:
            d = run(cfg, seed)
            (a.out / f"{name}_s{seed}.json").write_text(json.dumps(d, indent=1, ensure_ascii=False), encoding="utf-8")
            lines.append("| " + " | ".join(row(name, seed, "Fri 20:00", d)) + " |")
            if name == "navarro":
                nav.append(d)
        seed = ss[0]
        hh = family(cfg, seed)
        d = run(cfg, seed, WEEKDAY + ["--households", str(hh)])
        (a.out / f"{name}_s{seed}_wed.json").write_text(json.dumps(d, indent=1, ensure_ascii=False), encoding="utf-8")
        lines.append("| " + " | ".join(row(name, seed, "Wed 10:30", d)) + " |")
        fri = run(cfg, seed, ["--households", str(hh), "--no-summary"])
        families.append((name, seed, hh, fri["named_households"], d["named_households"][2]))
    if nav:
        def agg(f, fmt="{:.3f}"):
            xs = [f(d) for d in nav]
            return f"{fmt.format(statistics.mean(xs))} [{fmt.format(min(xs))}, {fmt.format(max(xs))}]"
        c = lambda d: d["cast"]  # noqa: E731
        lines += ["", f"Navarro over seeds {seeds} at Friday 20:00: mean [min, max]", ""]
        for label, f in [
            ("at home", lambda d: c(d)["where"].get("home", 0)),
            ("at work", lambda d: c(d)["where"].get("work", 0)),
            ("away from home km, median", lambda d: c(d)["away_from_home_km"]["median"]),
            ("asleep share", lambda d: c(d)["asleep_share"]),
            ("inpatients", lambda d: c(d)["hospital"]["inpatients"]),
            ("emergency", lambda d: c(d)["hospital"]["emergency"]),
            ("visitors", lambda d: c(d)["hospital"]["visitors"]),
            ("vehicles per household", lambda d: c(d)["vehicles"]["per_household"]),
            ("households without a vehicle", lambda d: c(d)["vehicles"]["households_without"]),
            ("households sharing one vehicle", lambda d: c(d)["vehicles"]["households_sharing_one"]),
            ("homes with guns", lambda d: c(d)["supplies"]["homes_with_guns"]),
            ("guns carried", lambda d: c(d)["supplies"]["guns_carried"]),
            ("food days per person, median", lambda d: c(d)["supplies"]["food_days_per_person"]["median"]),
            ("chronic share of 60+", lambda d: c(d)["chronic_share_60_plus"]),
            ("veterans", lambda d: c(d)["veterans"]),
            ("marina known", lambda d: c(d)["marina_known"]),
            ("violations (roster+schedule+cast)",
             lambda d: d["violations"] + d["schedule_violations"] + d["cast_violations"]),
            ("cast ms", lambda d: d["run"]["cast_s"] * 1000),
            ("cast check ms", lambda d: d["run"]["cast_check_s"] * 1000),
            ("schedule ms (incl. nothing from the cast)", lambda d: d["run"]["schedule_s"] * 1000),
            ("total wall s", lambda d: d["run"]["total"]["wall_s"]),
            ("peak RSS MiB", lambda d: d["run"]["peak_rss_mib"]),
        ]:
            lines.append(f"- {label}: {agg(f)}")
        lines += ["", "Rare cases, Navarro review seeds (sum over runs):", ""]
        for label, f in [
            ("children with a neighbor or relative at the start (handoff)", lambda d: c(d)["where"].get("handoff", 0)),
            ("visitors refused (had work or care)", lambda d: c(d)["hospital"]["visitors_refused"]),
            ("drivers who got a ride (no household car left)", lambda d: c(d)["vehicles"]["rides"]),
            ("semis (trucker households)", lambda d: c(d)["vehicles"]["semis"]),
            ("patients who looked after a child before their stay",
             lambda d: c(d)["hospital"]["patients_who_were_carers"]),
            ("relief hires for required posts after the stays", lambda d: d["schedule"]["relief_hires"]),
            ("people on the road at the start", lambda d: c(d)["where"].get("road", 0)),
            ("runs without patient zero", lambda d: int(c(d)["hospital"]["patient_zero"] is None)),
        ]:
            lines.append(f"- {label}: {sum(f(d) for d in nav)}")
    lines += ["", "Sample families (fixed seed, household chosen by the review sampler):"]
    for name, seed, hh, fri, wed in families:
        lines += ["", f"### {name}, seed {seed}, household {hh}", "", "```"]
        lines += [x.rstrip() for x in fri] + ["", wed.rstrip(), "```"]
    (a.out / "summary.md").write_text("\n".join(lines) + "\n", encoding="utf-8")
    print("\n".join(lines))


if __name__ == "__main__":
    main()
