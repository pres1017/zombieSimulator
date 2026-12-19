# Phase 3 C4c: routines, sleep and wake, and trip starts

`zsim step --through routine` runs a new stage after the refuge stage and before `_decide`. It is
`rust/sim-core/src/tick/routine.rs`. Movement, decisions, combat and UI are not part of it. A trip
that starts here stays pending until the movement stage exists.

## Where the plans come from (Preston's choice: a companion file linked by hash)

- **The plans file.** The weekly plans, care links, dated exceptions and hospital stays live in
  the start's companion file, written by `zsim start --native`. The file is immutable campaign
  data. The engine never regenerates it and never edits it. Anything that changes later (a
  discharge, a trip, an escort) is stored in the save.
- **Linking.** `zsim start` writes a `start_key` into both files: a hash of the seed, config,
  versions and roster. The first `zsim step` that runs routines checks the companion against the
  run's `start_key`. Companions written before this change carry no key, so the check falls back
  to the tick-zero file's hash. The save then records `provenance.native_plans` (the companion's
  SHA-256 and file name), and every later resume must present that exact file.
- **Finding the file.** `--native FILE` names it. Without it, `zsim step` looks next to the input
  for the recorded file name, then `STEM.native.zsfx`, then `native.zsfx`.
- **Refusals.**
  - A native run that reaches `routine` with no companion, or with the wrong one, is refused.
  - A legacy (Python-made) snapshot has no plans. It is not refused: every tick it counts as
    `deferred_work.routine_plans_unknown`, and no generic workday is substituted.
- **Memory.** The plans are read once per process. The rest of the cast is dropped, except the
  driving licences.
- **Milestone D.** A campaign export packs the save and its companion together; the link above
  is what keeps the pair consistent.
- **Patched test files.** The C1 Python patch tool (`c1_python.py --ticks 0 --patch`) now carries
  a native start's identity (`start_version`, `start_key`, `tickzero_sha256`, `native_plans`)
  through a patch.

## What the stage does each tick

It runs every tick, not hourly as in Python. Plans have 15-minute blocks, and an hourly check
would make people up to an hour late and would depend on the tick length.

1. **Discharge.**
   - When a stay ends, its patient stops being a patient and is mobile again.
   - Patient zero, who carries the infection, is kept.
   - The stay does not recur the next week (`Native::now` ignores the stay's weekly shadow).
2. **Sleep and wake.**
   - Unaware residents at home fall asleep when their own night begins: children under 8 from
     20:00 to 07:00, adults from just after 22:30 to 06:00, and night-shift workers from 08:00 to
     15:00 after a shift.
   - Anyone asleep wakes when their night ends.
   - Only the crossing of these times acts. Someone woken by a noise is not put back to bed, and
     a resumed run gets exactly what an uninterrupted run gets.
3. **Trips.** These apply to residents who are unaware, alive, not patients, and settled (inside
   a building, or idle on the road) when their plan now puts them somewhere else.
   - **Aware people** are left to `_decide`, and patients to the hospital.
   - **Who can drive.** A household car parked here, not already taken, with a licensed driver,
     goes at car speed.
   - **Lifts.** Failing that, a person can take a seat with a household member driving off from
     the same building this tick, and is dropped on the way.
   - **On foot.** Failing both, they walk, up to 5 km.
   - **No way to go.** Otherwise they stay, and `routine_no_ride` is logged when the plan changes.
   - **Escorts.**
     - A child who needs supervision (B3b.2's ages) leaves only with an adult who is with them:
       the carer handing over, the next household or backup carer, or another adult of the
       household.
     - An adult who takes the farthest child drops the nearer ones on the way.
     - Younger siblings come along when the adult will be back, which covers the school run.
     - An adult going on elsewhere does not leave a child alone. They wait (`waits_for_carer`),
       and so does the child.
     - With nobody there, the household or backup carer named on the plan is sent to fetch the
       child (`fetch_child`).
     - Teachers and center staff never take children home.
   - **Barriers.**
     - With no road between the two places, the person stays and `routine_unreachable` is
       logged with the reason `water` (an island at one end only) or `no_road`. Roads are matched
       by component on the whole graph, closed roads included: an unaware traveler sets off and
       meets the closure on the way.
     - A hop under 150 m with no water between arrives at once, as in Python.
   - **Pending travel.** For any other trip:
     - The traveler leaves the building and is counted at neither end.
     - `target_b`, `dest_x/y` and `speed` say where they are going and how fast.
     - `H.rode` names the car, which stays parked until the movement stage pulls it out.
     - `actions.tow` names the adult a child (or a passenger) travels with.
     - `actions.commute` marks the trip as routine.
     - `H.path` is left empty: the movement stage plans the route.
     - Occupancy is recounted at the end of the stage.

## Tests

- **Rust scenario tests** (`rust/sim-core/tests/routine.rs`, 9). A consistency check runs after
  every tick. It covers: one place per person; occupancy equals a recount; a traveler counted at
  neither end; one driver per car, and only the household's own car; passengers ride in their
  adult's car; no child who needs supervision is in a building without an adult. The scenarios:
  - an ordinary school and work morning: departures at the block times, an adult's target is
    their own plan or a child's, or a fetch;
  - an aware housemate stays while an unaware one goes;
  - a child leaves with a household adult or the named carer, in the same car;
  - discharge, and the same time next week;
  - Sunday 22:00 to Monday 01:00 (bedtime, nobody woken at midnight, the week minute wrapping
    from 10079 to 0);
  - 10-minute ticks: the same people are away by 07:00;
  - island households with mainland plans (`water`, logged once);
  - resume at 07:20 with trips pending, identical in state and events;
  - another start's plans refused, a native run without plans refused, a legacy snapshot unknown.
- **Command-line tests** (`tests/test_phase3_c4c.py`, 6, in CI): the companion found next to the
  start; a save in another folder refused until its companion is beside it, then resumed
  identically; another start's companion refused at tick zero and mid-run; stages before
  routines need no plans; a legacy snapshot reports unknown routines; the household trace
  changes nothing.

## Navarro (seed 1, Monday 06:30)

| | per tick |
|---|---|
| routines, a whole day (288 ticks) | 7.0 ms (fields 5.2, perceive 3.0, undead 2.9) |
| routines, 07:45, the busiest departure tick | 38 ms (about 7 ms of it is a one-off road index) |
| all ported stages, whole day | 18.3 ms |

- The busiest departure tick: 3,936 drivers, 1,768 riding along, 1,549 on foot, 4,575 children
  escorted.
- Reading the companion takes 0.17 s. It is 24.6 MB on disk.
- Peak RSS: 526 MiB with 24 ticks through routines, against 478 MiB through refuges. Holding the
  plans costs about 48 MiB.

## What it cannot do yet (and is reported, never invented)

- **No school buses, carpools or transit.** At 08:00 on Navarro about 2,270 residents (about
  4% of 57,200) have no car of their own household where they are and are more than 5 km away,
  so they stay. About half are under 19, mostly on the way to school. The start already assumed lifts for some
  workers (`cast.stats.rides`). Making these trips needs real vehicles: buses, with the bus
  drivers B3b.2 already employs, or shared rides. That is a decision for a later stage.
- **Children stay waiting until an adult arrives.** Arrival belongs to the movement stage, so
  for now a child waiting for a carer in transit stays waiting. The trips and the tow links are
  explicit, so movement can deliver each towed rider to their own target.
- **Patient zero is never discharged** by this stage.
- **Island residents** whose plans are on the mainland stay put. Boats are a decision.

The household trace is in the project files: engine-phase3/c4c/household-trace.json. It runs
`--trace-household H`.
