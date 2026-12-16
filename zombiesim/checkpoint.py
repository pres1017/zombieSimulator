"""Checkpoints: save a run mid-way, then branch it with one change.

    python -m zombiesim run -c configs/navarro.yaml --checkpoint-every 5 -o runs/a
    python -m zombiesim resume runs/a/checkpoints/day_020.pkl.gz -o runs/a_fire \\
        --do "gunshot:4512" --set zombies.shamble_mps=0.5 --days 60

A checkpoint is the whole simulation, pickled at midnight (the boundary of a
day's frame file). Resuming copies the parent run's world, people, frames and
events up to that midnight into the new folder, applies the change, logs a
`branch` event saying what changed, and runs on. The two folders then hold
the same story up to the branch and a different one after, which the miner,
the director and the viewer read like any other run.

Config overrides (--set) change anything the simulation reads while running
(speeds, chances, thresholds); values read only at setup (the map, the
population) stay as they were. One-off changes (--do), any number of them:
    kill:<person>          that person dies where they stand
    cure:<person>          that person's bite never turns them
    arm:<person>           a rifle and 60 rounds
    move:<person>:<bld>    that person is inside that building now
    supply:<bld>           30 days of food and water for 10 at that building
    gunshot:<bld>          a shot is fired at that building (the dead hear it)
    nocordon               the county line is open
"""
from __future__ import annotations

import gzip
import json
import pickle
import shutil
import time
from pathlib import Path

from .constants import D_KILLED, M_INSIDE
from .events import EventLog, Snapshots, frame_files


