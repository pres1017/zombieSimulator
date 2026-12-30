# Phase 3 C1: the clock and world updates

C1 ports the first stage of a tick, from the start of `Sim.step` up to the boundary immediately
before field emission (`_emit`), onto the native state that B3c builds. It covers the
utilities (the grid, the water plant, the rest of Texas), the radio station, the reports and the
official alert, the sheriff's roadblock posts, the cordon, panic decay and a roadblock overrun.
Fields, zombies, residents' perception and decisions, movement, traffic, UI and persistence are
later stages and are not touched.

Result: on controlled inputs the Rust stage and the Python reference produce the **same state,
field for field, events included**, in all 17 scenarios on the small county, East Navarro and
Navarro, and in 3 scenarios on Navarro seeds 2 and 7 (57 of 57). No difference needed explaining.

| | |
|---|---|
| Rust | `rust/sim-core/src/tick/` (`mod.rs` harness, `world.rs` `_world_events`, `utilities.rs` `Utilities.tick`, `cfg.rs` config view); `zsim step` |
| Python reference harness | `tools/phase3/c1_python.py` |
| Scenarios and comparison | `tools/phase3/c1_scenarios.py`; pytest `tests/test_phase3_c1.py` (CI tickzero job; the comparison with Python only with `ZSIM_PARITY=1`) |
| Rust tests | `rust/sim-core/tests/tick.rs` (11) |
| Outputs | project files `engine-phase3/c1/` (per-map tables, per-scenario reports with stage changes) |

## 1. `Sim.step`, traced

`zombiesim/sim.py` `Sim.step` (pinned engine, identical on `simulation` and `simulation-mobile`):

| # | Line(s) | Stage | C1 |
|---|---|---|---|
| 0 | `drowned_this_tick = []`, `_vis = None` | per-tick scratch reset | ported (`_vis` is a cache, not state) |
| 1 | `_world_events()` | clock-driven world | **ported** |
| 2 | `_emit()`, `sound.build()`, `light.build()` (night: `hour >= 19 or < 6.5`), `build_moans` | fields | no: the boundary |
| 3 | `zombies.step`, `sweep_walls` (tick % 12 == 9), `specials.step`, `_recount_zombies`, `buildings_step`, `hordes.step` | the dead | no |
| 4 | `_recount_occupancy`, `_perceive`, `know.tick`, `refuge.tick`, `_routine`, `_decide`, `tick_walkers`, `_look_ahead`, `traffic.step`, `tick_ongoing`, `_rescuers` | the living | no |
| 5 | `_recount_occupancy`, `_recount_zombies(full=False)`, `watch.step`, `encounters`, `_turning`, `evacuation.step`, `_needs`, `_social`, drowned log, `interiors.tick`, `snap.maybe`, `_live` | consequences, output | no |
| end | `tick += 1`; `_record_day()` when `tick % ticks_per_day == 0` | clock | ported: `close_partial_tick` (no `_record_day`) |

`_world_events` in order: `util.tick()`; the radio station falls silent at `radio_off_tick`;
while there is no alert, count the infected and the dead the dead made (`bad`) and the 911
witnesses, schedule the alert `int(alert_delay_hours*60/dt)` ticks out and log `reports`, then at
the due tick set `alert_tick`, `panic_level = 1`, log `alert`, place the posts
(`_setup_roadblocks`) and schedule the cordon (`int(cordon_delay_hours*60/dt)` later, lifted
`int(cordon_days*ticks_per_day)` after that); start/lift the cordon at those ticks; `panic_level
*= 0.999`; overrun a post whose cell has more than 12 of the dead nearby.

`Utilities.tick`: hourly work when `tick % tph == 0` (collapse mode: the fixed power timer; model
mode: `_outside` stress and phases and the grid's fate, `_zombies_per_feeder`, `_faults` with
storms, `_repairs`, `_rolling` evening blackouts), then `b_power` from the grid and feeders,
`_plant` (operators quitting daily after the alert, outside staff, fuel deliveries, the collapse
water timer, plant on/off, tower storage, water out/back) and the daily record on a day boundary;
every tick the generator burns fuel while the plant runs on it.

### Clock reads and ownership

The world stage reads the clock as `tick` (the tick being run, not yet advanced), `minute =
start_min + tick*dt`, `hour` and `day` from it. Every write below happens before field emission
in the same tick.

