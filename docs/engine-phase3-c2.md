# Phase 3 C2: the sound, light and moan fields

C2 ports the second stage of a tick: from field emission (`_emit`) through the moan build, on top
of the C1 world stage. It stops immediately before `zombies.step`. The stage gathers this tick's
sounds and lights (engines, talking, house lights, dogs, generators, floodlights) and builds the
three fields that the dead and the living read later in the step: sound, light, and the crowds'
moans. It also ports the dog's warning, which wakes and alerts the people inside a house and
forms family groups. Zombies, perception, decisions, movement, UI and persistence are later
stages and are not touched.

Result: on controlled inputs the Rust stage and the Python reference reach the **same state,
field for field, with the same events and the same generator state**, in all 11 scenarios on
the small county, East Navarro and Navarro, and in 5 scenarios on Navarro seeds 2 and 7 (43 of 43).
The one difference is explained and bounded: a field cell's loudness may differ by one float32
ulp (section 4). The lit cells and the winning source in every cell are identical.

| | |
|---|---|
| Rust | `rust/sim-core/src/tick/` (`emit.rs` `_emit` and the dog warning, `field.rs` `Field`, `moans.rs` `build_moans`, `mod.rs` harness, `fields_stage`, `sound_trace`); `zsim step --through fields [--trace-person P]` |
| Python reference harness | `tools/phase3/c1_python.py --through fields` |
| Scenarios and comparison | `tools/phase3/c2_scenarios.py`; pytest `tests/test_phase3_c2.py` (CI tickzero job) |
| Rust tests | `rust/sim-core/tests/fields.rs` (9) |
| Snapshot schema | two new conditional fields, `sim.b_dog_logged` and `sim.social.joined` (section 5) |
| Outputs | project files `engine-phase3/c2/` (per-map tables, stage reports, the 3C trace) |

## 1. The stage, traced

`zombiesim/sim.py` `Sim.step`, lines 350 to 357, after `_world_events`:

| # | Python | Rust |
|---|---|---|
| 2a | `self._emit()` | `emit::emit` |
| 2b | `self.sound.build()` | `field::build(sound)` |
| 2c | night (`hour >= 19 or hour < 6.5`): `self.light.build()`; by day: `light.clear_emitters()` then `light.build()` | the same; by day the build clears the cells stamped last time and stamps nothing |
| 2d | `zombies.build_moans(self)` | `moans::build_moans` |
| 3 | `zombies.step(self)` | **not ported**: the boundary |

