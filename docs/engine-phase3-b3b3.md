# Phase 3 B3b.3: the starting cast

B3b.3 finishes the B3b population. On top of the B3b.1 roster and the B3b.2 weekly plans, the
Rust engine now decides what each resident is like and carries, what each home holds, which cars
each household has, who is in hospital, and where everyone is at the selected start minute. It
reads the world, the roster and the plans; it never changes an age, home, relationship, name or
job. Infection, subsystem construction (vehicle fuel and jitter, wounds, sound, social state),
utilities, the final occupancy recount and outbreak activation stay in B3c.

Code: `rust/sim-core/src/pop/cast/` (`mod.rs` types and entry point, `profile.rs`, `traits.rs`,
`supplies.rs`, `start.rs`, `check.rs`, `file.rs`, `report.rs`), plus `care::hospitalize_all` in
`pop/sched/care.rs`. CLI: `zsim population` builds the cast by default after the schedule
(`--no-cast` skips it), prints `cast_sha256`, `cast_violations` and a `cast` summary, adds a
start description to `--households`, writes the cast into `-o`, and exits 1 on any violation.
Tests: `rust/sim-core/tests/cast.rs` and the two-process CLI test. Sweep:
`tools/phase3/cast_seeds.py`.

## What is built

| Part | Content | Stream |
|---|---|---|
| Stats and traits | the ten legacy stats and six traits, veterans (6% of 22-70), chronic need (35% of 60+, 4-30 days of pills). Python's formulas, read from the native job | child 5 `traits` |
| Bodies | weight and strength (`population._bodies`) | child 0 `bodies` (identity kept) |
| Kit | melee weapon and protective gear (`body.arm_melee`, `body.dress`) | child 1 `kit` (identity kept) |
| Capabilities | licensed (16+), dependent (under 10, the legacy flag), mobile (bedridden inpatients are not) | none |
| Personal equipment | deputies' duty handgun (45 rounds), a carried handgun for some gun owners, CB radios | child 6 |
| Household supplies | food, pantry, dog, stored guns and ammunition, radio receiver, chronic medication, medicine cabinet: one record per occupied ordinary household | child 6 `supplies` |
| Vehicles | car, pickup or semi (truckers), owned by a licensed member; any licensed member may drive it | child 6 |
| Knowledge | homes strictly closer than 8 km (`cast.marina_m`) to the marina know the marina and the island cabin, only when the map has both | none |
| Hospital | inpatients (95 per 57,200), emergency patients (16 per 57,200), patient zero, visitors | child 7 `hospital` |
| Start places | building or road, coordinates, floor, sleep, reason | child 8 `start` |

The bodies and kit streams are the same `[seed, 22]` children 0 and 1 that Python's
`rng.spawn(1)[0]` produced; a test checks the identity. Traits, supplies, hospital and start are
new reserved children 5-8 (`tools/phase3/rng_streams_native.tsv`). No stream reads names, so
renaming anyone leaves the cast hash unchanged (tested).

### Compatibility

- B1 columns in their frozen types: `sim.H.{nerve..survival}`, `{compassion..attachment}`,
  `weight`, `strength` (f4), `melee_w`, `gear`, `gun`, `radio`, `floor` (i1), `ammo`, `b` (i4),
  `chronic`, `dependent`, `mobile`, `patient`, `asleep` (bool), `chronic_days`, `x`, `y` (f4).
  `b = -1` means "not in a building" as the state inventory defines it (mobile workers on the
  road); it is never used as an index.
- Native data under `cast.v1.*`: per person (`veteran`, `licensed`, `why`), per household
  (`supplies.*`), per vehicle (`vehicle.*`: kind, household, owner, home, where it is, driver),
  hospital lists, the stays and the known places. The header carries the version (`b3b.3-1`),
  profile hash, scenario, patient-zero note and stats. Population, schedule and cast round-trip
  exactly; a B3b.2 file without a cast still reads.
- Vehicle specs map to Python's `(kind, home building, household, owner)`; B3c's vehicle
  subsystem adds fuel and parking jitter from `[seed, 33]` as before.

## The start

1. **Weekday and hour.** `run.start_day_of_week` and `run.start_hour` give one minute of the week
   (default Friday 20:00), truncated to its minute (23.999 is 23:59), applied once and stored
   with the cast.
2. **Hospital stays, once.** Inpatients are adults 40+ (`cast.patient_min_age`, never below 16) outside the hospital staff and deputies,
   ordered by `-age + U(0, 40)` as in Python; they were admitted up to three days ago and stay half
   a day to four more days. Emergency patients are the next candidates under 75, in for a few
   hours. With an outbreak, patient zero is a man aged 25-60 outside the hospital staff, brought
   into the emergency room at the start minute; he is not infected here. All stays are written
   into the weekly plans by one `hospitalize_all` call (one re-plan of the affected households,
   one post reconciliation, one rebuild of the care links). A schedule that already has stays
   is refused, so the exceptions cannot be applied twice.
