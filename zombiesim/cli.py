"""Command line: run, sweep, mine, report, map."""
from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path


def _cfg(args):
    from .config import load_config
    over = list(args.set or [])
    if getattr(args, "seed", None) is not None:
        over.append(f"run.seed={args.seed}")
    if getattr(args, "days", None) is not None:
        over.append(f"run.days={args.days}")
    return load_config(args.config, over)


def cmd_run(args) -> None:
    from .sim import Sim
    cfg = _cfg(args)
    out = Path(args.out or Path(cfg.run.out_dir) / f"seed_{cfg.run.seed:04d}")
    sim = Sim(cfg, out_dir=out)
    s = sim.run(checkpoint_days=args.checkpoint_every or 0)
    from .miner import census_text
    print(f"\nDone in {s['elapsed_s']}s. {census_text(s)} Log in {out}")
    if not args.no_mine:
        from .miner import mine_run, print_report
        print_report(mine_run(out, top=args.top))


def _sweep_one(job):
    try:
        return _sweep_run(job)
    except Exception:                       # one broken seed shouldn't sink the sweep
        import traceback
        return {"seed": job[0], "error": traceback.format_exc()}


def _sweep_run(job):
    seed, cfg_path, overrides, out_root, days, mine, stop = job
    from .config import load_config
    from .sim import Sim
    over = list(overrides) + [f"run.seed={seed}", "run.snapshot_every_ticks=0", "run.progress_every_ticks=0",
                                       "run.live_every_ticks=0"]
    if days:
        over.append(f"run.days={days}")
    if stop:
        over.append("run.stop_when_decided=true")
    cfg = load_config(cfg_path, over)
    out = Path(out_root) / f"seed_{seed:04d}"
    sim = Sim(cfg, out_dir=out, verbose=False)
    s = sim.run()
    r = {"seed": seed, "population": s["population"], "living": s["living"], "zombies": s["zombies"],
         "escaped": s["escaped"], "outcome": s["outcome"], "outcome_day": s["outcome_day"],
         "day": round(s["ticks"] / s["ticks_per_day"], 1), "elapsed": s["elapsed_s"], "strain": s.get("strain")}
    for key in ("dead", "infected", "escaped_healthy", "escaped_infected", "turned_outside", "returned", "outside_incidents"):
        r[key] = s[key]
    c = s.get("counters") or {}
    r["destroyed"], r["rotted"] = int(c.get("zombies_destroyed", 0)), int(c.get("rotted", 0))
    r["risen"] = r["zombies"] + r["destroyed"] + r["rotted"]
    if mine:
        from .miner import mine_run
        m = mine_run(out, top=10)
        r["interest"] = round(sum(x["score"] for x in m["top"]), 1)
        r["best"] = [(x["name"], round(x["score"], 1)) for x in m["top"][:3]]
    return r


def sweep_stats(results: list) -> dict:
    """The spread of outcomes: survival as a share of the population, on a log scale for the mean and spread."""
    import math
    import numpy as np
    frac = np.array([r["living"] / max(1, r["population"]) for r in results], float)
    lg = np.log10(np.maximum(frac, 1e-4))
    pct = lambda q: float(np.percentile(frac, q))
    n = len(results)
    return {"runs": n, "median_pct": round(100 * float(np.median(frac)), 2),
            "p5_pct": round(100 * pct(5), 2), "p25_pct": round(100 * pct(25), 2),
            "p75_pct": round(100 * pct(75), 2), "p95_pct": round(100 * pct(95), 2),
            "log10_mean": round(float(lg.mean()), 3), "log10_sd": round(float(lg.std()), 3),
            "geo_mean_pct": round(100 * 10 ** float(lg.mean()), 2),
            "wiped_out": sum(r["outcome"] == "wiped_out" for r in results),
            "zombies_gone": sum(r["outcome"] == "zombies_gone" for r in results),
            "escaped_median": float(np.median([r["escaped"] for r in results])), **undead_stats(results)}


def undead_stats(results: list, min_share: float = 0.05) -> dict:
    """Of the undead that ever rose, the share still standing at the end (not put down, not rotted away):
    mean and sd across runs, on a plain scale. Runs where the outbreak was stamped out early (fewer than
    min_share of the population ever rose) are left out and counted apart."""
    import numpy as np
    ok = [r for r in results if r.get("risen", 0) >= max(1.0, min_share * r.get("population", 0))]
    if not ok:
        return {"undead_runs": 0, "undead_fizzled": len(results)}
    sh = np.array([r["zombies"] / r["risen"] for r in ok], float)
    return {"undead_runs": len(ok), "undead_fizzled": len(results) - len(ok),
            "undead_standing_mean_pct": round(100 * float(sh.mean()), 1),
            "undead_standing_sd_pct": round(100 * float(sh.std(ddof=1)) if len(ok) > 1 else 0.0, 1),
            "undead_standing_p10_pct": round(100 * float(np.percentile(sh, 10)), 1),
            "undead_standing_p90_pct": round(100 * float(np.percentile(sh, 90)), 1)}


