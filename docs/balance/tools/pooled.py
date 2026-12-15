"""Pooled % of the living dying per day across seeds (outbreaks that fizzled left out). Usage: pooled.py SWEEPDIR..."""
import gzip, json, sys, glob, os
EDGES = [1, 2, 5, 10, 20, 30, 40, 50, 60]
def days(run):
    L = {}; Z = {}; E = {}
    with gzip.open(f"{run}/events.jsonl.gz", "rt") as f:
        for line in f:
            if '"k":"day"' in line:
                e = json.loads(line); L[e["day"]] = e["living"]; Z[e["day"]] = e["zombies"]; E[e["day"]] = e.get("escaped_healthy", 0)
    return L, Z, E
print(f"{'sweep':<16}" + "".join(f"{f'd{a}-{b}':>8}" for a, b in zip(EDGES, EDGES[1:])) + f"{'alive60':>9}{'undead60':>9}{'out60':>7}  seeds")
base_keep = None
for sw in sys.argv[1:]:
    runs = [r for r in sorted(glob.glob(f"{sw}/seed_*")) if os.path.exists(f"{r}/summary.json")]
    data = {os.path.basename(r): days(r) for r in runs}
    if base_keep is None:
        base_keep = {k for k, d in data.items() if d[1].get(30, 0) > 50}
    keep = [d for k, d in data.items() if k in base_keep]
    row = []
    for a, b in zip(EDGES, EDGES[1:]):
        la = sum(d[0].get(a, 0) for d in keep); lb = sum(d[0].get(b, 0) for d in keep)
        row.append(f"{100*(1-(lb/la)**(1/(b-a))):8.2f}" if la and lb else f"{'-':>8}")
    al = sum(d[0].get(60, 0) for d in keep); un = sum(d[1].get(60, 0) for d in keep); ou = sum(d[2].get(60, 0) for d in keep)
    print(f"{os.path.basename(sw):<16}" + "".join(row) + f"{al:9,}{un:9,}{ou:7,}  {len(keep)}/{len(data)}")
