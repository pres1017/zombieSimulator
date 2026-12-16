# Engine phase 1: a reliable reference before the port

The goal: a run that is saved and loaded (a phone app closed and reopened) goes
on exactly like a run that never stopped, with less memory and smaller saves,
with the full 57,200-person county and nothing taken out of the stories.

## What changed

| Commit | What | Changes seeded outcomes? |
|---|---|---|
| Replay checks | `zombiesim/replay.py`, `checkpoint.attach()`, `tests/test_checkpoint_determinism.py` (fails on its own commit, for the intended reason) | no |
| Walk sets in one order | the radio hour and eight other loops sorted (table below) | **yes**, from the first radio hour with two or more contacts |
| `run.routing_cache_trees` | the route cache's size as a setting: 2,500 (default, as before), 150 (low memory), 0 (none) | no |
| Checkpoints leave the route cache out | `Router.__getstate__`/`__setstate__` | no |
| Tools | `tools/bench.py`, `tools/order_audit.py`, `tools/trust_report.py`, `tools/profile_engine.py` | no |

### Why a reload drifted

`Social.radio_pairs` is a set of `(a, b)` pairs. The radio hour walked it in
set order, and each pair draws random numbers (`_tell` picks a place to pass
on, and maybe the sound rule). Pickle stores a set as a list and rebuilds it by
inserting the members again, which can lay the table out differently, so the
same pairs could come out in a different order after a load: same night,
different random draws, a different story from then on. Integer tuples hash the
same in every process, so `PYTHONHASHSEED` doesn't matter here; the table
layout does.

Reproduced on the starting commit (seed 1, save at tick 1,440, the next 12
ticks): the first difference is event 780 after the save (counting from 0),
a radio `learn` for resident 9980 in the unbroken run against 11288 in the
reloaded one, 3,292 against 3,353 events in the interval. This matches the
earlier audit exactly.

### Loops audited

Every long-lived set in the engine, and every loop over one. A loop was
changed only where its outcome can follow the set's order: random draws, the
order of logged events, or a tie that goes to whichever comes first.

| File | Function | What followed the order | Change |
|---|---|---|---|
| social.py | `radio_hour` | random draws per pair, event order | `sorted(radio_pairs)`; pair direction and both `_tell` calls kept |
| social.py | `_plan_trade` | best trade partner on a tie (`>`) | sorted |
| social.py | `_plan_raid` | best raid target on a tie | sorted |
| sim.py | `best_safe_place` | best safe place on a tie | sorted |
| sim.py | `find_medical` | `argmax` tie when nobody is near (known places unsorted) | `np.sort` |
| sim.py | `rural_target` | nearest known remote place on a distance tie (`min`) | sorted |
| sim.py | `_griefs` | order of grief lines (news.py) | sorted |
| intents.py | `on_death` | order of grief lines | sorted |
| traffic.py | `step` (fuel pass) | order of `out_of_fuel` lines | sorted (the movement pass above it already was) |