def cmd_sweep(args) -> None:
    from concurrent.futures import ProcessPoolExecutor
    seeds = list(range(args.start, args.start + args.seeds))
    out_root = Path(args.out or "sweeps")
    out_root.mkdir(parents=True, exist_ok=True)
    jobs = [(s, args.config, args.set or [], str(out_root), args.days, args.mine, not args.full) for s in seeds]
    results, failed = [], []
    with ProcessPoolExecutor(max_workers=args.workers) as ex:
        for r in ex.map(_sweep_one, jobs):
            if "error" in r:
                failed.append(r)
                print(f"seed {r['seed']:>4}: FAILED\n{r['error']}", flush=True)
                continue
            results.append(r)
            end = f"{r['outcome']} day {r['outcome_day']}" if r["outcome"] != "ongoing" else f"day {r['day']}"
            st = r.get("strain") or {}
            strain = f"  virulence {st['virulence']:+.2f}" if "virulence" in st else ""
            und = f" ({100 * r['zombies'] / r['risen']:4.1f}% of {r['risen']:,} risen)" if r.get("risen") else ""
            line = (f"seed {r['seed']:>4}: uninfected {r['living']:>6,} ({100 * r['living'] / max(1, r['population']):5.2f}%)  "
                    f"infected {r['infected']}  undead {r['zombies']:>6,}{und}  healthy outside {r['escaped_healthy']:>5,}  "
                    f"infected outside {r['escaped_infected']}  turned outside {r['turned_outside']}  {end}{strain}  [{r['elapsed']}s]")
            if args.mine:
                line += f"  interest {r['interest']}"
            print(line, flush=True)
    stats = sweep_stats(results)
    (out_root / "sweep.json").write_text(json.dumps({"stats": stats, "runs": results, "failed": failed}, indent=1),
                                         encoding="utf-8")
    if failed:
        print(f"\n{len(failed)} seeds failed: {', '.join(str(r['seed']) for r in failed)}")
    print(f"\n{stats['runs']} runs. Uninfected in the county at the end, share of the population:")
    print(f"  median {stats['median_pct']}%   middle half {stats['p25_pct']}-{stats['p75_pct']}%   "
          f"5th-95th {stats['p5_pct']}-{stats['p95_pct']}%")
    print(f"  log10 mean {stats['log10_mean']} (geometric mean {stats['geo_mean_pct']}%), sd {stats['log10_sd']}")
    print(f"  humans wiped out: {stats['wiped_out']}   zombies gone: {stats['zombies_gone']}   "
          f"median outside (all fates): {stats['escaped_median']:.0f}")
    if stats.get("undead_runs"):
        print(f"  the undead still standing, share of all that rose: mean {stats['undead_standing_mean_pct']}%, "
              f"sd {stats['undead_standing_sd_pct']}%, 10th-90th {stats['undead_standing_p10_pct']}-"
              f"{stats['undead_standing_p90_pct']}%"
              + (f"  ({stats['undead_fizzled']} runs where the outbreak was stamped out early left out)" if stats["undead_fizzled"] else ""))
    if args.mine:
        best = max(results, key=lambda r: r["interest"])
        print(f"\nMost interesting: seed {best['seed']}  (python -m zombiesim run --seed {best['seed']})")


def cmd_mine(args) -> None:
    from .miner import mine_run, print_report, print_life
    if args.person is not None:
        print_life(Path(args.run), args.person)
        return
    print_report(mine_run(Path(args.run), top=args.top))


def cmd_resume(args) -> None:
    from .checkpoint import resume
    out = Path(args.out)
    sim = resume(args.checkpoint, out, overrides=args.set or [], do=args.do or [], days=args.days)
    s = sim.run(checkpoint_days=args.checkpoint_every or 0)
    from .miner import census_text
    print(f"\nDone in {s['elapsed_s']}s. {census_text(s)} Log in {out}")
    if not args.no_mine:
        from .miner import mine_run, print_report
        print_report(mine_run(out, top=args.top))


def cmd_direct(args) -> None:
    from .director import direct
    for f in direct(Path(args.run), person=args.person, cast_size=args.cast, stories=args.stories, out_dir=args.out):
        print(f"Wrote {f}")


def cmd_map(args) -> None:
    from .render import render_map
    out = render_map(Path(args.run), day=args.day, out=args.out)
    print(f"wrote {out}")


def cmd_build_map(args) -> None:
    from .osm_build import build
    out = build(args.county, args.state, Path(args.out), population=args.population, seat_name=args.seat,
                terrain=not args.no_terrain)
    print(f"\nMap ready: {out}  (report: {out / 'build_report.md'})")
    print(f"Run it with a config that has  county: {{source: map, map: {out.as_posix()}}}")


def cmd_crop_map(args) -> None:
    from .crop import crop
    box = [float(v) for v in args.box.split(",")]
    info = crop(args.map, box, Path(args.out), name=args.name, seat=args.seat)
    print(f"\nMap ready: {args.out}. Run it with  -s county.map={Path(args.out).as_posix()} "
          f"-s county.population={info['population']} -s county.seat=\"{info['seat']}\"")


