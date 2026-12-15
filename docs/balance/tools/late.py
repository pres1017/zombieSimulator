import gzip, json, sys, collections as C, numpy as np
from scipy.spatial import cKDTree
for run in sys.argv[1:]:
    W = np.load(f"{run}/world.npz"); T = cKDTree(np.c_[W["b_x"], W["b_y"]])
    last = {}; L = {}; c = C.Counter(); errand = {}
    with gzip.open(f"{run}/events.jsonl.gz", "rt") as f:
        for line in f:
            if '"k":"decide"' in line:
                e = json.loads(line); last[e["a"]] = e["pick"]
            elif '"k":"errand"' in line:
                e = json.loads(line); errand[e["a"]] = e["t"]
            elif '"k":"errand_end"' in line:
                e = json.loads(line); errand.pop(e["a"], None)
            elif '"k":"day"' in line:
                e = json.loads(line); L[e["day"]] = e["living"]
            elif '"k":"bitten"' in line:
                e = json.loads(line); d = e["t"] // 288
                if 10 <= d < 60:
                    per = d // 10 * 10
                    dist, _ = T.query([e["x"], e["y"]])
                    where = "at bldg" if dist < 8 else "outside"
                    role = "errand" if e["a"] in errand else last.get(e["a"], "dependent")
                    role = role if role in ("dependent", "errand", "follow_leader", "flee", "stay", "hide", "scavenge") else "other"
                    c[(per, where, role)] += 1
    print(f"== {run}: bites per 1,000 living per day")
    keys = sorted({(w, r) for _, w, r in c})
    print("   " + "".join(f"{p:>8}" for p in (10, 20, 30, 40, 50)))
    for k in keys:
        row = []
        for p in (10, 20, 30, 40, 50):
            liv = np.mean([L.get(d, np.nan) for d in range(p, p + 10)])
            row.append(f"{1000*c[(p,)+k]/10/liv:8.2f}")
        print("   " + "".join(row) + f"  {k}")
