# Phase 3 B3c: native initialization

B3c finishes milestone B's initialization. From the bundled map and config, the Rust engine now
builds the complete tick-zero state a running Sim holds before its first step: the B3b roster,
weekly plans and starting cast, plus every subsystem's arrays, fields, queues, counters, clock,
generators, utility staffing and failure deadlines, the activated outbreak and the final
occupancy recount. It needs no Python, snapshot, recorded draw or network. Live ticks, UI and
milestone C are out of scope.

Code: `rust/sim-core/src/start/` (`mod.rs` order and outbreak, `systems.rs` one builder per
subsystem, `pyops.rs` Python/numpy arithmetic, `check.rs` invariants, `file.rs` native companion
file, `report.rs` summary and household traces). CLI: `zsim start`. Tests:
`rust/sim-core/tests/start.rs` (14), `rust/sim-cli/tests/start.rs` (two fresh processes) and
`tests/test_phase3_start.py` (against the Python reference; in the CI tickzero job).
Sweep: `tools/phase3/start_seeds.py`. Streams: `tools/phase3/rng_streams_native.tsv` (`start.*`).

```
cargo build --release --manifest-path rust/Cargo.toml
rust/target/release/zsim start --config configs/navarro.yaml [--set k=v ...] \
    -o tickzero.zsfx --native start.zsfx --households 0,1,2
python tools/phase3/start_seeds.py --out /tmp/b3c [--keep]
```

`zsim start` prints the tick-zero and native SHA-256, the B3b structure, schedule and cast hashes,
the round-trip result, invariant counts for roster, schedule, cast and start, a summary, household
traces and run measurements (stage times, init and total peak RSS, file sizes). It exits 1 on any
violation or a failed round trip.

## Order

`start::build(stages, population, schedule, cast)` consumes the cast (it is moved in, so it
cannot be applied twice) and follows `Sim.__init__`:

1. **Inputs.** Roster, plans and cast are the same size; the config's start (weekday, hour,
   outbreak) equals the cast's; the roster's seed is the run's; the schedule's hospital
   overrides are exactly the cast's stays (once: a second application is refused).
2. **World.** The B3a world, then each household's supplies added to its home once (food,
   dogs capped at 3, guns, ammunition, radio capped at 1, chronic and other medicine). Several
   households in one apartment building each add their own record once.
3. **People.** `H` from the roster, cast residents and start places; `stats0`; `known` grouped
   and sorted. Road occupants (mobile workers between sites) are `M_WALK`, `b = -1`, floor 0,
   never counted in a building.
4. **Vehicles** `[seed, 33]`: parking offsets x then y, U(-8, 8) each, then fuel = tank x U(0.25, 1)
   (45 / 70 / 450 l). Owner and current driver stay separate; cars whose driver is on the road
   stand at the roadside (`V.b = -1`, not in `parked_at`).
5. **Zombies** `[seed, 44]`: n + 16 empty slots (frailty, legs, restlessness).
6. **Subsystems.** Specials, arms, router, traffic, sound field, walls, sight, light, moan,
   sound constants, shelter quality, water distance, failure timers (a second `[seed, 44]`
   generator: power, water, radio), counters, social, mood `[seed, 31]`, hordes, stealth
   `[run.seed, 4242]`, utilities `[seed, 55]`, supplies, evacuation, recovery, restore.
7. **Utilities.** The water plant POI as in Python; the plant's operators are B3b.2's hires
   (`J_WATER`), never hired again. Presence (when `auto`) and the first storm draw from
   `util.rng`.
8. **Outbreak.** With an outbreak and a preselected patient zero: infected, bitten at tick 0,
   `turn_tick = max(1, round_half_even(timer / dt))`, notable, unaware; one `start` event and
   one `strain` event (when the strain is on), worded as Python's. Without one, see fallbacks.
9. **Recount.** `b_occ` from final placements: every living person inside a building, patients,
   visitors and supervised children included; road occupants excluded.
10. **Provenance.** `meta.provenance` gains `writer = rust`, the engine and start versions and
    the world source.

Stage times are reported as `inputs`, `humans`, `vehicles_zombies`, `fields`, `subsystems`,
`outbreak_recount`.

## Fallbacks