def cmd_view(args) -> None:
    from .viewer.server import serve
    serve(args.run, port=args.port, host=args.host, rebuild=args.rebuild)


def main(argv=None) -> None:
    p = argparse.ArgumentParser(prog="zombiesim", description=__doc__)
    sub = p.add_subparsers(dest="cmd", required=True)

    def common(sp):
        sp.add_argument("--config", "-c", default=None, help="YAML merged over the defaults")
        sp.add_argument("--set", "-s", action="append", help="override, e.g. -s zombies.shamble_mps=0.5")

    r = sub.add_parser("run", help="run one simulation")
    common(r)
    r.add_argument("--seed", type=int)
    r.add_argument("--days", type=int)
    r.add_argument("--out", "-o")
    r.add_argument("--top", type=int, default=8)
    r.add_argument("--no-mine", action="store_true")
    r.add_argument("--checkpoint-every", type=int, default=0, help="save a checkpoint every N days (see resume)")
    r.set_defaults(fn=cmd_run)

    s = sub.add_parser("sweep", help="run many seeds and report the spread of outcomes")
    common(s)
    s.add_argument("--seeds", type=int, default=20)
    s.add_argument("--start", type=int, default=1)
    s.add_argument("--days", type=int)
    s.add_argument("--workers", type=int, default=4)
    s.add_argument("--out", "-o")
    s.add_argument("--mine", action="store_true", help="also mine each run and rank seeds by story interest")
    s.add_argument("--full", action="store_true", help="run every seed to the last day, even once one side is gone")
    s.set_defaults(fn=cmd_sweep)

    m = sub.add_parser("mine", help="find the interesting lives in a run")
    m.add_argument("run")
    m.add_argument("--top", type=int, default=10)
    m.add_argument("--person", type=int, help="print one person's full story")
    m.set_defaults(fn=cmd_mine)

    rs = sub.add_parser("resume", help="branch a run from a checkpoint, with one change (see checkpoint.py)")
    rs.add_argument("checkpoint")
    rs.add_argument("--out", "-o", required=True, help="new run folder")
    rs.add_argument("--set", "-s", action="append", help="config override, e.g. -s zombies.shamble_mps=0.5")
    rs.add_argument("--do", action="append", help="a one-off change: kill:ID, cure:ID, arm:ID, move:ID:BLD, supply:BLD, gunshot:BLD, nocordon")
    rs.add_argument("--days", type=int, help="run to this day (default: the parent's length)")
    rs.add_argument("--checkpoint-every", type=int, default=0)
    rs.add_argument("--top", type=int, default=10)
    rs.add_argument("--no-mine", action="store_true")
    rs.set_defaults(fn=cmd_resume)

    dr = sub.add_parser("direct", help="pick a cast whose stories are tied together and tell it in chapters")
    dr.add_argument("run")
    dr.add_argument("--person", type=int, help="the lead (default: the miner's top lives)")
    dr.add_argument("--cast", type=int, default=8, help="how many people in the cast")
    dr.add_argument("--stories", type=int, default=1, help="how many stories, each with a different cast")
    dr.add_argument("--out", "-o", help="folder for story_<id>.md/.json (default: the run folder)")
    dr.set_defaults(fn=cmd_direct)

    mp = sub.add_parser("map", help="render a PNG map of a run (needs matplotlib)")
    mp.add_argument("run")
    mp.add_argument("--day", type=float, default=None)
    mp.add_argument("--out", "-o")
    mp.set_defaults(fn=cmd_map)

    bm = sub.add_parser("build-map", help="build a real county from OpenStreetMap, once (runs then load it)")
    bm.add_argument("--county", default="Navarro County")
    bm.add_argument("--state", default="Texas")
    bm.add_argument("--seat", default="Corsicana", help="county seat (place name)")
    bm.add_argument("--population", type=int, default=57200, help="people to find homes for")
    bm.add_argument("--out", default="maps/navarro")
    bm.add_argument("--no-terrain", action="store_true", help="skip the elevation grid (it needs a download)")
    bm.set_defaults(fn=cmd_build_map)

    cm = sub.add_parser("crop-map", help="cut a smaller test county out of a built map")
    cm.add_argument("--map", default="maps/navarro")
    cm.add_argument("--box", required=True, help="x0,y0,x1,y1 in metres, in the map's coordinates")
    cm.add_argument("--name", default=None)
    cm.add_argument("--seat", default=None, help="the main town (default: the biggest in the box)")
    cm.add_argument("--out", required=True)
    cm.set_defaults(fn=cmd_crop_map)

    v = sub.add_parser("view", help="open the map viewer for a run (local web page)")
    v.add_argument("run")
    v.add_argument("--port", type=int, default=8765)
    v.add_argument("--host", default="127.0.0.1")
    v.add_argument("--rebuild", action="store_true", help="re-index the event log")
    v.set_defaults(fn=cmd_view)

    args = p.parse_args(argv)
    args.fn(args)


if __name__ == "__main__":
    main(sys.argv[1:])
