import gzip, json, sys, collections as C, statistics as S
for run in sys.argv[1:]:
    br = []; bites = []
    with gzip.open(f"{run}/events.jsonl.gz", "rt") as f:
        for line in f:
            if '"k":"breach"' in line:
                e = json.loads(line)
                if 20*288 <= e["t"] < 60*288: br.append(e)
            elif '"k":"bitten"' in line:
                e = json.loads(line)
                if 20*288 <= e["t"] < 60*288: bites.append(e)
    pr = [e["pressure"] for e in br]; ni = [e["n_inside"] for e in br]
    drawn = C.Counter(((e.get("drawn") or {}).get("sound") or "none") for e in br)
    # bites within 60 m and 3 h after a breach
    import bisect
    import numpy as np; W=np.load(f"{run}/world.npz"); bx,by=W["b_x"],W["b_y"]
    bt = sorted((e["t"], float(bx[e["bld"]]), float(by[e["bld"]])) for e in br)
    times = [b[0] for b in bt]
    after = 0
    for e in bites:
        i = bisect.bisect_left(times, e["t"] - 36)
        for t, x, y in bt[i:]:
            if t > e["t"]: break
            if (x - e["x"])**2 + (y - e["y"])**2 < 60**2: after += 1; break
    print(f"== {run}: {len(br)} breaches d20-60; pressure median {S.median(pr)} q90 {sorted(pr)[int(.9*len(pr))]}; inside median {S.median(ni)}; pressure<=n_inside {sum(p<=n for p,n in zip(pr,ni))}; bites {len(bites)}, within 3h/60m of a breach {after} ({100*after/len(bites):.0f}%)")
    print("   drawn", dict(drawn.most_common()))