| Case | Result |
|---|---|
| `run.outbreak: false` | nobody infected, `sim.patient_zero = -1`, one event `no outbreak: an ordinary run of days` (Python's wording), no strain event |
| no hospital POI | nobody admitted (B3b.3), no outbreak, the event note carries the cast's reason (`the map has no hospital ...`), `hosp.patient_zero = -1` |
| no man aged 25-60 outside the hospital staff | no outbreak, the note says so (`no man aged 25-60 ...`) |
| `strain.enabled: false` | outbreak as usual, no strain event |
| `county.lake_refuge: false`, or no marina / island cabin | the start is built; nobody knows the lake places |

Python has no fallback for the hospital and candidate cases (it would fail). `sim.patient_zero`
gained the sentinel -1 in the state inventory (`ref person,-1`, native B3c only); the schema hash
is unchanged because it covers paths, kinds and types, not refs.

## Native companion file

`--native` writes the B3b population file (roster, plans, cast) plus a `start` header (schema
`start-native` v1, `start_version b3c-1`, start minute, patient zero, outbreak note, the
tick-zero file's SHA-256) and columns `start.v1.stay.{person, building, admitted, discharged}`:
the one-off hospital stays in absolute ticks. A stay that began before the start (this week or,
wrapping, last week) has a non-positive admission tick, so a stay never recurs at the next week
boundary. Both files round-trip exactly (tested; the CLI re-reads the tick-zero file every run).

## Invariants (`start::check::violations`)

B1 schema rules; occupancy recount equals `b_occ`; inside + road + other = n and the road count
equals the cast's; everyone where the cast placed them, on a real floor; patients inside the
hospital; exactly the patient zero infected, with consistent fields, a man 25-60 in the emergency
room; exactly one start event; one stay per patient covering the start; each building's stocks
are the map's plus its households' records (food per household in order); vehicle owner,
household, fuel range, offset within 8 m of its base, owner licensed and in the household, driver
in the household and at the car, away only with a driver, `parked_at` matching `V.b`; water
operators equal the plant's list and work at the plant; known places valid; zombies empty; timers
ordered; held generators at their stream start (`[seed, k]` for k = 7, 55, 56, 89, 77, 91, 41) and the
utilities generator past its draws.

Negative controls corrupt one fact each and require the matching message: occupancy, a floor, a
second infection, a duplicate start event, stocks added twice, an over-full tank, a car missing
from `parked_at`, a re-hired operator, a stay ending before the start, a generator that has drawn.

## Determinism

- Same version and inputs give the same bytes: two fresh processes write identical tick-zero and
  native files (CLI test); two in-process builds encode identically.
- Every held generator (`Snapshot::generators`, 8) continues identically from the built state
  and from the re-read file (16 future draws each, tested).
- A different seed gives a different start. Cross-engine seed identity is not a goal.

## Python comparison (behavioral reference)

Python control: `simulation-mobile` engine at aa777b0, Python 3.13.18, NumPy 2.5.3, SciPy 1.18.1,
`tools/phase3/export_state.py`. Compared with `compare_state.py` on small, East Navarro, Navarro,
small without an outbreak and East without the lake refuge (all seed 1, Friday 20:00).

- **Identical:** the world (except stock columns), plant POI and name, arms, traffic, sound and
  moan fields, walls, sight, light, social, utility feeders, presence and first storm, supplies
  shops, failure timers, zombie arrays, mood draws, the strain event text, every held generator
  except `util.rng`, and for no-outbreak the start event line.
- **Different, explained:** everything that depends on who the residents are (B3b draws its own
  population): `H.*`, the world's stock columns (food, guns, ammunition, dogs, radio, medicine,
  chronic), `V.*` (another fleet), `hosp`, `specials._brute_norm`, `b_occ`, `stealth.base`,
  `util.operators`, `patient_zero` and the start event's `a=`. East: 76 of 592 fields; small 77
  of 580; same list on every map.
- **Pinned:** `tests/test_phase3_start.py` requires exactly this field list on small, no other
  differing field on small without strain, with every toggle off and with restore on, equal
  non-stock building columns, and Python's exact no-outbreak event line.
- **Deliberate:** with no outbreak Python still names a patient zero who never comes in;
  natively `sim.patient_zero` is -1 (B3b.3's contract).
- **Deliberate:** `util.rng` differs because Python draws the water operators from it at
  init; natively they are B3b.2 hires, so that draw does not happen.

Totals are of the same order: Navarro food 1.918 M vs 1.903 M person-days, guns at home 9,083 vs
8,234, chronic medicine 166 k vs 207 k days (B3b.3's supplies model; see its doc).

## Results

Rust 1.100.1, release build, this container (4 cores). Seed 1 at both starts on each map, and
the Navarro review seeds at Friday 20:00 (`tools/phase3/start_seeds.py`; full table and
household traces in project files `engine-phase3/b3c/summary.md`).

| Run | Violations (roster/schedule/cast/start) | Round trip | Road | Wall s | Init peak RSS | Total peak RSS |
|---|---|---|---|---|---|---|
| small s1 Fri 20:00 | 0/0/0/0 | yes | 0 | 0.41 | 34 MiB | 78 MiB |
| small s1 Wed 10:30 | 0/0/0/0 | yes | 445 | 0.33 | 34 MiB | 78 MiB |
| East s1 Fri 20:00 | 0/0/0/0 | yes | 0 | 0.38 | 41 MiB | 95 MiB |
| East s1 Wed 10:30 | 0/0/0/0 | yes | 640 | 0.39 | 40 MiB | 95 MiB |
| Navarro s1 Fri 20:00 | 0/0/0/0 | yes | 0 | 2.47 | 175 MiB | 484 MiB |
| Navarro s1 Wed 10:30 | 0/0/0/0 | yes | 2,313 | 2.60 | 174 MiB | 483 MiB |
| Navarro 1-8, 11, 42 | 0 in all | yes | 0 | 2.23 / 2.41 / 2.71 | 175 MiB | 484 MiB |

Navarro seed 1 by stage (s): load world 0.17, population 0.17, schedule 0.69, cast 0.16, start
0.10 (inputs 0.008, humans 0.020, vehicles and zombies 0.008, fields 0.018, subsystems 0.044,
outbreak and recount 0.0002), checks 0.13, encode 0.63, decode check 0.12. Initialization itself
peaks at about 175 MiB; the rest of the 484 MiB is the CLI's verification (the 113 MB encoded
file, its parse and a second decoded state held while comparing). Tick-zero files: small 14.6 MB,
East 18.6 MB, Navarro 113 MB; native files 3.3 / 2.9 / 18.2 MB. Largest tick-zero parts
(Navarro): `H` 21.6 MiB, world 17.3, watch 15.0, light, moan and sound 8.5 each, `Z` 8.0.

Navarro seed 1, every run: 57,200 people, 112 patients, patient zero turns at tick 3, 26,823
vehicles (about 1,930 away from home with their drivers), 6 water operators, 684 feeders.

## Not done here

No live tick, no UI, no geography retuning, no milestone C. The memory peak of the verification
path (encode plus re-read) could be lowered by streaming; not needed for initialization.