3. **Everyone placed from their plan.** The building is the plan's place at that minute (home,
   work, school, extended care, childcare, a neighbor's home for a handoff, college, hospital);
   mobile workers are on the road at the road node nearest a point within their work radius.
   Coordinates are the building's ±6 m (patients ±20 m). A household shares one floor at home
   (each apartment household its own); other buildings get a random floor; inpatients are above
   the ground floor when the hospital has one; emergency patients and patient zero are on the
   ground floor. A child who needs supervision (B3b.2 rule) is put on the floor of the adult
   their care link names. Sleep: at home, adults 22:30-6:00, children under 8 from 20:00 to 7:00,
   and night-shift workers home between 8:00 and 15:00 after a shift; inpatients asleep 70% at
   night and 20% by day; emergency patients and patient zero awake.
4. **Visitors.** Between 09:00 and 21:00, adult kin (partner, parent or child, sibling,
   grandparent, step-sibling; never a housemate) of the first 25 inpatients may visit: at most two
   per patient and 30 in all, only if they are at home, awake and free of work, school and care
   for the next 90 minutes. Each goes to the floor of the relative they came to see.
5. **Cars.** A licensed member away by car (farther than 1.2 km from home at work, college,
   school, a visit or on the road) takes a household car, owners first. The rest stay home. A
   driver away with no car left got a ride (`rides`).

## Integrity checks (`cast/check.rs`)

