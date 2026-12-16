# Engine phase 2: less memory, smaller saves, the same stories

The goal: the Python reference engine with less memory, less checkpoint work
and fewer long pauses, keeping all 57,200 Navarro residents, the five-minute
tick and every story the corrected Phase 1 engine tells. Rust, the phone UI,
scheduling and cloud services are deferred.

Branch: `simulation-mobile`, created from `simulation` at `af5824f` (the
Phase 1 merge, with the four review fixes already in `cf692e1`, so the
review patch was not applied again). `af5824f` is the control for every
comparison below. The benchmark tooling commit `90f97cd` sits under every
candidate; it changes no engine code, and the long runs and the controls use
the engine as it is at `af5824f`.

## What changed

| Package | Commit | What | Changes seeded outcomes? |
|---|---|---|---|
| 1 | `90f97cd` | `zombiesim/durable.py`; `bench.py soak` and `bench.py verify` | no (tooling) |
| 3 | `563d0b5`, `924dac7`, `38f92a2` | trust stored as one sorted row per holder (`zombiesim/trust.py`) | no |
| 4 | `0a9a375` | the nearest-road index built without a loop (same points bit for bit) | no |
| 4 | `828c1f5` | checkpoints leave out the world's indexes and the road graphs | no |
| 5 | `459f021`, `443e8ff` | `help_call_for`: start at the first young-enough call; compassion before trust | no |

Each optimization is its own commit and can be reverted alone. Package 2
(long runs, slow ticks) and package 6 (story integrity, storage) are
measurements and changed no code.

## 1 · Reproducibility and recovery

`bench.py soak` runs a long trial in restartable intervals (a day by
default):

- every interval's events go to a numbered segment, `seg/NNNNNN/`, with a
  `segment.json` saying where it starts and ends (event counts and ticks),
  its checksum and every random generator's position at its start;
- a restart point (checkpoint plus record) is written through a temporary
  file in the same folder, flushed, verified (checksum and a full gzip read)
  and renamed; the record is written last, two generations are kept, and
  nothing is retired before a newer one reads back whole; milestones (days
  1, 2, 5, 10, 20, 50, 100) and the restart point before any tick slower
  than 3 s are kept too, to reproduce them;
- `--mirror DIR` copies the closed segments, the CSVs, the restart point and
  the manifest to persistent storage after every interval (each copy
  checksummed, atomic); a failure records its traceback there too;
- `soak --resume` carries on from the newest good restart point, drops rows,
  tick times and segments written after it (so nothing is counted twice),
  falls back past a truncated or damaged newest file, and restores the whole
  folder from the mirror if the machine was lost;
- the manifest records the SHA, branch, dirty files, package versions, CPU,
  usable cores, thread settings, load, seed, realized strain, cache size and
  overrides, per process.

