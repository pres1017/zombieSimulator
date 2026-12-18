# Phase 3 C3: the undead stage

C3 ports the third stage of a tick, on top of C1 (the world) and C2 (the fields): from
`zombies.step` through `Hordes.step`, stopping immediately before `_recount_occupancy()`. The dead
hear, see, chase, walk, drift together, climb and leave buildings, and smell who is inside; the
hourly wall sweep keeps everyone standing outdoors off the roofs; howlers howl; the dead are
recounted (in each building and in each sound cell's 3x3, 7x7 and 17x17 neighbourhood); the dead
at the walls press, wear barricades down, break in (with everything a breach does to the people
inside, the held door included) and pour in; and every three hours crowds are counted into
hordes. The clock stays fixed for the whole stage. Perception, decisions, the living's movement,
combat, UI and persistence are later stages and are not touched.

Result: on controlled inputs the Rust stage and the Python reference harness reach the **same state,
field for field, with the same events and the same generator state**, compared exactly with no
tolerance, in all 14 scenarios on the small county, 17 on East Navarro, 13 on Navarro, and 4 each
on Navarro seeds 2 and 7 (52 of 52), on the platform tested (the development container; CI runs the
small-county and East suites on its Linux x86-64 runners). As in C2, the matches are against the
**adapted** reference harness: C3 adds one documented change to it, the transcendental functions
of `zombies.py` taken from the C library (section 4). The engine's behaviour is otherwise ported
as it is, including one suspected Python bug (section 6).

| | |
|---|---|
| Rust | `rust/sim-core/src/tick/undead.rs` (the stage, `zombies.step`, `Specials.step`, `_recount_zombies`, `buildings_step`, `on_breach`, `_hold_door`, trust and bonds), `walls.rs` (`Walls.push_out`, `at_wall`, `sweep_walls`), `hordes.rs` (`Hordes`, `drawn_by`, `noise_source`); `Run::undead_stage`, `Run::zombie_trace`; `zsim step --through undead [--trace-zombie Z]` |
| Python reference harness | `tools/phase3/c1_python.py --through undead` (patches: `@FILE`, and `path@[i, j]` for single entries) |
| Scenarios and comparison | `tools/phase3/c3_scenarios.py`; cost `tools/phase3/c3_perf.py`; pytest `tests/test_phase3_c3.py` (18, CI tickzero job) |
| Snapshot schema | `z_near`/`z_far` stored once they are their own arrays; two new conditional fields `sim.b_scent_tick`, `sim._swept`; C2 and pre-C2 files still read (section 5) |
| Fixed in C1 | the roadblock overrun read `z_cnt3` where the engine reads `z_near` (section 3) |
| Outputs | project files `engine-phase3/c3/` (per-map tables, stage reports, the story trace, cost tables) |

## 1. The stage, traced

`Sim.step` (zombiesim/sim.py:357-365), after the moans: `zombies.step(self)`; `if self.tick % 12
== 9: zombies.sweep_walls(self)`; `self.specials.step()`; `self._recount_zombies()`;
`zombies.buildings_step(self)`; `self.hordes.step()`; then `_recount_occupancy()` (C4, not here).
`Run::undead_stage` runs exactly these, in this order, with one `sim.rng` generator taken from
the state and put back (`tools/phase3/rng_streams_native.tsv`, `tick.undead`, lists every draw).

`zombies.step`, for the dead alive outdoors and not contained:

1. **Hearing.** Interest decays (`interest_decay_per_tick`). Each samples the sound field at its
   cell. It turns to a sound louder than `hear_threshold` and than 1.05 times its interest unless
   it is chasing someone; a lurker waits for 4 times the threshold. One already pressing on the
   sound's own building just keeps its interest up. New hearers get `normal(0, 22)` jitter on the
   target and remember the lure (kind, place, tick, building). At night the quiet idle and
   drifting look to the light field (jitter `normal(0, 15)`, interest half the light). Last of all
   the calm ones follow a crowd's moan if it is not their own crowd's (`moan_ignore_m`, or half the
   moan's range); a moan sets no lure and no hope.
2. **Sight.** The visible (on foot outdoors, not on a boat, not commuting; or in a car under 3 m/s)
   are put in a KD-tree; only the dead in the 3x3 sound cells around someone are candidates. With
   stealth (on for these configs) each looks at its nearest four within 1.5 times sight: careful
   people are noticed only nearer in, with a draw between half the reach and the reach; a cell with
   12 or more of the dead sees anyone. Pursuers then track (lost beyond 3 times day sight), go to
   the building their quarry went into, or walk to where it was last seen.
3. **Movement.** Seekers and pursuers walk (`shamble_mps`, `pursue_mps`) at their gait (fresh
   burst, rot down to the floor, runners and brutes, crawlers) straight at the target, slowed in
   deep water (`water_pace`; they do not drown). Arrivals at a building press on it (a bunker's
   parent instead) and stand at its walls (walls on); others stop idle and are pushed off roofs.
   Drifters drift on their heading.
4. **Flocking.** Idle dead join moving neighbours (3x3 counts and mean headings), every sixth tick
   with cohesion on they turn toward denser crowds, the long-unfed and restless wander off (less as
   they rot), drifters align and stop.
5. **Inside.** The dead inside an occupied building climb a floor toward the nearest occupied
   floor (`climb_floor_prob`); in an empty open one, a loud sound outside (twice the threshold)
   draws a quarter of them out, and a few wander out anyway.
6. **Scent.** Every sixth tick, the idle or drifting within `scent_m` of an occupied building may
   smell it (`scent_prob` times vigor) and go to the door; the building's scent tick is recorded.

Then the **wall sweep** (hourly, at tick % 12 == 9, walls on): the idle and pressing dead that
moved since their last sweep, and people stopped on foot outdoors (not at the building they are
entering), are moved to the nearest wall. **Specials**: every `howl_every_ticks`, a howler that is
chasing, pressing or inside with people howls (sound, a remembered noise, the log at its 1st, 12th
and 48th howl). **The recount**: the dead per building, and outdoors per sound cell with its 3x3
(`z_cnt3`), 7x7 (`z_near`) and 17x17 (`z_far`) sums. **Buildings**: pressure per building; push
(vigor times `push_strength`, a brute 8 times); a building is active if it made a noise in the last
6 ticks, or is occupied and noisy in the last 24 or smelled in the last 36; at a silent building
gone stale (36 ticks) each presser gives up with chance 0.08; active unbroken barricades take
damage, and at zero the **breach**: the door open, the dogs gone, a breach sound, the log (with the
horde at the door and what drew it), fear +4 and a decision now for everyone inside, the shock of
it (mood), and perhaps someone holding the door (sacrifice, nerve, bitten; trust and maybe bonds
for the others); a brute at the door gets the credit. Breached, occupied, not held: up to
`enter_rate_per_tick` per building go in. **Hordes** (every 36 ticks): the outdoor dead on a
250 m grid, 8-connected cells of 3 or more, crowds of 30 or more kept, ids carried by membership,
new hordes of 60 or more announced at their second count (formed or split), grown past milestones,
moved 2 km, at a siege, merged or dispersed.

### Clock reads and ownership

Every read in this stage is of the clock as it stands (`sim.tick`, `is_night`, `ticks_per_day`,
`dt_s`, `dt_min`): it is fixed for the whole stage. The stage writes the dead (`sim.Z`), building
pressure, hit points, the breached and open flags, the hold and the door holder, dogs on a breach,
counters, the sound field (howls, breaches), the remembered noises, the dead's recount arrays,
specials' records, hordes, trust and bonds, and, for people, only what a breach does (fear,
decide now, shock, the holder's action) and what the sweep does (position). The occupancy
(`b_occ`) and the people index are **as they were before the living move**: the stage reads them
and never recounts them (that is `_recount_occupancy`, the first line after it).

## 2. Roadmap 3C: one of the undead, from stimulus to a broken door

`story` scenario on the small county (collapse mode, the grid down at tick 0, Friday 20:00, no
dogs), six of the dead about 560 m east of the seat's first generator house, followed with
`zsim step ... --through undead --trace-zombie 0`:

- **Tick 0 (20:00).** The first thing zombie 0 senses is not the generator but a lit house
  nearby: building 558 (3 inside, barricade 60 hp, holding 10). The
  light field wins (`lure: house_light, t 0, b 558`); it walks there in the same tick, arrives and
  presses (interest 0.15). With another of the six it puts 2 on the door.
- **Ticks 0-78.** Two pressing wear 558 down by about 0.5 hp a tick: 59.5 at tick 0, 22.9 at tick
  72. The three inside are **not** aware: nothing in this stage tells them (fear 0, shock 0, no
  decision); only perception (a later stage) can. Zombie 0's interest fades (0.15 to 0.05) but the
  lit, occupied house keeps it active and the dead keep pressing.
- **Tick 78 (02:30).** Next door, three of the other five break building 1244 (`breach`, pressure 3,
  occupants 182-186, "a house in Ashford"). Everyone inside gets fear 4, shock 2 and a decision now;
  still nobody is told anything they did not see (aware stays false).
- **Tick 79.** The breach is a sound (`sound.breach`). Zombie 0 hears it over its faded interest,
  leaves 558 and walks to 1244 (`lure: breach, t 79, b 1244`). At 558 the pressure falls to 0: the
  danger there stops at 19.9 hp. **Tick 80:** zombie 0 goes inside 1244 (5 of the dead inside by
  tick 81; it stays on floor 0, where the people are).

So one sensory stimulus (a light), then another (a breach), each changes where the agent is and
what it does, and the danger at one occupied building (558: pressure 2 then 0, 40 hp lost) follows
from that and nothing else. Both engines produce this exactly. Replay: section 7.

## 3. Controlled comparisons

As in C1 and C2: `zsim start` builds the native start, `c1_python.py --ticks 0 --patch ...`
writes the patched input once (nobody has turned at tick 0, so the dead are placed by patches), and
both engines run the world, field and undead stages on it (`--through undead`); `compare_state`
compares the results field by field, events included.

Scenario (ticks) | Input | What it exercises
---|---|---
silence (24) | 40 dead scattered; everyone asleep, no dogs | nothing to hear or see: no lure is set, no chase, no breach (control)
lures (24) | dark town (generators, floodlights), 160 dead over 6 km, a crowd of 45 | competing sound, light and moan; generator lures; moan followers
pursuit (6) | by day, someone on foot with 6 dead 8-30 m off | sight with stealth, pursuit, tracking
press_breach (6) | 40 at a house's door (a brute among them), 1 hp left | breach at tick 0, the brute's credit, entry capped at 25, the held door
pressure (12) | 15 at an active house that holds, 15 at a silent empty one | damage without a breach; the stale drop draws
howler (13) | a howler pressing at an occupied house | howls at ticks 0, 6, 12; the first logged
inside (24) | 4 inside a house whose people are upstairs; 30 in an empty open building in a dark town | climbing; walking out to a loud sound
scent (13) | 30 by occupied houses, by day, all asleep, no dogs | the scent check at ticks 0, 6, 12; `b_scent_tick` created
hordes (73) | 150 dead around an occupied house, 40 at its walls for good | a crowd at tick 0, `horde_formed` and `horde_siege` at 36, `horde_grew`
story (96) | section 2 (its checks apply on the small county only) | one agent from stimulus to movement to danger
znear (3), znear_gone (12) | one dead two sound cells east of a dog's house, walking away | the alias at tick 0, the first recount, dogs at tick 1 and the barking ending
walls8, walls9, walls10 (9, 10, 11; East) | 30 dead on roofs, 3 people stopped on roofs | the sweep exactly at tick 9, not 8; the swept record
sparse (37), crowded (37) | 1,000 scattered; 8,000 within 1.5 km of town | cost; hordes on the first count

Scenario checks beyond matching Python: after any undead stage `z_near` is no longer `z_cnt3`; the
silence control sets no lure and starts no chase; lures include a generator; the breach happens,
and someone gets in unless the door was held to the end; the active house loses hit points and
the silent one is given up on; someone climbs; the scent is recorded; dogs first warn at tick 1,
never 0, and after `znear_gone` nobody is within 7x7 of the dog; before the sweep (walls8) the
dead are still on roofs and there is no sweep record, and after it every one still inside a
footprint was swept where it stands (the overlap limit, section 6).

The pytest suite (`tests/test_phase3_c3.py`) runs the small-county scenarios and the East sweep at
ticks 8 and 9, and adds:

- **The alias and its end, across a save.** At tick 0 `z_near is z_cnt3` and `z_far is z_cnt3`.
  One undead stage later they are arrays of their own, saved as such; at the dog's cell `z_cnt3`
  is 0 while `z_near` and `z_far` are 1; `z_cnt3 <= z_near <= z_far` everywhere. Resumed in Rust and
  in Python from that save, two more ticks equal one uninterrupted run exactly, and the dogs warn at
  tick 1, not 0. A file saved after the field stage only still has the alias (no `sim.z_near`).
- **The roadblock reads z_near.** After the alert (tick 6), 13 dead are placed two cells from a
  post: outside its 3x3, inside its 7x7. Tick 7's world stage reads the old counts (no overrun);
  its undead stage recounts (`z_cnt3 <= 12 < z_near`); after a save, tick 8's world stage overruns
  the roadblock in Rust and Python alike. C1 read `z_cnt3` there, right only while the two were one
  array: it would never have fired. Fixed in `tick/world.rs` (it now reads `tick::z_near`).
- A save mid-horde (tick 20, between the first count and the announcement) resumes exactly in both
  engines; two runs of the crowded case are byte for byte the same.

The Rust unit test `small_int_sets_iterate_as_cpython` checks the CPython set order the climb uses
(section 6).

### Results

| Map | Scenarios | Events | Python run (s, max) | Rust undead stage per tick (ms) | Peak RSS of `zsim step` (MiB) |
|---|---|---|---|---|---|
| small | 14/14 | 13,640 | 1.2 | 0.41 to 1.65 | 91 |
| East | 17/17 | 7,147 | 1.1 | 0.54 to 2.22 | 113 |
| Navarro | 13/13 | 14,780 | 3.3 | 3.87 to 6.81 | 501 |
| Navarro seed 2 | 4/4 | 8,750 | 3.6 | 3.64 to 6.34 | 501 |
| Navarro seed 7 | 4/4 | 8,491 | 3.3 | 3.67 to 5.81 | 501 |

Every one of the 52 is identical, field for field and event for event (`compare_state`
IDENTICAL). **First difference: none.** Seeds 2 and 7 ran lures, press_breach, hordes and crowded;
there the per-scenario expectations (written for the default seed's town) are not applied, only
the exact match: on both seeds the hordes patch played out differently (the crowd broke into six
houses before its second count, so no horde was announced), the same in both engines.

### Cost: sparse and crowded, by number of the dead

`tools/phase3/c3_perf.py`, 72 ticks each, milliseconds per tick per stage (the field stage and
the world stage are C1 and C2's, shown for scale), peak RSS of the whole `zsim step` process:

| Map | Layout | Dead | Undead | Fields | World | Peak RSS (MiB) |
|---|---|---|---|---|---|---|
| small | sparse | 1,000 | 0.76 | 1.84 | 0.04 | 85 |
| small | crowded | 1,000 | 0.57 | 1.46 | 0.03 | 91 |
| small | sparse | 8,000 | 2.22 | 1.96 | 0.05 | 97 |
| small | crowded | 8,000 | 1.60 | 1.62 | 0.05 | 92 |
| small | sparse | 10,000 | 2.66 | 1.97 | 0.05 | 97 |
| small | crowded | 10,000 | 1.93 | 1.65 | 0.05 | 83 |
| East | sparse | 1,000 | 0.98 | 1.93 | 0.04 | 114 |
| East | crowded | 1,000 | 0.85 | 1.56 | 0.04 | 102 |
| East | sparse | 8,000 | 2.53 | 2.00 | 0.05 | 109 |
| East | crowded | 8,000 | 2.13 | 1.47 | 0.05 | 102 |
| East | sparse | 8,922 | 3.28 | 2.29 | 0.07 | 110 |
| East | crowded | 8,922 | 2.52 | 1.74 | 0.06 | 102 |
| Navarro | sparse | 1,000 | 4.14 | 9.34 | 0.15 | 501 |
| Navarro | crowded | 1,000 | 4.32 | 10.07 | 0.16 | 500 |
| Navarro | sparse | 8,000 | 8.64 | 13.59 | 0.21 | 525 |
| Navarro | crowded | 8,000 | 5.26 | 9.20 | 0.17 | 501 |
| Navarro | sparse | 25,000 | 17.49 | 18.05 | 0.27 | 547 |
| Navarro | crowded | 25,000 | 9.30 | 11.49 | 0.24 | 501 |
| Navarro | sparse | 57,200 | 31.63 | 18.69 | 0.38 | 550 |
| Navarro | crowded | 57,200 | 16.48 | 12.87 | 0.33 | 503 |

The queries are local: a KD-tree of the visible people per tick, the building tree (rebuilt only
when buildings are added), the walls' tree, 3x3 cell lookups for sight and flocking, summed-area
tables for the neighbourhood sums. Iteration is in slot order everywhere the engine's is, so
results do not depend on hash order. A fixed cost remains on a big map: the full recount writes
three 493,000-cell arrays a tick (Navarro's sound grid); writing it as one integer summed-area
table cut the Navarro stage at 1,000 dead from 8.5 to 4.1 ms a tick. Sparse costs more than
crowded at the same count: scattered dead touch more cells, more of them are near the living
(sight, scent, dogs) and many more lures are set (24,866 events against 2,462 at 8,000). Peak RSS
is the whole process, which reads and writes the full snapshot (Navarro's start alone is ~500 MiB
through the CLI round trip, as in C2); the stage itself adds up to ~50 MiB at 57,200 scattered
dead. Adaptive fidelity and regional simulation are not in this PR.

## 4. One more intentional difference in the reference harness

numpy's SIMD transcendental functions are not correctly rounded and differ by CPU. In C2 that was
float32 power (the field falloff). In this stage: `np.exp` on float64 (the fresh burst in gait and
vigor; on this AVX-512 machine it differs from the C library's `exp` in ~5% of inputs),
`np.arctan2` on float32 (flocking and cohesion headings; up to 3 ulp off here), and `np.power` on
float32 (the rot's damping of restlessness). The first run of `lures` differed from Rust in exactly
one zombie's heading (`hx`, `hy`, 3 ulp) because of `arctan2`. The harness now gives `zombies.py` a
numpy whose `exp` (float64) comes from the C library and whose float32 `arctan2` and `power` are
taken in float64 and rounded once, as Rust computes them (`c1_python._LibmNumpy`). With it every
comparison is exact. As in C2, agreement is shown on the platforms tested, not assumed elsewhere:
the C library's `exp` and `atan2` are very nearly but not provably correctly rounded everywhere.

## 5. Snapshot schema

- **`sim.z_near`, `sim.z_far`**: until the first full recount they are the very array `z_cnt3`
  (C1's watch item). They are now `stored cond:recounted nd<f4,1>`: absent from a snapshot while
  still the alias (the reader restores the alias: `export_state.ALIAS_UNTIL_RECOUNT`; Rust's
  `Option`, read through `tick::z_near`/`z_far`), stored once they are arrays of their own. The
  consumers ported so far (dogs, the roadblock) read them through the accessor; the 3x3 consumers
  (utilities, and later stealth, combat, watch) keep reading `z_cnt3`, so each keeps its own count.
- **`sim.b_scent_tick`** (`cond:lazy nd<i8,1> [sim.world.n_b]`): created by the first scent check.
- **`sim._swept`** (`cond:lazy tuple<nd<f4,1>,nd<f4,1>>`): created by the first wall sweep (walls
  on). Both were missing from the inventory: no tick-zero file could hold them.
- Schema hash `9e265eed...`. Files written under C2's (`0777d585...`) and pre-C2's (`86218afc...`)
  are still read (`tickzero.PREVIOUS_HASHES`, now recording both the fields added since and the
  fields that were aliases); `check_previous` proves each earlier hash is this inventory changed
  back. A file with an earlier hash that holds a field that schema could not hold is refused. Files
  are always written with the current hash. `test_c2_files_are_read_and_resume_intact` resumes a C2
  file in both engines through the undead stage.

## 6. Ported as is, and watch items

- **Suspected Python bug (ported bug for bug, for Preston's decision).** In `buildings_step` the
  entry candidates are chosen by the target each presser had at the start (`tb`), after the stale
  drop has reset some of them to idle with `tb = -1`. A building that is stale (silent for 36 ticks)
  but breached, occupied and not held can then send a dropped zombie "in" with `b = -1`, state
  INSIDE, at the last building's coordinates. It needs a breached building to go silent while
  people are still inside; it did not happen in any scenario. The fix would be one line (`cand =
  press[emask[Z.tb[press]] & (Z.state[press] == Z_PRESS)]`); it changes behaviour, so it waits.
- **Hordes' claim order.** Within a crowd, prior hordes are tried by member count with numpy's
  unstable `argsort(-counts)`; ties (two prior hordes with exactly as many members in one crowd)
  have no promised order in numpy. Rust breaks them by the lower horde id; numpy's small-array sort
  does the same here. If they ever differ, it is in which id a merged crowd keeps.
- **The climb's set order.** `min(occupied_floors, key=...)` takes the first nearest floor in the
  set's iteration order, which for small ints is not always ascending (`{3, 9}` iterates 9, 3). Rust
  rebuilds CPython's order (`py_int_set`); floors never go negative.
- **Overlapping footprints.** `push_out` moves a point out of up to three nearby footprints in
  turn; out of one and into an overlapping one, it stays there (one of 30 on East). The sweep's
  record still marks it swept, so it is not pushed again until it moves. Same in both engines.
- **`describe_place`** uses `math.hypot` in Python and `f64::hypot` (libm) in Rust: equal on all
  inputs seen; a 1-ulp difference could only flip a distance at an exact boundary.
- The people index (`_pidx`) and occupancy are read as they stood before the living move; when
  `_recount_occupancy` is ported (next), it must run right after this stage.
- `sim.rng` now carries the world, field and undead stages' draws in step order; each later stage
  must keep its place.

## 7. Replay

```
cd rust && cargo build --release && cd ..
OPENBLAS_NUM_THREADS=1 python tools/phase3/c3_scenarios.py --out /tmp/c3 --map small     # or east, navarro
OPENBLAS_NUM_THREADS=1 python tools/phase3/c3_scenarios.py --out /tmp/c3 --map navarro --seed 2 \
    --only lures,press_breach,hordes,crowded
OPENBLAS_NUM_THREADS=1 python tools/phase3/c3_perf.py --out /tmp/c3perf --map navarro --counts 1000,8000,25000,max
# the story (section 2), after the small run above
rust/target/release/zsim step /tmp/c3/small-story-input.zsfx --ticks 96 --through undead \
    --trace-zombie 0 --quiet
OPENBLAS_NUM_THREADS=1 ZSIM_REQUIRED=1 python -m pytest -q tests/test_phase3_c3.py
```

Each scenario's command line is also in the JSON tables (`replay`), and each cost row's in the
cost tables.

## 8. Not in C3

`_recount_occupancy` and everything after it in the step: perception, knowledge, refuges,
routines and decisions, the living's movement, traffic, combat, the rest of the day's outcomes, UI
and broader persistence. Adaptive fidelity and regional simulation.