Left as they are, because the result is the same in any order: `mood.on_death`
(each bonded person's shock is raised independently), `rooms` fever and carer
flags (assignments), the cordon panic in `_world_events` (each car's
passengers, independently), `refuge` and `scout` (membership tests only),
`news` (dicts and lists; sets only for membership). Dicts keep insertion
order through pickle, so loops over dicts were not changed.

Checked with `replay.scramble_sets`, which lays every set in the run out
differently in memory (10,000 to 18,000 sets in a county) and carries on next
to an unscrambled copy. With the fix, no difference in events, state or random
generators in six one-day windows: East Navarro seed 11 at days 5, 10 and 20,
and the small county under a severe strain (seed 3, virulence 2) at days 2, 4
and 7. A fresh interpreter under two `PYTHONHASHSEED` values gives the same
run as well.

### The trust key

`Social._key(i, j) = i * N + j` would wrap around if `i` arrived as a 32-bit
NumPy integer (50,000 × 57,200 does not fit in 32 bits). Recording the
argument types over 1.04 million calls (the small county for 900 ticks, East
Navarro for 20 days) found only Python ints, and every stored key in the
county checkpoints lies in `[0, N²)`. No live defect, so the code is
unchanged; a port should use 64-bit keys (or a pair key) from the start.

## Tools

All run from the repository root. Set `OPENBLAS_NUM_THREADS=1` (and
`OMP_NUM_THREADS`, `MKL_NUM_THREADS`) first; the runner records them.

```bash
# a trial: five elapsed days, a save at tick 1,440, then 12 more ticks
python tools/bench.py run -c configs/navarro.yaml --seed 1 --ticks 1452 --save-at 1440 --cache-trees 150 -o bench/s1_150
# the same, carrying on from the reloaded checkpoint
python tools/bench.py run -c configs/navarro.yaml --seed 1 --ticks 1452 --save-at 1440 --reload --cache-trees 150 -o bench/s1_150_reload
# a cold wake: a fresh process loads, steps 12 ticks, saves
python tools/bench.py wake bench/s1_150/ck_1440.pkl.gz --ticks 12 -o bench/wake_r1
# a table of trials, and where their event logs part
python tools/bench.py compare bench/s1_2500 bench/s1_150 bench/s1_150_reload --events --since 1440
# does anything follow a set's order?
python tools/order_audit.py -c configs/navarro_east.yaml --seed 11 --at 1440 --at 2880 --window 288 -o /tmp/audit
# what the relationship memory holds (and, with --watch, what writes to it)
python tools/trust_report.py ck_1440.pkl.gz ck_5760.pkl.gz --parts -o trust.json
# where a tick's time goes
python tools/profile_engine.py -c configs/navarro.yaml --seed 1 --start 708 --ticks 24 -o commute.json
```

Each trial writes `rows.csv` (every 12 ticks: census, events, cache entries,
RSS now and peak, CPU, wall, the window's tick times), `ticks.csv` (every
tick's duration) and `manifest.json` (code SHA and dirty state, host CPU,
Python and library versions, thread settings, overrides, realized strain,
start tick, the init, save, load and finalize phases, checkpoint MB, event
SHA-256 overall and after each save, end state digest). Use a fresh `-o`
folder per trial. Memory is in MiB, file sizes in MB.

The replay tests run in the normal suite. The county-scale replay is opt-in:

```bash
ZOMBIESIM_SLOW=1 python -m pytest tests/test_checkpoint_determinism.py -k navarro -s
ZOMBIESIM_SLOW=1 ZOMBIESIM_SLOW_TICKS=288 python -m pytest tests/test_checkpoint_determinism.py -k navarro -s
```

## Results (16 December 2026)

Host: cloud Linux container, 4 cores (Intel Xeon @ 2.10 GHz), Python 3.13.18,
NumPy 2.5.3, SciPy 1.18.1, one numerical thread. Engine at `6b15eab` (the
engine changes plus the tools), the starting engine at `fba4353` (`ccf74f4`
plus the replay helpers). Trials ran four at a time, each pair under the same load.
Raw rows, tick times and manifests: `/mnt/project-files/engine-phase1/bench/`
in the project (not in Git). Starting commit `ccf74f4` (the audited revision).

### Gates

| Gate | Result |
|---|---|
| Replay drift reproduced before the fix | **pass**: 5 fast tests fail on the reproducer commit; county seed 1 diverges at tick 1,440 |
| No unexplained replay difference after the fix | **pass**: in-memory save, one load, two cycles, fresh interpreter (two hash seeds), scrambled sets; county seeds 1 and 2 reload at tick 1,440 with identical events, state digest and every random generator; opt-in county test (288 ticks after the save) passes |
| An intervention still changes the story | **pass** (`test_a_change_at_the_branch_still_changes_the_story`, `test_a_branch_logs_its_change`) |
| Cache size never changes the run | **pass**: identical events at 50, 100, 150, 250, 500 and 2,500 trees; seeds 1, 2 and severe 3 through five days; seed 1 through 20 days |
| Highest hourly RSS at least 40% lower (seed 1, five days, 150 vs 2,500) | **pass**: 1,033 → 495 MiB (−52%) |
| Checkpoint at least 60% smaller | **pass**: 141.8 → 28.2 MB (−80%), at either cache size |
| Step time at most 5% slower | **pass**: +1.9% (seed 1), +1.6% (seed 2), +4.6% (severe 3), +3.4% (seed 1, 20 days); see the note below |
| Legacy checkpoints, viewer and branch workflow | **pass**: legacy router state loads (trees dropped, size 2,500); existing branch, resume, viewer and story tests pass |
| Soak to day 20 (seeds 1, 2, severe 3) | **pass**, measured below |
| Soak to days 50 and 100 | **pending**: not run (about 80 minutes per county run here) |

### Seed 1, five elapsed days, save at tick 1,440

| | before, 2,500 | before, 150 | after, 2,500 | after, 150 |
|---|---:|---:|---:|---:|
| Step time (s, sum of ticks) | 301.4 | 307.6 | 299.6 | 305.4 |
| p95 tick (ms) | 353 | 367 | 371 | 382 |
| Highest hourly RSS (MiB) | 1,034 | 489 | 1,033 | 495 |
| Peak RSS during the run, save included (MiB) | 1,066 | 520 | 1,064 | 526 |
| Checkpoint at tick 1,440 (MB) | 141.8 | 32.4 | 28.2 | 28.2 |
| Save (s) | 7.27 | 2.09 | 1.89 | 2.03 |
| Load, in process (s) | 3.11 | | 1.46 | 1.43 |
| Events | 454,103 | 454,103 | 454,160 | 454,160 |
| Reload at 1,440 matches | **no** (event 780 after the save) | | yes | yes |

Seed 2 (after): 2,500 vs 150 trees: step time 462.0 vs 469.3 s, highest
hourly RSS 1,047 vs 508 MiB, checkpoint 30.2 MB, save 2.2 s, load 1.5 s,
663,553 events, identical with and without a reload.

Seed 3 with `strain.virulence=2` (after): 456.5 vs 477.4 s, 1,059 vs 538
MiB, checkpoint 32.3 MB, save 2.6 s, 820,288 identical events. The day-two
spike is there: 55,336 uninfected in the county at the end of day 1,
46,216 at the end of day 2, 33,735 after five days.

### Cache size sweep (seed 1, two days, all four at once)

| Trees | 2,500 | 500 | 250 | 150 | 100 | 50 |
|---|---:|---:|---:|---:|---:|---:|
| Step time (s) | 116.4 | 115.4 | 117.1 | 117.7 | 112.0 | 114.7 |
| Highest hourly RSS (MiB) | 944 | 497 | 442 | 421 | 412 | 400 |
| Events | identical | | | | | |

Below about 250 trees memory barely moves, and step time does not depend on
the size within this noise. The default stays 2,500 as the plan asks; 150 is
a safe low-memory setting and the evidence would support lowering the default
later.

### Waking up (fresh process, the tick 1,440 checkpoint)

| | before, 2,500 | after, 2,500 | after, 150 |
|---|---:|---:|---:|
| Checkpoint (MB) | 141.8 | 28.2 | 28.2 |
| Load (s, 3 runs) | 2.7 to 3.2 | 1.2 to 1.5 | 1.2 to 1.4 |
| 12 ticks (s) | 2.7 to 3.3 | 3.2 to 3.3 | 3.1 to 3.3 |
| Save (s) | 7.7 to 8.1 | 2.0 to 2.2 | 2.0 to 2.1 |
| Whole wake (s, median) | 14.1 | 6.7 | 6.6 |
| Peak RSS (MiB) | 1,071 | 595 | 581 |
| 8 hours away: 384 ticks (s) | 84.5 | 85.5 | 89.3 |
| 8 hours away: whole wake (s) | 94.6 | 88.8 | 92.5 |
| 8 hours away: peak RSS (MiB) | 1,099 | 997 | 602 |

The wake's events equal the same 12 ticks of the unbroken run. Catching up
eight hours with 150 trees costs 4.5% more step time than 2,500 (cold cache
on both); the old engine's wake looked fast on steps only because its
checkpoint carried 2,500 warm trees.

### Twenty days

| Highest hourly RSS (MiB) | day 5 | day 10 | day 15 | day 19 | Step time (s) | Checkpoints (MB) day 5 / 10 / 20 |
|---|---:|---:|---:|---:|---:|---|
| Seed 1, 2,500 trees | 1,016 | 1,094 | 1,186 | 1,291 | 1,314 | 32.1 at day 10 |
| Seed 1, 150 trees | 496 | 553 | 645 | 751 | 1,359 | 28.2 / 32.1 / 37.9 |
| Seed 2, 150 trees | 513 | 549 | 572 | 596 | 1,705 | 30.2 / 33.5 / 37.2 |
| Severe seed 3, 150 trees | 541 | 562 | 576 | 584 | 1,517 | 32.3 / 34.0 / 36.7 |

Seed 1 at both sizes gave identical events through day 20 (1,263,001).
Saves stayed between 2.1 and 3.1 s. Seed 1's growth from day 5 to day 19
(+255 MiB) is mostly the relationship memory (below). The longest single
tick was 6.5 s (2,500) and 8.9 s (150) in seed 1, which is worth a look in
Phase 2.

### Seeded outcomes changed

Sorting the radio pairs changes what seeded runs do from the first radio
hour whose pairs came out unsorted. Seed 1: the first changed event is
at index 181,954 (counting from 0), at tick 576 (20:00 on the second
evening), a radio `learn`. After five
days: 53,676 uninfected in the county and 551 of the dead, against 53,684
and 547 before (454,160 events against 454,103). No golden files hold these
numbers; nothing was refreshed.

## Relationship memory (diagnosis only; nothing changed)

`Social.trust` maps `i * N + j` to a float, one entry per directed pair that
has ever been adjusted; a missing pair reads as `base_trust` (family,
coworker, deputy, default).

| | entries | dict table (MB) | estimated with keys and values (MB) | holder dead | per holder p99 / max |
|---|---:|---:|---:|---:|---|
| Seed 1, day 5 | 157,383 | 5.2 | 13.9 | 8% | 20 / 250 |
| Seed 1, day 10 | 354,616 | 21.0 | 40.4 | 13% | 86 / 378 |
| Seed 1, day 20 | 1,644,136 | 83.9 | 173.9 | 5% | 645 / 1,752 |
| Seed 2, day 20 | 516,737 | 21.0 | 49.3 | 39% | 124 / 691 |
| Severe 3, day 10 | 185,985 | 10.5 | 20.7 | 63% | 23 / 542 |
| Severe 3, day 20 | 225,747 | 10.5 | 22.8 | 93% | 32 / 542 |

Controls at seed 1 day 20: known places 459,506 in 46,271 sets, about 56 MB;
`Social._drops` 107,329 tuple-keyed entries, about 20 MB; bonds 0.5 MB.

Ranked diagnosis:

1. **The enclave gate writes one entry per member.** When someone is let in,
   `Social.gate` adjusts the newcomer's trust toward every member by +0.3
   (`"let me in"`, quiet). In a big enclave that is hundreds of entries per
   newcomer, so entries grow with members times newcomers. Over one day from
   seed 1's day-10 checkpoint, 35,837 of 50,579 new entries (71%) came from
   it; over eight hours at day 20, 7,190 of 9,127 (79%). 88% of day-20
   entries sit between 3 and 4, where a default plus 0.3 lands, and in 96
   ticks only 1% of entries were read or written. This is the growth, not a
   leak: every entry is reachable and means something. Risk: those values
   feed `pick_leader` (average trust of every member), objections to raids,
   and later gates, so dropping them would change stories.
2. **Rows of the dead stay.** 5% (seed 1) to 93% (severe) of entries are held
   by someone who has died. Nothing in the engine reads a dead person's
   trust as far as found here; the miner reads events. Pruning at death
   needs a check that no story or intervention (`cure:`) reads them.
3. **`_drops` keys are tuples.** About 185 bytes per entry against about
   100 for `trust`. The same int key would halve it.
4. **Writes with no change.** `"talked"` adjusts by 0.0 when trust is
   already 6 or more, which stores the base value as an entry (0.4% to 7% of
   entries equal their base). Small; a stored base can matter later if the
   base changes (a job, a household), so it is not simply removable.
5. **The key's overflow** is not live (see above). Every stored key in these
   checkpoints is inside `[0, N²)`.

Proposed tests before any change: event equality over a day for any
pruning; `pick_leader` and gate outcomes unchanged on a fixture with a
200-member enclave; `cure:` and `kill:` branches after a pruning; and a
day-20 seed-1 memory gate. For the port: a directed pair map with 32-bit ids
and a 32-bit float is about 12 to 16 bytes an entry (1.64 million entries in
about 26 MB), and the gate's fan-out could be stored once per enclave
(member since tick) rather than per pair, if Preston agrees the stories
don't need it per pair.

## Decision work (diagnosis only; nothing changed)

`tools/profile_engine.py`, 24 ticks each, wall time per part (untimed rest
3% to 13%):

| Stretch | ms per tick | decisions | encounters | inside decide: actions.start / options / context | routing trees | other big parts |
|---|---:|---:|---:|---|---:|---|
| Quiet night (seed 1, tick 72) | 54 | 17% | 11% | 5% / 8% / 1% | 2% | recount zombies 21%, perception 17%, rooms 12% |
| Monday commute (seed 1, tick 708) | 256 | 48% | 11% | 17% / 7% / 4% | 6% | rooms 9%, social 6% |
| Severe day two (seed 3 v2, tick 432) | 561 | 54% | 20% | 16% / 16% / 5% | 4% | social 4% |
| Mild day 20 (seed 1, tick 5,760) | 189 | 23% | 2% | 13% / 3% / 1% | 9% | light field 18%, social 17%, rooms 9% |

Decisions per tick: 59 (quiet), 892 (commute), 1,680 (severe), 292 (day 20).
Of the full decisions, the same action and target came out again 63% (quiet),
69% (commute), 73% (severe) and 63% (day 20) of the time.

Three best candidates, ranked by safety times payoff:

1. **`Sim.help_call_for`, once per decision.** It walks every open help
   call and asks `social.get` for each before the cheap distance and group
   checks. Severe day two: 19,087 calls, 1.47 s of 13.47 s (11%). Its trust
   lookups are among the 516,000 `social.get` calls of that stretch (7% of
   it, overlapping), 97.5% of which fall through to `base_trust`. Saving: most of that (an estimated 6% to 9% of a severe
   tick). How: per tick, keep the open calls (age 24 ticks or less) as arrays
   in their order; for each decider, filter by distance and group with NumPy
   first, then trust, keeping the first match in the original order. No
   random numbers and no writes, so reordering the pure checks keeps the
   answer. Invalidation: any change to `help_calls` (append or expiry) or the
   tick. Parity test: for every decider in a recorded severe tick, the old
   and new function return the same `(caller, building)`; county events
   identical over a day.
2. **Unchanged choices restart their action.** About 70% of full decisions
   re-pick what the person was already doing, and `actions.start` (route
   planning, setting up the action) runs again unless the person is already
   moving there (`on_the_way`: 268 of 20,642 at severe day two).
   `actions.start` is 13% to 17% of a tick at the peaks. Saving: up to
   roughly 10% of a busy tick. Risk: `start` can draw random numbers, reset
   timers and log, so each action type needs an audit of what a restart
   changes; invalidation: target building state (breached, full, burning),
   the person's mode, floor and vehicle. Parity test: event equality over a
   day at the commute and severe checkpoints, per action type behind a
   switch.
3. **Per-decision scans that are the same for everyone in a tick.**
   `refuge.options` loops over every refuge for each decider (19,087 calls,
   0.63 s, 5% at severe day two) and `_cands_near` clears its 2,048-entry
   cache whole when it fills (0.75 s, 6%). Vectorizing the refuge scan per
   tick (open refuges and positions as arrays; occupancy still read live)
   and making the nearby cache least-recently-used would save an estimated
   5% to 8%. Invalidation: a refuge opening, closing or filling; the nearby
   cache is pure (no invalidation beyond buildings added at run time). Parity
   tests: the same picks for every decider in a recorded tick.

Not decision work but large: the light field (18% of a day-20 tick) and
recounting the dead (21% of a quiet tick, called twice a tick).

## Open for Phase 2

- Days 50 and 100 soaks, seeds 1 and 2 (pending).
- Checkpoint contents (seed 1, day 20, pickled on its own, before
  compression): static world 31 MB, people 24 MB, trust 24 MB, watch 16
  MB, light 11 MB, sound 9 MB, moans 9 MB, the dead 8 MB, interiors 7 MB.
  The static world could be referenced from the map instead of saved, and
  per-tick fields (light, sound, moans, zombie counts, the nearby and people
  indexes) may be rebuilt on load, each only after a replay test proves it.
- The longest single ticks (6.5 to 8.9 s in seed 1 over 20 days).
- The relationship-memory and decision proposals above, each behind its
  parity test.
- Lowering the default cache size, if the long soaks agree.
