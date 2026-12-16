"""Late-game baseline (story task 11): survival with its denominators, and what happens to the living, by period.

Usage: baseline.py RUN [RUN...]   (each RUN a run directory; a sweep's seed_* directories work too)

Per period (full days elapsed): the living in the county at its start and end (the "day" event's
`living`, which counts residents still in the county, infected or not; the outside and the undead are
separate), survivor-days (the sum of each day's living), and per 1,000 survivor-days: deaths by
immediate cause, bites, escapes from the county, supply trips (errands) and how they ended, treatments,
power and building repairs, communities formed and lost. Utility uptime is the share of the period with
the town's water on. Variety is the number of event kinds seen and the share the three commonest take.

These are immediate causes, read from the log: a death on a food run is "killed by the undead", whatever
sent the person out. Correlation with conditions before it is not shown here (see late.py, fresh.py).
Missing fields are counted, not guessed: a run without "day" events has no denominators and is skipped."""
from __future__ import annotations

import collections as C
import glob
import gzip
import json
import os
import sys

PERIODS = [(0, 1), (1, 7), (7, 14), (14, 21), (21, 30), (30, 40), (40, 60), (60, 80), (80, 100)]
TPD = 288
SKIP = {"decide", "learn", "trust", "scavenged", "near_miss", "combat", "day"}


def read(run):
    day = {}
    ev = []                                  # (t, k, e) for the kinds we count
    kinds = C.Counter()
    missing = C.Counter()
    with gzip.open(f"{run}/events.jsonl.gz", "rt") as f:
        for line in f:
            k = line[line.index('"k":"') + 5:].split('"', 1)[0]
            t = int(line[5:line.index(",")])
            if k not in SKIP:
                kinds[(t // TPD, k)] += 1
            if k in ("day", "death", "bitten", "escaped", "errand", "errand_end", "treated", "power_restored", "restored",
                     "restore_failed", "enclave", "group_end", "group_formed", "refuge_fell", "water_out", "water_back",
                     "plant_off", "split"):
                e = json.loads(line)
                if k == "day":
                    day[e["day"]] = e
                    for fld in ("living", "zombies", "escaped"):
                        if fld not in e:
                            missing[f"day.{fld}"] += 1
                else:
                    ev.append((t, k, e))
    return day, ev, kinds, missing


def report(run):
    day, ev, kinds, missing = read(run)
    if not day:
        print(f"== {run}: no day events; skipped")
        return None
    last = max(day)
    pop = day[min(day)]["living"] + day[min(day)].get("dead", 0) + day[min(day)].get("escaped", 0)
    enc_g = {e["g"] for _, k, e in ev if k == "enclave"}
    print(f"\n== {run}: data to day {last}; {pop:,} residents at the start (living + dead + outside on day {min(day)})")
    hdr = ["days", "alive@start", "alive@end", "surv-days", "turned", "undead", "wound", "illness", "thirst", "hunger",
           "living", "other", "bites", "escape", "trips", "trip-lost", "treated", "power-fix", "mended", "mend-fail",
           "enclave+", "enclave-", "water-on", "kinds", "top3%"]
    # trip-lost: errands that ended with the person dead or bitten
    print("  ".join(f"{h:>9}" for h in hdr))
    water = sorted((t, k) for t, k, _ in ev if k in ("water_out", "water_back"))
    rows = []
    for a, b in PERIODS:
        if a >= last:
            break
        b1 = min(b, last)
        sd = sum(day[d]["living"] for d in range(max(a, min(day)), b1) if d in day)
        if not sd:
            continue
        per = lambda n: 1000 * n / sd       # noqa: E731
        sel = [(t, k, e) for t, k, e in ev if a * TPD <= t < b1 * TPD]
        cause = C.Counter()
        for _, k, e in sel:
            if k == "death":
                c = (e.get("cause") or "?")
                cause["turned" if c == "turned" else "undead" if "undead" in c else "wound" if "wound" in c or "infect" in c
                      else "illness" if "ill" in c else "thirst" if "thirst" in c or "dehydr" in c else "hunger" if "starv" in c or "hunger" in c
                      else "living" if "living" in c else "other"] += 1
        cnt = C.Counter(k for _, k, _ in sel)
        lost = sum(1 for _, k, e in sel if k == "errand_end" and e.get("outcome") in ("died", "bitten"))
        ended = {e["g"] for _, k, e in sel if k == "group_end" and e.get("g") in enc_g}
        # water on: walk the outages through the period
        on, t0, up = True, a * TPD, 0
        for t, k in water:
            if t < a * TPD:
                on = k == "water_back"
                continue
            if t >= b1 * TPD:
                break
            if on:
                up += t - t0
            on, t0 = k == "water_back", t
        if on:
            up += b1 * TPD - t0
        kk = C.Counter({k: n for (d, k), n in kinds.items() if a <= d < b1})
        tot = sum(kk.values()) or 1
        row = [f"{a}-{b1}", day.get(max(a, min(day)), {}).get("living", 0), day.get(b1, day[last])["living"], sd,
               *(f"{per(cause[c]):.2f}" for c in ("turned", "undead", "wound", "illness", "thirst", "hunger", "living", "other")),
               f"{per(cnt['bitten']):.2f}", f"{per(cnt['escaped']):.2f}", f"{per(cnt['errand']):.1f}", f"{per(lost):.2f}",
               f"{per(cnt['treated']):.2f}", cnt["power_restored"], cnt["restored"], cnt["restore_failed"],
               cnt["enclave"], len(ended), f"{100 * up / ((b1 - a) * TPD):.0f}%", len(kk),
               f"{100 * sum(n for _, n in kk.most_common(3)) / tot:.0f}"]
        rows.append(row)
        print("  ".join(f"{str(x):>9}" for x in row))
    if missing:
        print("  missing fields:", dict(missing))
    return rows


if __name__ == "__main__":
    runs = []
    for r in sys.argv[1:]:
        runs += sorted(glob.glob(f"{r}/seed_*")) if glob.glob(f"{r}/seed_*") else [r]
    for r in runs:
        if os.path.exists(f"{r}/events.jsonl.gz"):
            report(r)
