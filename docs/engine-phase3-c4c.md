# Phase 3 C4c: routines, sleep and wake, and trip starts

`zsim step --through routine` runs a new stage after the refuge stage and before `_decide`. It is
`rust/sim-core/src/tick/routine.rs`. Movement, decisions, combat and UI are not part of it. A trip
that starts here stays pending until the movement stage exists.

## Where the plans come from (Preston's choice: a companion file linked by hash)

- **The plans file.** The weekly plans, care links, dated exceptions and hospital stays live in
  the start's companion file, written by `zsim start --native`. The file is immutable campaign
  data. The engine never regenerates it and never edits it. Anything that changes later (a
  discharge, a trip, an escort) is stored in the save.
- **Linking.** `zsim start` writes a `plans_digest` into the tick-zero file's provenance. It is a
  SHA-256 over everything routines read from the companion: the start minute and tick length,
  ages, households and homes, both weeks' blocks and jobs, the care links, exception ends, stays
  and driving licences. It is a digest of the content, not of either file, so neither file has
  to name the other's bytes.
  - On attaching, `zsim step` recomputes the digest from the companion it was given. A
    difference is refused, whatever the companion's header claims, both at tick 0 and after a
    save made by an earlier stage.
  - The first routine save also records the companion's SHA-256 in `provenance.native_plans`, and
    every later resume must present that exact file.
  - Older starts (no digest) fall back to `start_key`, then to the tick-zero file's hash.
- **The plans are never overwritten.** `-o` naming the companion is refused before anything runs,
  whether it is named by `--native`, found next to the input, reached through a symlink, a hard
  link or another spelling, or named in a run that stops before routines.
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
  a native start's identity (`start_version`, `start_key`, `plans_digest`, `tickzero_sha256`,
  `native_plans`) through a patch.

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
   - **One party, decided before anyone moves.** When an adult takes a child, every child of the
     household at that building who needs supervision is settled first:
     - children who can go (routines apply to them, their plan moves them now, and their place is
       reachable) go along, each to their own place, and are dropped on the way;
     - the rest stay, either with another adult who is there, or along for the ride and back when
       the adult will return (the school run);
     - a child who cannot be left (aware, a patient, unreachable, unable to walk on a trip on foot)
       with no other adult there keeps the adult at home: the whole party waits
       (`child_waiting`, reason given).
   - **How they go.**
     - By car: a household car parked here, with no driver yet, at least 2 litres of fuel (as
       Python's traffic requires) and a seat for everyone in the party, with a licensed driver.
       Seats are 5 for a car, 3 for a pickup and 2 for a semi, the driver included, as in
       `traffic.SEATS`. Seats already taken by pending trips are counted, across resumes too.
     - A lone traveler can instead take a free seat with a household member driving off from the
       same building this tick.
     - On foot, at the slowest member's pace, only if everyone can walk and every member's own
       walk, measured from where they stand (a child going on to their own place, or sharing
       the adult's, included), is within 5 km. A short hop under
       150 m also needs everyone able to walk, each within 150 m from where they stand. When only a sibling's onward place is too far, the
       trip is tried once more without that sibling, who stays with an adult (or everyone waits).
     - Otherwise nobody goes and `routine_no_ride` is logged (`too_far_to_walk` or
       `cannot_walk`).
   - **Waiting for cover.** An adult leaving a building never leaves a child who needs
     supervision there alone, whoever's child it is: their own, one in their care for the shift,
     another family's child waiting to be fetched (at a school, a centre, a neighbour's). Another
     adult who stays is enough at a school, a centre or a hospital, where staff supervise. At a
     home (a house or an apartment block) only an adult of the child's household or a carer
     their plan names for that day covers them: a neighbour in another apartment never does.
     Otherwise they take the child along when they may take them and will come back, or they
     wait (`waits_for_carer`, or `child_waiting` with `stays_for` naming the child when the trip
     was a school run). A neighbour's child nobody in the building looks after is not theirs to
     wait for.
   - **Pickups.** The carer decides, from the plan and their own situation only: when their
     plan makes them a child's household or backup carer as the child's plan moves the child on
     from a pickup site (a school, a centre, a backup's home), they set off for that site
     (`fetch_child`) if they are settled, mobile, not there already and leave no child alone.
     The one thing a carer sees is a child in the building where they both are: that child is
     not collected (a family that stayed home after a missed school run stays together).
     Otherwise where the child really is, whether the child knows of the outbreak, and who is
     with them are never read: a carer elsewhere cannot know them. A child with nobody there allowed to
     take them waits (`child_waiting`). Finding a child who is not at the site is for movement.
   - Teachers and center staff never take children home. Only a child's household, or the
     household or backup carer their plan names now (or a tick ago), takes them anywhere, as the
     primary child or as a sibling along for the ride. Staff count as the adult present while
     they stay, and wait with the children until someone allowed to take them comes.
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

- **Rust scenario tests** (`rust/sim-core/tests/routine.rs`, 27). A consistency check runs after
  every tick. It covers: one place per person; occupancy equals a recount; a traveler counted at
  neither end; one driver per car, and only the household's own car; passengers ride in their
  adult's car; no car over its seats or without fuel; no child who needs supervision is in a
  building without an adult (at a home, without an adult of their household or a carer the
  plan names that day). The scenarios:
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
  - another start's plans refused, a native run without plans refused, a legacy snapshot unknown;
  - review cases: a sibling's destination made unreachable keeps the whole party home (checked
    every tick and across a resume); every car a two-seater, then a three-seater (some exactly
    full, none over, across a resume); no fuel, so nobody drives; aware and immobile children
    never set off; neighbours never cover a child at home (small household 1659; Navarro
    household 3497 with the outbreak, where 9822 takes two-year-old 9827 along on the school
    run whether or not the neighbours in block 8220 are home); a backup carer at home lets the
    parent go, an unrelated adult in their place does not.
- **Command-line tests** (`tests/test_phase3_c4c.py`, 8, in CI): the companion found next to the
  start; a save in another folder refused until its companion is beside it, then resumed
  identically; another start's companion refused at tick zero and mid-run; stages before
  routines need no plans; a legacy snapshot reports unknown routines; the household trace
  changes nothing; `-o` over the plans file refused six ways, with the file byte-identical
  afterwards and still able to resume an earlier save; a companion with only its start minute
  changed, or one block moved, refused at tick 0 and after a refuge-stage save.

## Navarro (seed 1, Monday 06:30)

| | per tick |
|---|---|
| routines, a whole day (288 ticks) | 6.1 ms (fields 4.2, perceive 2.5, undead 2.4) |
| routines, 07:45, the busiest departure tick | 42 ms (about 7 ms of it is a one-off road index) |
| all ported stages, whole day | 15.4 ms |

- Reading and checking the companion takes 0.31 s once per process: 0.17 s to read it and about
  0.14 s for the digest. It is 24.6 MB on disk.
- Peak RSS is 525-541 MiB, against 478 MiB through refuges. Holding the plans costs about
  48 MiB.

## What it cannot do yet (and is reported, never invented)

- **No school buses, carpools or transit.** At 08:00 on Navarro about 2,700 residents (about
  4.7% of 57,200) have no car of their own household where they are and are more than 5 km away,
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
