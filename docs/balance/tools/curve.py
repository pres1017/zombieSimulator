"""Per-period % of the living dying per day, plus mid-period death context. Usage: curve.py RUN [RUN...]"""
import gzip, json, sys, collections as C
EDGES = [0, 2, 5, 10, 20, 30, 40, 50, 60, 70, 80, 90, 100]
for run in sys.argv[1:]:
    L = {}; Zd = {}; deaths = C.Counter(); br = C.Counter(); brd = C.Counter(); bites = C.Counter()
    with gzip.open(f"{run}/events.jsonl.gz", "rt") as f:
        for line in f:
            if '"k":"day"' in line:
                e = json.loads(line); L[e["day"]] = e["living"]; Zd[e["day"]] = e["zombies"]
            elif '"k":"death"' in line:
                e = json.loads(line); d = e["t"] // 288; deaths[(d // 10 * 10, e.get("cause"))] += 1
            elif '"k":"breach"' in line:
                e = json.loads(line); d = e["t"] // 288 // 10 * 10; br[d] += 1
                brd[(d, (e.get("drawn") or {}).get("sound") or "none")] += 1
            elif '"k":"bitten"' in line:
                bites[int(line.split('"t":')[1].split(",")[0]) // 288 // 10 * 10] += 1

    days = sorted(L)
    print(f"== {run}  last day {days[-1]}  living {L[days[-1]]:,}  undead {Zd[days[-1]]:,}")
    row = []
    for a, b in zip(EDGES, EDGES[1:]):
        a1 = max(a, 1)
        if a1 in L and b in L or (a1 in L and b == EDGES[-1] and days[-1] > a1):
            bb = b if b in L else days[-1]
            if bb > a1 and L[a1]:
                row.append(f"d{a1}-{bb}: {100*(1-(L[bb]/L[a1])**(1/(bb-a1))):.2f}")
    print("  % dying/day  " + "  ".join(row))
    print("  alive/undead by 10 days: " + "  ".join(f"d{d}:{L[d]:,}/{Zd[d]:,}" for d in days if d % 10 == 0 or d == days[-1]))
    for d in sorted({k[0] for k in deaths}):
        cs = {c: n for (dd, c), n in deaths.items() if dd == d}
        draws = {s: n for (dd, s), n in brd.items() if dd == d}
        print(f"  days {d}-{d+9}: deaths {cs}  bites {bites[d]}  breaches {br[d]} drawn {draws}")
