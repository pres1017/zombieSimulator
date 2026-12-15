import gzip, json, sys, collections as C
for run in sys.argv[1:]:
    tz = {}; tb = {}; rows = C.Counter(); tot = 0; conceal=set(); iso=set()
    with gzip.open(f"{run}/events.jsonl.gz", "rt") as f:
        for line in f:
            if '"k":"turned"' in line:
                e = json.loads(line); tz[e["z"]] = e["t"]; tb[e["z"]] = (e.get("bld"), e["a"])
            elif '"k":"conceal"' in line:
                conceal.add(json.loads(line)["a"])
            elif '"k":"isolate"' in line:
                iso.add(json.loads(line)["a"])
            elif '"k":"bitten"' in line:
                e = json.loads(line)
                if 20*288 <= e["t"] < 60*288:
                    tot += 1; z = e.get("z")
                    if z in tz:
                        age_h = (e["t"] - tz[z]) / 12
                        who = tb[z][1]
                        tag = "concealed" if who in conceal else "isolated" if who in iso else "neither"
                        rows[("<6h" if age_h < 6 else "<24h" if age_h < 24 else "older", tag if age_h < 24 else "")] += 1
                    else: rows[("never human/unknown", "")] += 1
    print(f"== {run}: {tot} bites d20-60 by how long ago the biter turned (and whether the turned person had concealed / isolated)")
    for k, v in rows.most_common(): print(f"   {v:5d} {100*v/tot:4.1f}%  {k}")