def save(sim, path) -> Path:
    path = Path(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    sim.snap.flush()
    sim.log.flush()
    log, snap, vis = sim.log, sim.snap, sim._vis
    sim.log = sim.snap = sim._vis = None
    try:
        meta = {"parent": str(sim.out_dir) if sim.out_dir else None, "tick": int(sim.tick), "day": int(sim.day),
                "counts": dict(log.counts), "n": log.n}
        with gzip.open(path, "wb", compresslevel=3) as f:
            pickle.dump((meta, sim), f, protocol=pickle.HIGHEST_PROTOCOL)
    finally:
        sim.log, sim.snap, sim._vis = log, snap, vis
    if sim.verbose:
        print(f"  checkpoint: {path}")
    return path


def load(path):
    with gzip.open(path, "rb") as f:
        meta, sim = pickle.load(f)
    # state added since the checkpoint was written
    if not hasattr(sim, "evacuation"):
        sim._pidx = None
        from .evacuation import Evacuation
        from .constants import M_ESCAPED
        sim.evacuation = Evacuation(sim)
        for p, mode in enumerate(sim.H.mode):
            if mode == M_ESCAPED and sim.H.infected[p]:
                sim.evacuation.leave(p, "the county line", (p,))
    if not hasattr(sim.actions, "window_tick"):
        import numpy as np
        sim.actions.window_tick = np.full(sim.H.n, -10**6, np.int32)
        sim.actions._win_count = {}
    if not hasattr(sim.actions, "walked_out"):
        sim.actions.walked_out = set()
    if not hasattr(sim, "stealth"):
        from .stealth import Stealth
        sim.stealth = Stealth(sim)
        sim.stealth.on = False                     # a run that began without it goes on without it
    if not hasattr(sim, "news"):
        from .news import News
        sim.news = News(sim)
        sim.news.on = False
    if not hasattr(sim, "scout"):
        from .scout import Scout
        sim.scout = Scout(sim)
    if not hasattr(sim, "ended"):
        sim.ended = None
    if not hasattr(sim, "_taken_in"):
        sim._taken_in = set()
    if not hasattr(sim, "recovery"):
        from .recovery import Recovery
        sim.recovery = Recovery(sim)
    if not hasattr(sim, "supplies"):
        from .supplies import Supplies
        sim.supplies = Supplies(sim)
    if not hasattr(sim, "scarcity"):
        from .scarcity import Scarcity
        sim.scarcity = Scarcity(sim)
    if not hasattr(sim, "rule"):
        from .rule import Rule
        sim.rule = Rule(sim)
    if not hasattr(sim, "walls"):
        from .walls import Walls
        sim.walls = Walls(sim.world)
    if not hasattr(sim.Z, "fed_t"):
        import numpy as np
        sim.Z.fed_t = np.full(sim.Z.cap, sim.tick, np.int32)
        sim.Z.restless = np.ones(sim.Z.cap, np.float32)
        sim.Z._restless = np.ones(sim.Z.cap, np.float32)
    if not hasattr(sim.Z, "_legs_u"):
        import numpy as np
        sim.Z._legs_u = np.random.default_rng([int(sim.seed), 45]).random(sim.Z.cap).astype(np.float32)
        sim.Z.now, sim.Z.fresh_cfg = sim.tick, (0.0, 1.0)
    if not hasattr(sim.Z, "body"):
        import numpy as np
        sim.Z.body = np.ones(sim.Z.cap, np.float32)
        sim.Z.stride = np.ones(sim.Z.cap, np.float32)
    if not hasattr(sim.specials, "_u"):
        import numpy as np
        sim.specials._u = np.random.default_rng([int(sim.seed), 56])
    if not hasattr(sim.specials, "_brute_norm"):
        import numpy as np
        sim.specials._brute_norm = max(1e-6, float(np.mean(sim.specials._brute_w(np.arange(sim.H.n)))))
    if not hasattr(sim.H, "part"):
        import numpy as np
        H = sim.H
        n = H.n
        H.part = np.zeros((n, 6), np.float32)
        H.pstage = np.zeros((n, 6), np.int8)
        H.pclock = np.zeros((n, 6), np.float32)
        H.scratched_tick = np.full(n, -1, np.int32)
        H.melee_w = np.ones(n, np.int8)
        H.gear = np.zeros(n, np.int8)
        H.pstage[H.injury > 0, 1] = 1
        H.part[:, 1] = np.minimum(1.0, H.injury / 7.0)
        H.pstage[H.wound_inf, 1] = 2
    if not hasattr(sim.Z, "dmg"):
        import numpy as np
        sim.Z.dmg = np.zeros((sim.Z.cap, 6), np.float32)
        sim.Z.gear = np.zeros(sim.Z.cap, np.int8)
    if not hasattr(sim, "arms"):
        from .body import Arms, Wounds
        sim.arms = Arms(sim.cfg)
        sim.wounds = Wounds(sim)
    if not hasattr(sim, "_shun"):
        sim._shun = {}
    if not hasattr(sim, "know"):
        from .know import Know
        sim.know = Know(sim)
    if not hasattr(sim.know, "shrugged"):
        sim.know.shrugged, sim.know.fever, sim.know.carer = {}, set(), {}
    if not hasattr(sim, "interiors"):
        from .rooms import Interiors
        sim.interiors = Interiors(sim)
    if not hasattr(sim, "refuge"):
        from .refuge import Refuge
        sim.refuge = Refuge(sim)
    if not hasattr(sim.know, "fight_only"):
        import numpy as np
        sim.know.fight_only = np.zeros(sim.H.n, bool)
    if not hasattr(sim.ai, "plan_a"):
        import numpy as np
        n = sim.H.n
        sim.ai.plan_a = np.full(n, -1, np.int8)
        sim.ai.plan_t = np.full(n, -1, np.int32)
        sim.ai.plan_tick = np.full(n, -10**6, np.int32)
        sim.ai.paused = np.zeros(n, bool)
        sim.ai.left_b = np.full(n, -1, np.int32)
        sim.ai.prev_a = np.full(n, -1, np.int8)
        sim.ai.prev_t = np.full(n, -1, np.int32)
        sim.ai.prev_tick = np.full(n, -10**6, np.int32)
        sim.ai.left_t = np.full(n, -10**6, np.int32)
        sim.ai.scare_x = np.zeros(n, np.float32)
        sim.ai.scare_y = np.zeros(n, np.float32)
        sim.ai.scare_t = np.full(n, -10**6, np.int32)
        sim.ai.scare_n = np.zeros(n, np.int8)
        sim.ai.ran_x = np.zeros(n, np.float32)
        sim.ai.ran_y = np.zeros(n, np.float32)
    if not hasattr(sim, "bite_seen"):
        import numpy as np
        sim.bite_seen = np.zeros(sim.H.n, bool)
    if not hasattr(sim.ai, "close_since"):
        import numpy as np
        sim.ai.close_since = np.full(sim.H.n, -1, np.int32)
    if not hasattr(sim, "b_shelter_q"):
        import numpy as np
        sim.shelter_on = False
        sim.b_shelter_q = np.ones(sim.world.n_b, np.float32)
    if not hasattr(sim, "_door_logged"):
        sim._door_logged = {}
    if not hasattr(sim, "mood"):
        from .mood import Mood
        sim.mood = Mood(sim)
    # the route cache's size: the run's setting (a run from before the setting kept 2,500 trees)
    sim.router.set_capacity(sim.cfg.run.get("routing_cache_trees", getattr(sim.router, "max_cache", 2500)))
    return meta, sim


def _copy_parent(parent: Path, out: Path, tick: int, day: int) -> None:
    out.mkdir(parents=True, exist_ok=True)
    for name in ("world.json", "world.npz", "people.jsonl.gz"):
        if (parent / name).exists():
            shutil.copy2(parent / name, out / name)
    fr = parent / "frames"
    if fr.exists():
        (out / "frames").mkdir(exist_ok=True)
        for d, files in frame_files(fr).items():
            if d < day:
                for f in files:
                    shutil.copy2(f, out / "frames" / f.name)
    src = parent / "events.jsonl.gz"
    if src.exists():
        with gzip.open(src, "rt", encoding="utf-8") as fi, gzip.open(out / "events.jsonl.gz", "wt", encoding="utf-8", compresslevel=5) as fo:
            for line in fi:
                t = int(line[5:line.index(",", 5)]) if line.startswith('{"t":') else json.loads(line)["t"]
                if t >= tick:
                    break
                fo.write(line)


def intervene(sim, spec: str) -> str:
    """Apply one change; returns what it did, in words, for the `branch` event."""
    H = sim.H
    wb = sim.world.b
    parts = spec.split(":")
    what = parts[0]
    if what == "kill":
        p = int(parts[1])
        sim.kill(p, D_KILLED)
        return f"{H.name(p)} dies"
    if what == "cure":
        p = int(parts[1])
        H.infected[p] = False
        H.turn_tick[p] = 2 ** 30
        H.knows_bitten[p] = False
        return f"{H.name(p)}'s bite never turns"
    if what == "arm":
        p = int(parts[1])
        H.gun[p] = 2
        H.ammo[p] += 60
        H.firearm[p] = max(float(H.firearm[p]), 5.0)
        return f"{H.name(p)} has a rifle"
    if what == "move":
        p, b = int(parts[1]), int(parts[2])
        if H.mode[p] == M_INSIDE and H.b[p] >= 0:
            sim.b_occ[H.b[p]] -= 1
        H.moving[p] = False
        sim.move_inside(p, b, 0)
        return f"{H.name(p)} is at {sim.world.building_label(b)}"
    if what == "supply":
        b = int(parts[1])
        wb["food"][b] += 300
        wb["water"][b] += 300
        return f"supplies at {sim.world.building_label(b)}"
    if what == "gunshot":
        b = int(parts[1])
        sim.gunshot(float(wb["x"][b]), float(wb["y"][b]), b)
        return f"a gunshot at {sim.world.building_label(b)}"
    if what == "nocordon":
        sim.traffic.cordon = False
        return "the county line is open"
    raise ValueError(f"unknown change: {spec}")


def attach(sim, out_dir, meta: dict | None = None, append: bool = False, verbose: bool | None = None):
    """Give a loaded sim somewhere to write: a fresh event log and frame writer in out_dir.
    The log's counters carry on from the checkpoint (meta), so a run saved and loaded any number
    of times numbers its events as if it had never stopped. Returns the sim."""
    out = Path(out_dir) if out_dir is not None else None
    if verbose is not None:
        sim.verbose = verbose
    sim.out_dir = out
    sim.log = EventLog(out, lambda: sim.tick, append=append)
    if meta is not None:
        sim.log.counts = dict(meta["counts"])
        sim.log.n = meta["n"]
    sim.live_every = int(sim.cfg.run.get("live_every_ticks", 12)) if out is not None else 0
    sim.snap = Snapshots(out, int(sim.cfg.run.snapshot_every_ticks), sim.live_every)
    sim._t_start = time.time()
    sim._vis = None
    return sim


def resume(path, out_dir, overrides=(), do=(), days: int | None = None, verbose: bool = True):
    """Load a checkpoint into a new run folder, apply the changes, and return the sim (call .run())."""
    from .config import set_override
    meta, sim = load(path)
    parent = Path(meta["parent"]) if meta.get("parent") else None
    out = Path(out_dir)
    if parent is not None and parent.resolve() == out.resolve():
        raise ValueError("resume into a new folder: the parent run's log is copied from its own folder")
    if parent is not None:
        _copy_parent(parent, out, meta["tick"], meta["day"])
    attach(sim, out, meta, append=parent is not None, verbose=verbose)
    changes = []
    for o in overrides:
        set_override(sim.cfg, o)
        changes.append(o)
    sim.router.set_capacity(sim.cfg.run.get("routing_cache_trees", sim.router.max_cache))   # --set run.routing_cache_trees=150
    for d in do:
        changes.append(intervene(sim, d))
    if days is not None:
        sim.n_ticks = int(days) * sim.ticks_per_day
    sim.log.ev("branch", parent=str(parent) if parent else None, day=meta["day"], changes=changes)
    return sim