The clock does not move during the stage: `tick`, `minute_of_day`, `hour` and `is_night` read the
same values that the world stage read. `Run::fields_stage` refuses to run unless the world stage
ran first in the same tick, and records the stages that actually ran (`stages`). A harness snapshot
keeps the cumulative partial-tick count (C1's provenance field), so a resumed run's count is the
sum of its parts.

`_emit`, in order:

1. `traffic.emit_engines()`: idle cars with no driver burn fuel and, one emitter per occupied sound
   cell, idle loudly; air horns sound.
2. `pending_lures` is cleared (its loop in Python does nothing: tin cans emit their own sound in `actions`).
3. Talking: a building with two or more people awake, not keeping quiet, not a bunker. The range
   grows with the room (`r + 4 * mean(sqrt(n))`, numpy's pairwise sum, ported as such), so does the
   loudness (`min(0.7, loud * (1 + 0.12 sqrt(n)))`); `b_noise_tick` marks the house.
4. House lights at night: someone awake inside and either power, a running generator, or
   `sim.rng.random(n_b) < 0.5` (a candle or a flashlight). **This draws `sim.rng`.**
5. Dogs: a building with a dog and the dead nearby (`z_near`). A keeper quiets the dog;
   otherwise it barks (`sim.rng.random(len(dogs))`, **a draw**), and `b_dog_tick` records it.
   A fresh warning (none in the last 72 ticks) wakes the people inside, makes them aware
   (`_make_aware(i, "dog")`), forms family groups, and logs `dog_warning` at most once a week per
   building (`b_dog_logged`).
6. `util.emit()`: the water plant's generator when the plant runs on it.
7. Buildings' generators where the power is out: a kind-2 generator runs its scheduled test
   (`minute_of_day % 240 < 30`); others run while someone is home and the house is not keeping
   quiet. Each burns `dt/60` of fuel, logs `generator_dry` (with the building's label) when it runs
   out, and lights its floodlight at night.

`Field.build` (`zombiesim/sound.py`): emitters are grouped by range in first-seen order (single
emitters first, by their float32 range, then batches); a range under three quarters of a cell
reaches only its own cell (`fall = max(0.15, 1 - cell/2/max(r, 1))`); otherwise a cached disk of
cell offsets (`d <= ceil(r/cell)*cell + 1e-6`) with `fall = clip(1 - d/r, 0, 1) ** falloff`.
Levels go into the cells with `np.maximum.at`; the winner in a cell is the **last** stamp whose
level is within 1e-7 of the cell's maximum, so a tie goes to the later emitter. A rebuild first
zeroes the level and source building of the cells stamped last time (`_touched`); the source
position and kind there stay as they were (nothing reads them where the level is zero). The
emitters are cleared, so a sound emitted later in a tick (a shout, a breach, a car alarm) is built
in the next tick's field together with that tick's own `_emit`.

`build_moans` (every third tick; the field stands in between): the dead outdoors are counted per
500 m block, each weighted by how fresh their last sign of the living is
(`exp(-days / hope_days)`); a block that holds at least `moan_min_crowd` and is a local peak among
its neighbours moans from the crowd's centre. The range and loudness grow with the crowd summed over
the 3x3 blocks, so a crowd straddling a block edge is still one crowd; the kind slot carries the
range in tens of metres.

### Clock reads and ownership

| State | Written by (C2) | Read next by |
|---|---|---|
| `sound` level, sx, sy, sb, kind, `_touched`, `_offsets`, `recorded` | `build` | `zombies.step` (`sound.sample`: the dead turn toward the loudest), `_perceive` (residents hear), combat, watch, supplies; viewer frames (`recorded`) |
| `light` (same fields) | night build / day clear and build | `zombies.step` (the dead see lights at night) |
| `moan` (same fields) | `build_moans` every third tick | `zombies.step` (a moan pulls only when nothing else is heard) |
| emitters of all three fields | cleared by `build` | filled again by later stages (shouts, breaches, alarms) for the next tick |
| `b_noise_tick` | talking, generators | `zombies` and `ai` (a house that made noise lately) |
| `b_dog_tick`, `b_dog_logged` | dogs | dogs (next tick: 72-tick freshness, weekly log) |
| `b_gen_on`, `world.b.gen_fuel` | generators | social (a group's radio), lights next tick, interiors |
| residents' `aware`, `aware_tick`, `decide_now`, `saw`, `fear`, `heard_evac`, `cordon_heard`, `action` (routine to stay), knowledge level; groups | the dog warning | `_perceive`, `know.tick`, `_decide` (same tick) |
| `social.groups`, `next_gid`, `social.joined` | `_family_group` | `_decide`, `_social` (same tick) |
| `_pidx` (people by building) | built on first use | later stages in the tick |
| `sim.rng` | house lights at night, dogs | about thirty later modules in step order (B2 finding) |
| fuel of idle cars, air horns | `emit_engines` | `traffic.step` (same tick) |

Visibility: the fields are physical facts about the tick, not knowledge. Nothing in C2 decides what a
resident hears, except the dog's warning, which Python applies here and which reaches only the
people inside the dog's house, from something that happens in front of them.

## 2. Roadmap 3C: one sound, traced to a resident's cell

`zsim step IN.zsfx --ticks 1 --through fields --trace-person 17` (small county, `generators_full`
input: the grid down at tick 0, Friday 20:00). Resident 17 is at home in building 69, awake and not
yet aware of the outbreak, in sound cell 28420.

| Source | Building | Distance | Range | Level in the cell |
|---|---|---|---|---|
| generator | 1 | 215 m | 400 m | **0.3117 (the winner)** |
| generator | 3 | 188 m | 400 m | 0.3117 |
| generator | 0 | 194 m | 400 m | 0.3117 |
| talking | 69 (their own house) | 5 m | 37 m | 0.0783 |
| talking | 1487 (next door) | 47 m | 37 m | 0.0526 |

Three neighbours' generators, started when the grid went down, reach the cell at the same
level: their emitters sit in the same 100 m cell, so the stamp uses the same cell distance
(223.6 m: `0.6 * (1 - 223.6/400) ** 0.8`). The tie goes to the last emitter stamped, building 1,
so a listener in this cell that follows the loudest sound walks toward building 1's generator. The
family's own talk and the neighbours' talk are in the cell but far quieter. The field stops at
"what reaches the cell": whether resident 17 notices it is `_perceive`'s work, later in the step,
as is any knowledge or decision it leads to. The full trace is
`engine-phase3/c2/trace-3c-small-person17.json`.

## 3. Controlled comparisons

As in C1: `zsim start` builds the native start, `c1_python.py --ticks 0 --patch ...` writes the
patched input once, and both engines run the world and field stages on it (`--through fields`).
`c2_scenarios.field_check` compares the results field by field (header events included).

Scenario (ticks) | Input | What it exercises
---|---|---
default (48) | Friday 20:00 to midnight | talking, house lights (with the `sim.rng` draw)
day (48) | `run.start_hour=10` | by day the light field is cleared and built empty
dusk (12) | `run.start_hour=18.5` | night begins at tick 6: the lights come on
dawn (12) | `run.start_hour=6` | night ends at tick 6: the light field empties
step10 (48) | `run.tick_minutes=10` | the generators' fuel rate and the clock at another tick length
silence (24) | everyone asleep | no talking, no house lights; only generators can still be heard
generators (24) | collapse mode, the grid down at 0, low fuel | generators during a power failure; 278 run dry on small, with labels
generators_full (48) | the same with full tanks | generators and floodlights all night; overlapping sources at equal levels
moans (12) | three crowds of the dead: 40 in town, 25 at the map's corner, 30 straddling a block edge | moans every third tick, map edges, the crowd across a boundary counted once
dogs (6) | the dead near every dog | barking, the warning, family groups, the weekly log
overlap (12) | all of it on one dark night | generators, floodlights, dogs, talking, moans together

Scenario checks beyond matching Python: the light field is empty by day and lit at night; dusk
and dawn switch at tick 6; silence leaves only generators; the moan field changes only at ticks
divisible by three, starting at 0. The Rust tests (`tests/fields.rs`) cover the field rules
directly (ties, short ranges, carryover of later emitters, clipping at the map corner, an empty
build), the stage order and its record, a repeatable Friday night with its `sim.rng` draw, the
generators during a power failure, moans fading as hope fades, the weekly dog log with the new
fields surviving a save, and a save and resume across dusk that ends exactly where an
uninterrupted run does.

### Results

| Map | Scenarios | Events | Start (s) | Python run (s, max) | Rust field stage per tick (ms) | Rust world stage per tick (ms) | Peak RSS of `zsim step` (MiB) |
|---|---|---|---|---|---|---|---|
| small | 11/11 | 8,819 | 0.5 | 0.9 | 0.18 (silence) to 4.6 (dogs) | 0.02 to 0.05 | 85 |
| East | 11/11 | 8,645 | 0.8 | 0.9 | 0.31 to 4.6 | 0.03 to 0.05 | 110 |
| Navarro | 11/11 | 51,257 | 4.3 | 3.9 | 2.0 (silence) to 63 (dogs) | 0.15 to 0.23 | 514 |
| Navarro seed 2 | 5/5 | 51,817 | 4.3 | 4.0 | 7.0 to 66 | 0.14 to 0.42 | 511 |
| Navarro seed 7 | 5/5 | 51,925 | 4.2 | 4.4 | 7.7 to 58 | 0.17 to 0.29 | 512 |

Seeds 2 and 7 ran default, generators, dogs, moans and overlap. Typical Navarro nights cost 10 to
16 ms a tick in the field stage. The dogs scenario is the worst case by design: every dog in the
county barks at once and about 10,000 people are woken and grouped in the first tick. Peak RSS is
the whole `zsim step` process, which reads and writes the full snapshot; the stage itself adds
little to the state it reads. Identical without exception: day, dawn and silence on small and
East; every event list, every generator state, the lit cells and the winners everywhere. The
first and only differences are the one-ulp levels below.

## 4. The one difference: numpy's float32 power

numpy computes `(1 - d/r) ** falloff` on float32 arrays with a SIMD power routine that is not
correctly rounded; it sometimes lands one ulp from the true result. Rust computes the base in float32
(as numpy does), takes the power in float64 and rounds once to float32, which is the correctly
rounded value. `test_the_only_level_difference_is_numpys_float32_power` shows the mechanism on
every stencil the fields use: the two never differ by more than one ulp. Downstream, a field cell
then differs by at most one ulp, and `field_check` allows exactly that and nothing else: the same
lit cells, the same winning source (position, building, kind), every other field identical. No
tolerance applies anywhere else. Why this is fine: a level is compared with thresholds like
`hear_threshold = 0.05`; a 6e-8 change crosses one only if a level sits on the threshold to the last
bit, and then the outcome depends on the CPU's SIMD width in Python too (B2's finding). Rust's answer
is the same on every platform.

## 5. Snapshot schema: two new fields

The dog warning keeps two pieces of state that Python creates lazily and the tick-zero schema did not
have. Preston chose to add them so that save and resume stay exact:

- `sim.b_dog_logged` (`cond:lazy`, dict building id to tick): the last tick each building's warning
  was logged, for the once-a-week log. Created, as in Python, the first time a warning wakes anyone.
- `sim.social.joined` (`cond:lazy`, dict person to tick): when each person joined a group.

Both are `None` at tick zero, so a tick-zero state is unchanged, but the schema hash changes, and
older snapshots (none are in git) are refused on read with the usual schema error. Regenerate them
with `zsim start`.

## 6. Watch items (no difference today)

- `sim.z_near` is an alias of `z_cnt3` only while nothing reassigns it (C1 note). The dogs scenario
  patches `z_cnt3` in place so both names follow; when zombies are ported, check the aliasing again.
- `sim.rng` is now drawn natively in step order (`tools/phase3/rng_streams_native.tsv`,
  `tick.fields`). Each later stage that draws it must keep its place in the order.
- `_pidx` is built on first use and stored; when it is built it resets `_recent`, as Python does.
- The equal-level tie in section 2 is resolved by stamping order. Emitter order is therefore part of
  the behaviour: `_emit` must keep its order (engines, talking, lights, dogs, plant, generators).

## 7. Replay

```
cd rust && cargo build --release && cd ..
OPENBLAS_NUM_THREADS=1 python tools/phase3/c2_scenarios.py --out /tmp/c2 --map small      # or east, navarro
OPENBLAS_NUM_THREADS=1 python tools/phase3/c2_scenarios.py --out /tmp/c2 --map navarro --seed 2 \
    --only default,generators,dogs,moans,overlap
rust/target/release/zsim step /tmp/c2/small-generators_full-input.zsfx --ticks 1 --through fields \
    --trace-person 17 --quiet
OPENBLAS_NUM_THREADS=1 ZSIM_REQUIRED=1 python -m pytest -q tests/test_phase3_c2.py
```

Each scenario's command line is also in the JSON tables (`replay`).

## 8. Not in C2

`zombies.step` and everything after it in the step: the dead hearing and following, perception,
decisions, movement, traffic, UI and persistence. Hearing is the next consumer of these fields.