| State | Written by (C1) | When | Read next by (later stage, same tick unless noted) |
|---|---|---|---|
| `util.b_power` (buildings with power) | `_hourly` | each hour | `_emit` lights (night) and generator sound, `_perceive` TV, `know` broadcast, refuge, interiors, `_needs` charging, social |
| `util.water_on`, storage, plant state | `_plant` | each hour | `_needs` (water), building utility checks |
| `util.grid_up`, `grid_down_tick` | `_grid_down` | hourly check at/after the deadline (collapse) or after stress holds (model) | `phones_ok()` (6 ticks later) in `_perceive`, `know` |
| feeders `f_on`, `f_shed`, `_open`, `outages` | `_fault`, `_repairs`, `_rolling`, `_grid_down` | each hour | `b_power` (same hourly pass); viewer |
| `util.stress`, `phase`, `_announced` | `_outside` | each hour | crews, deliveries, operator quits (same pass) |
| `alert_tick`, `panic_level`, `_alert_due` | `_world_events` | due tick | `_perceive` (TV/radio/phones), `know`, `ai` decide intervals, `combat`, `supplies`, `recovery`, `watch` |
| `posts` (sheriff's posts) | `_setup_roadblocks` | alert tick | `_routine`/`_decide` assign guards; `tick_ongoing` → `update_roadblocks` |
| `traffic.roadblock` (closed edges) | not in C1 except cleared by an overrun | `update_roadblocks` in `tick_ongoing`, once deputies stand at a post | `traffic.step` of the **next** tick (it runs before `tick_ongoing`) |
| `cordon_tick`, `cordon_end_tick` | alert | alert tick | `_world_events` itself |
| `traffic.cordon` | `_world_events` | cordon tick / end tick | `traffic.step`, `_perceive` radio (cordon heard), decisions |
| `posts_overrun`, guards' `action`/`decide_now`, nearby drivers' `fear`/`decide_now` | overrun | first tick a post's cell has > 12 | `_decide` (same tick) |
| `util.rng` | hourly and daily draws | as above | also `traffic` `on_crash` (later stage) |

The overrun is the only part of the world stage that writes residents: the deputies are released
and the people in the cars beside the post are frightened, both from what is happening in front of
them. Nothing else in the stage changes what a resident knows.

## 2. The harness

`tick::Run` holds a snapshot. `world_stage()` resets the scratch and runs `_world_events`,
returning a `StageReport` (the tick, the events logged, and `field: before -> after` for every
watched world value, the utilities generator's state included). It does **not** advance the clock:
after it the snapshot is mid-tick, which is exactly what the next stage (field emission) will
read. `close_partial_tick()` advances the clock where `Sim.step` does and records the tick as
partial with the stages that ran; `_record_day` (a summary of a whole tick) does not run. A
snapshot written by the harness says so in its provenance (`partial_ticks: {count, stages,
note}`), so a partial tick is never passed off as a complete one. The count is cumulative since
tick zero: a run resumed from a harness snapshot (both `zsim step` and `c1_python.py`) carries the
input's count forward, a zero-tick re-save keeps it, and `zsim step` prints this invocation's
ticks (`partial_ticks`) and the total (`partial_ticks_total`). When later stages are ported
they join `tick::STAGES` and run between `world_stage` and `close_partial_tick`.

`zsim step FROM.zsfx --ticks N [-o OUT.zsfx] [--quiet]` runs it on any tick-zero snapshot (the
`zsim start` output, or a patched one), printing the reports, the events, the output hash, the
utilities generator and timings, and at the alert tick the alert reach (section 5).

`tools/phase3/c1_python.py` is the same harness on the Python engine: `export_state.restore` (any
writer's tick-zero file), optional patches (dotted state paths, arrays set in place so aliases
follow), then per tick `drowned_this_tick = []; _vis = None; _world_events(); tick += 1`, and the
result written with the same exporter.

## 3. Controlled comparisons

Both engines read the same input: `zsim start` builds the native start (the B3c state, with B3b's
own residents), `c1_python.py --ticks 0 --patch ...` applies the scenario's patches once and writes
the input file, and each engine runs the world stage on that file. `compare_state.py` then compares
the two results field by field (header events included; provenance ignored).

Scenario (ticks) | Input | Checks (events at ticks, on small)
---|---|---
default (48) | Friday 20:00 → Saturday 00:00, five-minute ticks | nothing due
step10 (48) | `run.tick_minutes=10`, fast alert | reports 0, alert 3, cordon 39 (6 h = 36 ticks), hourly every 6 ticks
alert (96) | fast alert, `cordon_days=0.05` | reports 0, alert 6, posts 6, outside news 12, cordon 78, lifted 92
cordon_short (48) | cordon 1 h after the alert | cordon 18, lifted 32
no_cordon (48) | `traffic.cordon=false` | alert, never a cordon
no_outbreak (48) | `run.outbreak=false` | no reports, no alert
storm (48) | `util.next_storm=12` | storm 12
storm_alert (288) | storm after the alert | power faults as news, crews' repairs
plant_staff (48) | low diesel, operators gone | tanker 0, state operators 12
overrun (48) | `z_cnt3=13` | posts and overrun 6; the plant overrun too (stops at 12)
radio (48) | `radio_off_tick=7` | station silent 7
collapse_23/24/25 (48) | collapse mode, power and water timers at 23, 24, 25 | grid, plant and water down at 24, 24, 36 (the first hourly check at or after the deadline)
water_towers (48) | grid down at 0, no diesel, 2 h of storage | plant off 0, water out 12
strain (576) | presence 1, fast stress | blackouts, phases, grid down after the hold (72), day-boundary operator quits and daily records
blackouts (288) | presence 0.45 | evening blackouts without the grid failing

The fast alert is `time.broadcast_after_infected=1` and `time.alert_delay_hours=0.5`: patient
zero alone reports at tick 0. "Fast stress" is `outside.loss_for_collapse=0.000001` with a
patched `util.presence`.

### Results

All identical (`IDENTICAL` from compare_state and the same event lines):

| Map | Scenarios | Events | Start (s) | Python 48 ticks (s) | Rust per tick |
|---|---|---|---|---|---|
| small | 17/17 | 71 | 0.5 | 0.6 | 0.008–0.02 ms |
| East | 17/17 | 88 | 0.6 | 0.6 | 0.013–0.023 ms |
| Navarro | 17/17 | 183 | 3.9 | 1.4 | 0.04–0.10 ms |
| Navarro seed 2 | 3/3 | 161 | 3.7 | 1.4 | 0.04–0.11 ms |
| Navarro seed 7 | 3/3 | 102 | 3.6 | 1.3 | 0.05–0.10 ms |

(The Python time includes the restore; the stage itself is cheap in both. Rust's per-tick cost is
the hourly pass spread over the hour; tick 0's first pass is the largest.)

Faithfulness points that the identical results confirm: float32 arithmetic where numpy keeps
float32 (NEP 50: post midpoints and the seat distance, operator and car distances), `int()`
truncation of every hours-to-ticks conversion, banker's `round` in event fields, the `_open` dict's
insertion order (a fault on a feeder already open for a rolling blackout keeps its place), feeder
keys by float32 floor division, and every utilities draw in Python's order and sizes.

### Things to keep in mind (no difference today)

- `z_near` is an alias of `z_cnt3` in a tick-zero snapshot (inventory), so the overrun reads
  `z_cnt3` here. After the first full recount (stage 3) `z_near` is its own array; when the
  zombies stage is ported the overrun must read the recount's `z_near`. **Done in C3**: the
  overrun reads `tick::z_near` (the alias until the first recount, its own counts after), tested by
  `test_the_roadblock_reads_z_near_after_the_recount` (docs/engine-phase3-c3.md).
- Python's `_close` raises `KeyError` for a feeder with no open outage; Rust returns an error
  (tested), never a panic.
- `util.rng` is also drawn by `Traffic._crash → on_crash` in the traffic stage. When traffic is
  ported the same generator must be threaded through in step order
  (`tools/phase3/rng_streams_native.tsv`, `tick.utilities`).
- The native start's `util.rng` differs from Python's own start (B3c: operators hired in B3b.2).
  Comparisons therefore start both engines from the native input, not from two separate starts.

## 4. When a change becomes visible

- **Power and water** (`b_power`, `water_on`): written in the hourly pass of the world stage and
  read by field emission in the same tick (lights at night, the plant's generator sound) and by
  perception later in the same tick. Test `a_power_failure_is_visible_to_the_next_stage_in_the_same_tick`:
  with the collapse deadline at 24, after the world stage at tick 24 (clock not yet advanced) every
  building is dark and the report shows `util.buildings_powered: N -> 0`.
- **Roads**: the alert creates the sheriff's posts (each a bridge edge and its reverse), but no
  road closes in the world stage. `update_roadblocks` (in `tick_ongoing`) closes a post's edges
  once deputies stand within 80 m; `traffic.step` runs before `tick_ongoing`, so a closure first
  affects cars on the next tick. Test `the_alert_roadblocks_and_cordon_follow_the_clock` checks
  posts present and `roads_closed = 0`.
- **The cordon**: `traffic.cordon` flips in the world stage at the cordon tick; `traffic.step`
  reads it in the same tick.
- **An overrun**: clears every closed edge and releases the guards in the world stage; `_decide`
  acts on it in the same tick.

## 5. Roadmap 3C: the world change and what a resident learned

Roadmap 3C asks whether a choice follows from what someone knew and could reach. In the alert
scenario on Navarro at tick 6 (Friday 20:30):

- **The world change** (C1, the world stage): `alert_tick = 6`, `panic_level = 1` (0.999 after
  the decay), the event `alert` ("emergency alert: evacuate the county by I 45/US 287 north"), 4
  posts on the bridges near the seat (`roadblocks` event), the cordon scheduled for tick 78. No
  road is closed and no resident's state changes (test
  `the_alert_changes_the_world_not_what_residents_know`: `H` identical before and after).
- **Evidence a resident could reach** (`zsim step` prints `alert_reach` at the alert tick; it
  draws nothing): of 57,200 residents not yet aware, 6,223 are asleep (only a phone alert can wake
  them, 8% a tick while the network holds); 50,972 are awake in a building with power (a TV or
  radio: 50% chance in `_perceive`); 5 are awake in buildings without power (word of mouth only,
  15%); 1,349 own a radio, which works while the station is on. `know.tick` then says only
  "violent disturbances, stay indoors" until `know.confirm_hours` (18) after the alert.
- **What they learned**: decided in `_perceive` and `know.tick` later in the same tick (random
  draws per person, `_make_aware(i, "alert")`), not yet ported. A grid failure before the alert
  changes the reach, not the alert: test case with the grid down at tick 0 shows no one indoors
  with a working TV and the phone network gone six ticks after the grid.

So the alert is a world fact from tick 6, while each resident's knowledge of it is separate
evidence with its own channel and time. Household decisions are deferred until living behaviour
exists; the same distinction carries over the Hayes trace from B3c (what the routine says a
person is doing versus what they know) when routines go live.

## 6. Replay

From the repository root (`cargo build --release` in `rust/` first; `OPENBLAS_NUM_THREADS=1`):

```sh
# all scenarios on one map (small, east, navarro), with a JSON table
python tools/phase3/c1_scenarios.py --map navarro --out /tmp/c1 --json /tmp/c1/navarro.json
python tools/phase3/c1_scenarios.py --map navarro --seed 2 --only default,alert,storm_alert --out /tmp/c1s2

# one scenario by hand (the alert on the small county)
rust/target/release/zsim start --config configs/small.yaml --set time.broadcast_after_infected=1 \
    --set time.alert_delay_hours=0.5 --set traffic.cordon_days=0.05 -o START.zsfx
python tools/phase3/c1_python.py START.zsfx --ticks 0 -o IN.zsfx          # add --patch '{...}' for state patches
rust/target/release/zsim step IN.zsfx --ticks 96 -o RS.zsfx               # reports, alert_reach, hash, timings
python tools/phase3/c1_python.py IN.zsfx --ticks 96 -o PY.zsfx
python tools/phase3/compare_state.py PY.zsfx RS.zsfx                      # IDENTICAL

# tests
cd rust && cargo test --release --test tick
OPENBLAS_NUM_THREADS=1 ZSIM_REQUIRED=1 python -m pytest -q tests/test_phase3_c1.py
```

Each scenario's command line is also in the JSON table (`replay`).

## 7. Not in C1

Field emission and everything after it in the step, `_record_day`, movement, UI and persistence
(the harness writes snapshots with the existing tick-zero format, marked partial). Field emission
is C2 (`docs/engine-phase3-c2.md`).