`violations()` must be empty for the CLI to succeed. It checks stat, trait, body and kit ranges;
capabilities against age; deputies' duty weapons; no armed child under 12; chronic flags; one
supplies record per occupied ordinary household and none for communal residents; building totals
equal to the household records; vehicle owners and drivers are licensed members of the vehicle's
household and the car is where its driver is; every person is where their plan puts them at the
start (visitors excepted, and checked to be free, adult kin on their patient's floor); hospital
stays, the schedule's overrides and the patient lists agree one to one; patients at the hospital
on valid floors with capped fitness; nobody bedridden outside hospital; sleep only at home, at a
handoff or as an inpatient; every child who needs supervision is in the same building and on the
same floor as the responsible adult; patient zero present exactly when the scenario has an
outbreak; and the lake rule recomputed. Negative controls flip one fact each.

## Results (release build, this container)

`python3 tools/phase3/cast_seeds.py --out /tmp/b3b3` (full output in the project files,
`engine-phase3/b3b3/`). Zero violations of the roster, the schedule and the cast in every run.

| map | seed | start | at home | out | on road | inpatients/ER/pz | inpatient floors | visitors | vehicles (per home) | no car | one shared car | cars away | rides | cast ms | total s | peak MiB |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| small | 1 | Fri 20:00 | 9,317 | 641 | 0 | 16/3/yes | 1:5 2:2 3:9 | 9 | 4,694 (1.32) | 232 | 930 | 283 | 21 | 23 | 0.16 | 20 |
| small | 1 | Wed 10:30 | 5,027 | 4,935 | 445 | 16/3/yes | same | 8 | 4,694 | 232 | 930 | 1,150 | 229 | 23 | 0.16 | 20 |
| east | 1 | Fri 20:00 | 8,570 | 313 | 0 | 14/2/yes | 1:14 | 9 | 4,186 (1.31) | 238 | 818 | 199 | 12 | 23 | 0.15 | 22 |
| east | 1 | Wed 10:30 | 3,955 | 4,939 | 640 | 14/2/yes | 1:14 | 8 | 4,186 | 238 | 818 | 1,884 | 611 | 22 | 0.14 | 22 |
| navarro | 1 | Fri 20:00 | 54,426 | 2,592 | 0 | 95/16/yes | 1:54 2:41 | 14 | 26,823 (1.31) | 1,464 | 5,285 | 1,934 | 177 | 167 | 1.16 | 79 |
| navarro | 1 | Wed 10:30 | 25,185 | 31,870 | 2,313 | 95/16/yes | 1:54 2:41 | 10 | 26,823 | 1,464 | 5,285 | 12,751 | 4,065 | 170 | 1.15 | 79 |

Navarro, seeds 1, 2, 3, 4, 5, 6, 7, 8, 11 and 42 at Friday 20:00 (mean [min, max]): 54,407 at
home [54,379, 54,426], 2,592 at work; median distance from home of those away 3.05 km [2.97,
3.17]; asleep 0.109; inpatients 95, emergency 16, visitors 15.3 [11, 23]; vehicles 1.32 per
household, 1,442 households without one [1,383, 1,489] (7.1%), 5,288 sharing one car; homes with
guns 8,113, guns carried 1,663 (deputies included); food 12.7 person-days per person (median);
chronic share of 60+ 0.349; veterans 1,995; marina known 2,645; cast 177 ms [157, 201] plus 16 ms
of checks; whole `zsim population` run 1.23 s [1.10, 1.44]; peak RSS 78.9 MiB (B3b.2: 70.6).
Seeds 19, 73 and 211 are held out for the final B3b review.

**Rare cases** (sum over the ten Navarro runs): 733 children with a neighbor or relative at the
start (night-shift parents); 50 patients who looked after a child before their stay (their
households were re-planned; 0 relief hires were needed for required posts); 1 visitor refused
because of work or care; 1,874 drivers who got a ride; 2,048 semis kept by trucker households;
nobody on the road on a Friday night (2,313 on the Wednesday-morning run); patient zero chosen in
every run.

One fixed-seed family per map (the review sampler's two-guardian pick) at both start times,
with relationships, jobs, places, the adult responsible for each child, distances from home, the
cars and the home's stocks, is in [engine-phase3-b3b3-families.md](engine-phase3-b3b3-families.md).

## Review fixes (PR 10, review 6405091503)

1. **Equipment follows the reconciled plans.** Admissions are chosen first (stream 7, reading
   only ages, sexes and jobs), the stays are applied once, and only then are stats, bodies, kit,
   duty weapons, household guns and semis derived from the final jobs. A relief deputy hired for
   the sheriff's minimum now has the duty handgun and 45 rounds. A new check caps each household
   at one gun, kept at home or carried by a member (duty weapons aside). Regression: every deputy
   on shift admitted at the start; relief is hired and equipped, guns conserved, all checks pass.
2. **The second vehicle needs a first.** Tested at (0, 1), (1, 0) and (1, 1) for every
   household. The old code drew the second independently, so it could supply a household's only
   car; Navarro now has 7.1% carless households instead of 4.1%.
3. **The start minute is truncated.** `start_hour` 23.999 is 23:59 of the start day (Friday and
   Sunday tested, including who is at work at that minute), never 00:00 of the same day.
4. **Supervised admissions are refused.** `cast.patient_min_age` below the night-supervision age
   (16) is rejected before anything is applied, as is any given stay for someone under 16. A
   patient is always placed as a patient, whatever their age; a 16-year-old inpatient is tested.

Regressions 1 and 2 fail on the pre-fix code (as does the shared-car count); 3 and 4 fail on the
old minute rule and the old acceptance.

## Deliberate differences from the Python generator

- **Visitors** are adult kin from the relationship graph (never a housemate by address), at most
  two per patient, only in visiting hours and when free of work and care, and on the floor of
  the relative they came to see. Python sent up to 30 household members to `patients[0]`'s floor
  at any hour.
- **No outbreak means no patient zero**, as the config documents ("patient zero never comes in").
  Python still put him in the emergency room.
- **Emergency patients** scale with the population and are taken from all remaining candidates
  under 75; Python took 16 from the next 400 by age, which gave none on the native Navarro roster
  (those 400 were all 75 or older).
- **Hospital stays are plan overrides**, so children whose carer is admitted get care from the
  B3b.2 ladder, and required posts are reconciled.
- **Bodies use fitness before the inpatient cap**, so a hospital stay never changes a body.
- **A deputy who owns the household gun keeps the duty handgun**; the household gun stays home.
  Python replaced the duty weapon.
- **Places come from the weekly plans** (handoffs, childcare, college, mobile work on the road),
  a household shares a floor at home, supervised children are on their carer's floor, and
  night-shift workers sleep by day. Python placed people by job type and drew floors per person.
- **Cars go with the member who drove** them. Python left every car at home.
- **Supplies are kept per household**; `building_stocks` sums them per building exactly once for
  B3c. Python added them straight onto the building, which loses which household owns what.

## Limitations and open points

- Vehicle ownership keeps Python's weights (93% have one, 60% of those a second when two can
  drive): 1.32 per household, below the roughly two of a typical Texas household, and 7% of
  households have none. On a weekday morning about a third of drivers away by car got a ride.
  `cast.vehicle_share` and `cast.second_vehicle_share` are the knobs; I have not retuned them.
- Few visitors (about 15 in Navarro): cross-household kinship is rare in the B3b.1 roster, and
  most inpatients' kin at home are asleep or caring for someone at 20:00. More would need
  cross-household family, which B3b.1 deferred.
- Stays live in the weekly plan, so a stay recurs in the plan's next week; B3c's live clock
  should treat it as one-off from the start minute. Patient zero's 6-hour emergency stay is a
  placeholder for B3c.
- East Navarro's hospital has two floors, so all its inpatients are on floor 1.
- The stats and traits use Python's formulas unchanged; they are not recalibrated.
- The peak RSS rose 8 MiB over B3b.2 (the cast arrays and one more care-link rebuild).