`bench.py verify A B ...` and `compare --events` stream both logs segment by
segment, ordered by segment number and saved event count, never by tick (a
day's summary carries the same tick as the interval after it), hashing as
they go. They exit 1 on a difference, a missing or damaged segment or an
unfinished trial, and name the first differing record, its tick, the
entities on each side and which generators already differed at the start of
its segment.

Tests (`tests/test_bench_tool.py`): a soak killed between restart points,
killed half way through writing one, with its newest restart point
truncated afterwards, and with its whole folder deleted (restored from the
mirror) each finish with the same events, state digest and tick rows as the
unbroken one; `verify` fails on a flipped byte in a segment, a missing
segment, a different seed and an unfinished trial.

## 2 · Long runs and slow ticks

Navarro, 150 trees, one numerical thread, three at a time on four cores,
engine at `af5824f`. Mirrored to `/mnt/project-files/engine-phase2/soak/`.

| Run | day | alive | uninfected in county | undead | events | checkpoint MB | save s | log MB so far | peak RSS MiB so far | step s so far | median / p95 tick ms so far |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|
| Seed 1 | 1 | 57,037 | 56,801 | 87 | 100,623 | 25.45 | 2.037 | 2.39 | 403 | 49 | 144 / 407 |
| Seed 1 | 2 | 56,683 | 56,297 | 160 | 181,596 | 26.72 | 2.136 | 5.0 | 450 | 117 | 194 / 415 |
| Seed 1 | 5 | 54,133 | 53,703 | 534 | 450,808 | 28.24 | 2.548 | 14.85 | 537 | 326 | 212 / 414 |
| Seed 1 | 10 | 51,015 | 50,737 | 833 | 822,974 | 32.13 | 2.62 | 28.72 | 597 | 631 | 199 / 375 |
| Seed 1 | 20 | 49,661 | 49,459 | 381 | 1,263,001 | 37.85 | 3.258 | 43.09 | 894 | 1,140 | 175 / 357 |
| Seed 1 | 50 | 49,409 | 49,213 | 0 | 1,575,059 | 41.95 | 3.359 | 51.87 | 1,078 | 1,970 | 106 / 314 |
| Seed 1 | 100 | 49,371 | 49,153 | 0 | 1,880,389 | 42.9 | 3.145 | 61.08 | 1,117 | 3,223 | 76 / 287 |
| Seed 2 | 1 | 56,959 | 56,601 | 148 | 103,763 | 24.4 | 2.261 | 2.44 | 404 | 47 | 130 / 366 |
| Seed 2 | 2 | 55,580 | 54,821 | 667 | 235,173 | 26.29 | 2.407 | 7.36 | 451 | 135 | 246 / 441 |
| Seed 2 | 5 | 48,328 | 47,615 | 4,563 | 658,441 | 30.21 | 2.33 | 24.39 | 555 | 414 | 279 / 498 |
| Seed 2 | 10 | 37,893 | 37,417 | 11,385 | 1,155,818 | 33.46 | 2.65 | 44.62 | 607 | 781 | 258 / 443 |
| Seed 2 | 20 | 23,655 | 23,229 | 19,520 | 1,895,462 | 37.24 | 3.009 | 75.5 | 692 | 1,443 | 234 / 416 |
| Seed 2 | 50 | 4,648 | 3,995 | 26,740 | 3,274,849 | 43.47 | 3.775 | 132.57 | 866 | 2,889 | 185 / 355 |
| Seed 2 | 100 | 1,251 | 602 | 21,738 | 3,694,682 | 44.28 | 3.729 | 149.2 | 888 | 4,035 | 110 / 301 |
| Severe seed 3 (virulence 2) | 1 | 56,246 | 55,336 | 601 | 142,305 | 24.99 | 1.924 | 3.92 | 412 | 65 | 165 / 503 |
| Severe seed 3 (virulence 2) | 2 | 47,169 | 46,216 | 6,810 | 452,498 | 28.9 | 2.88 | 16.17 | 482 | 218 | 399 / 728 |
| Severe seed 3 (virulence 2) | 5 | 34,447 | 33,884 | 17,021 | 816,196 | 32.32 | 2.721 | 31.09 | 592 | 480 | 308 / 633 |
| Severe seed 3 (virulence 2) | 10 | 20,683 | 19,950 | 27,966 | 1,181,417 | 34.02 | 2.745 | 46.29 | 613 | 780 | 230 / 540 |
| Severe seed 3 (virulence 2) | 20 | 5,052 | 4,750 | 39,077 | 1,674,348 | 36.71 | 3.025 | 66.15 | 659 | 1,271 | 184 / 454 |

| Run | median ms | p95 | p99 | max | worst 12 ticks in a row | step s | GC s | route searches s | log writing s | ending |
|---|---:|---:|---:|---:|---|---:|---:|---:|---:|---|
| Seed 1, 100 days | 76 | 287 | 483 | 8,555 | 12.79 s, ticks 5,299 to 5,310 | 3,223 | 26.44 | 203.2 | 41.89 | zombies gone on day 31 (run on to the end) |
| Seed 2, 100 days | 110 | 301 | 438 | 1,109 | 6.66 s, ticks 690 to 701 | 4,035 | 15.49 | 262.16 | 85.11 | none |
| Severe 3, 20 days | 184 | 454 | 652 | 1,472 | 9.57 s, ticks 396 to 407 | 1,271 | 4.58 | 69.93 | 35.48 | none |

s1_150 slowest: 5,306 (06:10, 8.6 s, 5315 searches), 1,441 (20:05, 1.3 s, 14 searches), 4,441 (06:05, 1.2 s, 40 searches), 5,017 (06:05, 1.2 s, 81 searches), 3,577 (06:05, 1.0 s, 45 searches)
s2_150 slowest: 625 (00:05, 1.1 s, 16 searches), 1,153 (20:05, 1.1 s, 18 searches), 5 (20:25, 1.0 s, 42 searches), 481 (12:05, 1.0 s, 35 searches), 409 (06:05, 0.9 s, 22 searches)
s3v2_150 slowest: 405 (05:45, 1.5 s, 82 searches), 403 (05:35, 1.2 s, 39 searches), 5 (20:25, 1.2 s, 35 searches), 404 (05:40, 1.2 s, 61 searches), 289 (20:05, 1.0 s, 56 searches)

Seed 1's events through day 20 (1,263,001) are the same as Phase 1's. Each
trial's segments were checked whole afterwards (`verify`), and its mirror in
the project's files holds the same events. No run needed a recovery.

Memory: seed 1's peak RSS rose from 894 MiB at day 20 to 1,117 MiB at day
100 on the control engine, nearly all of it trust (2.13 million pairs by day
100); with the candidate the same day 100 state loads in 667 MiB (below).
Saves stayed between 1.9 and 4.4 s, checkpoints at or under 44.3 MB.

### The slowest tick

Seed 1, tick 5,306 (day 18, 06:10): 8.55 s. Reproduced from the restart
point at tick 5,184 (kept for it): 8.79 s, the same 5,315 shortest-path
searches. Its parts: 4.30 s inside the searches themselves, 0.23 s writing
the log, 0.03 s garbage collection.

What happens: at 06:05 (tick 5,305) 5,529 people decide what to do with
the day; at 06:10 about 3,250 of them set off, and with fuel running out
(471 drives, 18 abandoned cars in the hour) most of them walk. A walk asks
for up to four road distances (two ends of the nearest road at each side)
and one path, each a shortest-path tree into its destination: 13,012 tree
requests, 2,532 different destinations, in one tick. With 150 cached trees
5,171 miss; with 2,500, 1,763 miss and 607 more search again because a
walking search cut short didn't reach this walker, and the tick still takes
6.9 s. So the cause is the morning rush of walks, not the cache size, and
not garbage collection or output. The other slow ticks (about 1 s) are the
same moment on other days: 06:05 and 06:10, and 20:05 (the radio hour).

Not changed yet (it needs its own parity work). Candidates, best first: one
search per destination answering both of its road ends (halving the
trees); walking searches cut short at the farthest walker heading there
this tick rather than per walker; spreading a walk's planning over the
ticks it would take to reach the first corner anyway.

## 3 · Compact relationship storage

`Social.trust` was a dict keyed `i * N + j`. `TrustStore` keeps, per
holder, a sorted `int32` array of the people it has a value for and a
`float64` array of the values. The same floats bit for bit; a pair never
written still reads as missing (base trust); nothing is dropped (not a
value equal to the default, not a dead holder's row); keys are a pair of
ints, so no overflow. Checkpoints hold it as four flat arrays; one from
before is converted when loaded. Replay digests hash its logical state
(sorted pairs), the same for the old dict and the new store.

Packed rows against a sparse dict per person (prototype, 1.27 million
synthetic pairs): dict of dicts 79.5 MiB, packed rows 25.3 MiB, flat dict
110.9 MiB; packed was kept.

Seed 1, day 20 (1,644,136 pairs), the same checkpoint, 48 ticks after it:

| | control (dict) | TrustStore |
|---|---:|---:|
| Trust held (MB) | 173.8 | 33.3 (−81%) |
| RSS right after loading (MiB) | 718 | 590 (−18%) |
| Peak RSS over the 48 ticks (MiB) | 769 | 649 (−16%) |
| Checkpoint (MB) | 37.9 | 34.7 |
| Step time, 48 ticks (s, 2 runs each) | 7.44, 7.79 | 7.45, 7.73 |
| Events | identical | |

Gate (≥30% less retained trust memory, ≤5% more step time): **pass**.
Converting an old checkpoint costs a one-time peak of 827 MiB (the dict and
the arrays at once).

`tests/test_trust.py`: the store against a dict under 20,000 random writes
(NumPy ints included), pickles, conversion, and a comparator that notices
one changed bit; and a 200-member enclave (admissions and refusals,
families, a leadership tie, departures, deaths including the leader's,
cures, two reloads) run by the old code verbatim and by the new, compared
value by value, gate by gate, leader by leader and event by event.

## 4 · Smaller crash-safe checkpoints

What a seed 1 day 18 checkpoint (36.1 MB) is made of, each part measured by
saving without it (compressed; the parts don't add up exactly): people 9.3
MB (initial stats 2.0, each trait about 0.2), social 8.3 (mostly trust),
terrain heights 2.7, the nearest-road index 2.4, building footprints 1.6,
walls 1.4, the dead 1.0, decisions 0.9, light 0.9, buildings 0.8, known
places 0.75, router 0.7, the two point trees 0.7, the edge lookup 0.3.

Classified and left out, one at a time, each proven to rebuild the same:
the building and road-node trees, the edge lookup, the out-edge table, the
nearest-road index (rebuilt when first asked for, now in 0.07 s instead of
0.53 s), and the router's two road graphs (rebuilt with the closed roads).
Kept: the light and sound fields (night lighting and prior sounds carry over
between ticks), everything that changes.

Seed 1 day 18, a 12-tick wake: 36.5 → 32.3 MB, save 2.3 → 2.1 s, identical
events. `tests/test_checkpoint_size.py`: every index rebuilt equal, the road
graphs with a closure, and a run with a closed road, a broken-into building
and a gunshot, saved at night, matching the unbroken run right after the
load and in events, state and generators 120 ticks on. Old checkpoints load
as they are.

Not done, proposed next, in order:

1. **The static map by reference.** Terrain, footprints, water, roads and
   the fixed building columns are the same for every run of a map (about 6
   MB of a 32 MB checkpoint). Save them once as `map-<hash>.npz` beside the
   checkpoints, keyed by the hash of their bytes and a schema number; the
   checkpoint holds the hash and the world's changes (food, water, damage).
   Load fails clearly on a missing or different map; a portable save
   (`--portable`) embeds it as now; legacy checkpoints load as they are.
2. **People's fixed attributes** (stats at birth, traits: about 4 MB) the
   same way, from the population's seed.
3. **Incremental saves** behind an opt-in flag, only after 1 and 2: a full
   snapshot plus bounded deltas (changed arrays and dict entries), each
   with event and checkpoint offsets and a checksum, compacted after N.

## 5 · Decision workload

`Sim.help_call_for` walked the whole day's list of help calls (about 1,300
at severe day two) for each of about 620 deciders a tick, though only calls
24 ticks old or less can be answered. Calls are appended as they are made,
so the list is in tick order: the loop now starts at the first young-enough
one (a bisect; the order is checked whenever the list changes, and an
unsorted list is walked whole as before). The trust lookup now runs only
for those whose compassion is under 7.5 (both checks are pure reads), and
the decider's own values are read once.

Severe seed 3, day 2, 24 ticks (`tools/decision_parity.py`, which asks the
old code verbatim alongside every call): 14,867 calls, 2,526 answered, 0
differ; 0.46 s → 0.17 s. Variants on 587 recorded deciders (median of five
alternating runs): old 43.8 ms, bisect 20.4, distance before trust 22.7
(slower, not kept), compassion before trust 20.1, plus values read once
16.9 (kept). `tests/test_decisions.py` covers every edge: 24 and 25 ticks
old, exactly 20 km and the next float beyond, compassion 7.5, trust 3.5,
the caller's group, the caller, calls and group changes within a tick, an
unsorted list.

Tried and not kept (no measurable end-to-end gain): making the nearby-
building cache least-recently-used instead of clearing it when full
(severe day 2, 24 ticks, three alternating runs each: 12.5 to 13.1 s
against 12.2 to 15.2 s, identical events). `refuge.options` costs 2 to 2.5%
of a severe tick with four refuges open, too little to be worth a cache.

## 6 · Story integrity and storage

East Navarro, seed 11, 20 days, the viewer's output on, a checkpoint every 5
days, the control engine and the candidate: 169,629 identical events. A
branch resumed from the candidate's day 10 checkpoint with no change:
identical events (apart from its `branch` line), identical frame files for
all 21 days, identical miner output and director chapters (only the run's
path, its elapsed time and the branch count differ), and in the viewer the
same day files before and after the branch, the same events around it and
the same whole lives for eight residents (event ids after the branch move
by one, for the branch line).

What a run writes:

| | East, 20 days | County, day 2 | County, day 20 |
|---|---:|---:|---:|
| Event log (MB/day) | 0.29 | 3.3 | 0.76 |
| Frames (MB/day) | 1.7 | 13.5 | 10.8 |
| Viewer index (MB, whole run) | 49.4 (8.5 × the log) | | |
| Checkpoint (MB) | 4.2 to 4.7 (control 5.2 to 5.8) | 26.7 (control) | 30.6 (control 38.0) |

The county's event log over the first 67 days of seed 1: 55 MB, 2.4 to 3.4
MB a day in the first week, 1.3 to 1.9 around day 12, 0.2 by day 60. The
log is written at gzip level 1 so that the run isn't slowed; a finished
day's segment recompresses to 0.65 to 0.69 of that at gzip 9 and 0.35 to
0.47 with xz.

Proposed phone budget, nothing lossy (per run of the county, 100 days):

| Store | Policy | Budget |
|---|---|---|
| Events (all of them, forever) | closed days recompressed (xz) in the background | about 70 MB → 30 MB |
| Recent replay | frames for the last 3 days | 30 to 40 MB |
| Older frames | not kept: regenerated on demand from the daily restart point (the engine now replays exactly: about a minute per county day) | 0 (else about 1 GB) |
| Viewer index | rebuilt from the events when needed; keep for the last 10 days | about 50 to 100 MB |
| Restart points | two generations plus milestones | about 45 MB each |

Regenerating old frames instead of keeping them changes what the phone has
to do to show an old day (a minute of computing), not what it can show: a
product decision for Preston before it is built. Phone performance, battery
and heat are unmeasured until tested on hardware.

## Combined comparison

Control: the engine at `af5824f` (with the tooling commit); candidate: all
of the above merged (`simulation-mobile` after this branch). Same machine,
run in pairs under the same load (two long runs alongside), 150 trees.

| | control | candidate | gate |
|---|---:|---:|---|
| Seed 1, 5 days, save and reload at 1,440: events | 454,160 | 454,160, identical (also identical to Phase 1's) | **pass** |
| step time (s) | 299.7 | 303.0 (+1.1%, within run-to-run noise) | **pass** (≤5%) |
| checkpoint at 1,440 (MB) / save (s) | 28.2 / 1.87 | 23.7 / 1.66 | |
| East 20 days, viewer on: events, frames, miner, director | | identical | **pass** |
| Seed 1 day 20, cold wake, 3 runs: checkpoint (MB) | 38.0 | 30.6 (−19%) | |
| load (s) | 1.72 to 1.79 | 1.51 to 1.53 | |
| 12 ticks (s) | 2.13 to 2.20 | 2.07 to 2.24 | |
| save (s) | 2.26 to 2.38 | 1.82 to 2.05 | |
| whole wake (s, median) | 6.30 | 5.72 (−9%) | |
| peak RSS (MiB) | 828 to 837 | 700 to 704 (−16%) | |
| events | | identical | **pass** |
| Seed 1 day 20, 8 hours away (384 ticks): steps (s) | 50.9 | 51.4 (+1.0%) | **pass** |
| whole wake (s) / peak RSS (MiB) | 54.8 / 844 | 55.2 / 713 | |
| Seed 1 day 100, 24 ticks: trust (MB) | 200.5 (2.13 million pairs) | 42.5 | |
| RSS after load / peak (MiB) | 829 / 878 | 667 / 770 | |
| checkpoint (MB) | 42.9 | 34.7 | |
| Old checkpoints load (the control's own at days 18, 20 and 100) | | yes, same events after | **pass** |
| Test suite | 184 + 12 viewer | 196 + 12 viewer, all pass | **pass** |

Gates still open: physical phone performance, battery and heat (unmeasured
until tested on hardware); the 2,500-tree long controls to day 100 (not run;
the desktop default stays 2,500); the slow-tick fix (diagnosed, not built);
the static map by reference and incremental saves (proposed, not built).

## Commands

```bash
export OPENBLAS_NUM_THREADS=1 OMP_NUM_THREADS=1 MKL_NUM_THREADS=1
python -m pytest -q
node --test tests/viewer.test.mjs
# the long runs (restart with --resume after any stop)
python tools/bench.py soak -c configs/navarro.yaml --seed 1 --days 100 --cache-trees 150 \
    -o bench/soak/s1_150 --mirror /mnt/project-files/engine-phase2/soak/s1_150
python tools/bench.py soak -c configs/navarro.yaml --seed 3 --days 20 --cache-trees 150 \
    -s strain.virulence=2 -o bench/soak/s3v2_150 --mirror ...
python tools/bench.py soak --resume bench/soak/s1_150 --mirror /mnt/project-files/engine-phase2/soak/s1_150
# the combined comparison
python tools/bench.py run -c configs/navarro.yaml --seed 1 --ticks 1452 --save-at 1440 --reload --cache-trees 150 -o bench/combo
python tools/bench.py verify bench/control bench/combo
# decision parity from any checkpoint
python tools/decision_parity.py restart/gen_0000576.ckpt.gz --ticks 24
```

Raw results: `/mnt/project-files/engine-phase2/` in the project (not in Git): `soak/` (the long runs, with their segments and last restart points), `combo/`, `wake/`, `ck/` (manifests and tick times of the comparisons), `fr_d2.json` and `fr_d20.json` (county days with frames on).
