# Phase 3 B3b.2: occupations, schools and weekly care

B3b.2 gives every resident of the B3b.1 roster a deterministic **planned week**: who works where and
when, which campus each student attends, and who is responsible for every dependent at every
15-minute step of the week. It reads the roster and the B3a world only; it never changes an age,
home, relationship or name. Live movement (where people actually are once the outbreak starts) is
B3c and later: this milestone only produces the plan and the API to override it (hospital stays).

Code: `rust/sim-core/src/pop/sched/` (`mod.rs` types and entry point, `profile.rs`, `sites.rs`,
`work.rs`, `school.rs`, `care.rs`, `check.rs`, `report.rs`, `file.rs`). CLI: `zsim population`
now builds the schedule by default (`--no-schedule` skips it, `--households H,H` prints readable
weeks) and exits 1 on any schedule violation. Tests: `rust/sim-core/tests/schedule.rs` and the
CLI test in `rust/sim-cli/tests/population.rs`. Sweep: `tools/phase3/schedule_seeds.py`.

## Time and streams

- Week minutes from Monday 00:00 (10080 per week), checked in 15-minute steps (672). Blocks may
  wrap past Sunday midnight; the Sunday 23:00 night shift ends Monday 07:00.
- Randomness: population root `[seed, 22]`, child 3 (`assign`: who works, college, jobseekers,
  age-18 school exception, school seating order, job matching) and child 4 (`care`: one shuffle of
  the household repair order). The care ladder itself draws nothing, so a hospital override replays
  without a stream. Names (child 2) are never read; a test renames everyone and gets the same hash.
- Schedule format version `b3b.2-1`; the profile hash is stored with it.

## What gets planned

**Activities.** Exactly `round(0.42 × N)` residents are employed (weighted selection by age band,
with a 0.7 factor for parents of children under 5). The rest are students, preschoolers, college
(45% of 18-22 non-workers, Mon-Thu 9-14 at Navarro College), jobseekers (4.5%), carers (adults
with a dependent and no job), retired or not working. 35% of 18-year-olds stay in high school.

**Jobs.** Eight sectors with Texas-like shares (industrial 15, retail 14, education 11, health 12,
agriculture 6, public 5, logistics/trades 10, other 27). Each building type has an on-site
capacity per shift (`onsite_share` of a floor-area proxy); shift families: 24-hour three shifts
(caps weighted 0.45/0.32/0.23), factory, retail 6-14/14-22 seven days, restaurants 10-16/16-23,
office, farm Mon-Sat. Mobile roles (truckers, line crews, delivery, home health) and remote work
take what the map cannot seat.

- **Essential minimums** are planned first, every day of the week, at each site the map has:
  hospital doctors 4/2/1, nurses 14/10/8, staff 12/8/5 (day/swing/night); nursing home 1 nurse +
  6/4/3 aides; sheriff 6/4/3; fire station 4 per shift; radio 2/1/1; depot 8/4/2; plus pharmacist
  and gun shop day cover and 6 water plant operators (`schedule.water.operators`). These are
  proposed weights for Preston to tune.
- A missing site is **reported** (`essential_absent`), never invented; unmet posts go to
  `essential_unmet`. East Navarro has no nursing home, radio station or depot and says so.
- Budgets: when a sector cannot seat its budget, Health/Public/Logistics keep their shortfall as
  mobile work, health overflow staffs office-building clinics (≤ cap/4), education overflow becomes
  bus/transport staff, and other sectors move up to +25% into sectors with room, then remote.
  All of this is counted in `sector_shortfall` / `sector_redistributed`.
- Matching: specialists (doctors, teachers, deputies...) are matched by 1.5 km worker cells and a
  gravity weight `1/(km+2)²`; farm residents first fill their own farm; generic workers pick a
  (site, role) group by count × gravity.

**Schools.** Buildings within 300 m with the same school name form a campus (colleges excluded).
Seats come from the floor area; a point-only or tiny school uses a typical Texas enrollment for its
band (elementary 550, middle 720, high 1100, other 300) and is flagged `estimated`. Students are
seated in a seeded household order; the score is distance plus 5 km per year outside the campus
grades, so a missing middle school falls back to the nearest elementary/high (`band_fallbacks`).
Siblings share a campus when that costs at most 2 km over each child's own best choice; otherwise
they split (`split_siblings`). Student seats are a separate count from shelter capacity: the
campus check is students ≤ seats and occupancy ≤ seats + staff space. Teachers (1 per 15), support
staff (1 per 30) and early/late extended-care staff are hired at every used campus; a student
nobody can seat within 45 km is `unplaced` with a reason and gets supervised care at home.

**Care.** Supervision is required for children under 12 always and under 16 overnight
(21:00-07:00); only adults care, and a remote worker counts only for children 5 and up. Each
household gets a grid of steps × dependents; gaps are filled by this ladder, repeated up to 12
times per household:

1. Before/after-school care at the child's campus (6:30-7:45, 15:15-18:30; capacity 1 staff : 15).
2. A childcare center (churches stand in for centers; Texas ratios 4/7/11/15/18 for ages 0-4,
   ≤ 90 seats each, within 20 km).
3. A shift swap with a coworker at the same site and role whose pattern fits the household.
4. A neighbor or relative backup (non-working adult within 6 km, one per child), with a handoff
   at the backup's home.
5. The guardian quits and the job is backfilled from jobseekers and non-workers.

Every responsibility is a `CareLink` (child, interval, carer, building, kind) at the same place as
the child. `hospitalize(person, start, len)` drops that person's overlapping blocks, re-runs the
ladder for every affected household, and backfills essential posts.

## Integrity checks (`check.rs`)

`violations()` must return nothing for a schedule to be written. It checks activity vs age, job
and site compatibility, work blocks matching the pattern, overlapping blocks, campus seats and
staffing, on-site occupancy by step (essential posts excepted), center ratios, that every care
link is an adult at the child's place, and every supervised step is covered. The tests flip one
fact at a time (negative controls) to show each check fires.

## Results (release build, this container)

`python3 tools/phase3/schedule_seeds.py --out /tmp/b3b2`

| map | seed | workers | sectors % ind/ret/edu/hlth/ag/pub/log/oth | mobile+remote | commute km med/p90 | hospital min day/swing/night | students/seats | band fallbacks | siblings split | school km med | childcare kids | swaps | handoffs | quits | care gaps | homes apart F10/F20/S10 | violations | sched ms | peak MiB |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| small | 1 | 4200 | 11/16/9/12/6/6/10/30 | 0.32 | 1.1/9.7 | 71/50/37 | 1921/2350 | 68 | 56 | 5.8 | 235 | 95 | 56 | 0 | 0 | 0.52/0.16/0.14 | 0 | 89 | 17 |
| east | 1 | 3747 | 19/18/9/12/6/6/10/20 | 0.24 | 3.6/15.7 | 31/21/16 | 1715/3217 | 0 | 0 | 15.9 | 222 | 53 | 40 | 0 | 0 | 0.60/0.09/0.12 | 0 | 70 | 20 |
| navarro | 1 | 24024 | 15/14/10/12/6/5/10/28 | 0.14 | 3.2/21.5 | 247/175/127 | 10979/21473 | 641 | 839 | 4.3 | 1524 | 315 | 284 | 0 | 0 | 0.61/0.11/0.15 | 0 | 799 | 70 |

Navarro seeds 1, 2, 3, 4, 5, 6, 7, 8, 11, 42 (mean [min, max]): employed 0.420 exactly; sectors
15.0/14.0/9.4/12.0/6.0/5.0/10.0/28.6; commute median 3.23 km [3.19, 3.31]; school median
4.27 km [4.15, 4.39]; unplaced students 0; band fallbacks 660 [641, 675]; childcare 1,473
[1,420, 1,524]; swaps 300 [277, 326]; handoffs 283 [251, 326]; quits 0; unresolved care steps 0;
violations 0; schedule 763 ms [728, 800] plus 120 ms check; peak RSS 70.6 MiB (whole
`zsim population` run). Every dependent who needs supervision is covered at all three snapshots
(9,510 of 9,510 in Navarro).

Snapshots (share of households with members in different places): Friday 10:00 0.61, Friday
20:00 0.11, Saturday 10:00 0.15. Friday morning splits because of school and work; Friday night
is mostly night-shift workers; Saturday is weekend retail, 24-hour sites and farms.

## Deliberate decisions

- Exactly 42% employed (selection, not a per-person coin) so every seed has the same workforce.
- Churches stand in for childcare centers (the map has no center tag). Capacity is estimated.
- Tiny or point-only school polygons get typical enrollments; the summary reports how many
  (`estimated_size_campuses`).
- The water plant (port of `utilities.py::_find_plant`) gets its operators here, so **B3c must
  not hire water operators again**.
- Planned places (`Place::Home | Building | Mobile`) are not live positions; B3c builds movement
  from them.

## Concerns for review

- The map has no middle schools, so about 660 Navarro students sit in a school outside their
  grade band, and about 840 sibling pairs split across campuses (mostly elementary vs high).
- The small synthetic map is short of workplaces: 32% of its workers are mobile or remote.
- The hospital still absorbs about 1,300 staff in Navarro (minimums 247/175/127 on shift).
- The quit-and-backfill rung is not needed in any bundled run, and no test forces it yet (the
  no-school test accepts it as one of the repairs). A targeted test is a cheap follow-up.
- Schedule build is 0.76 s for Navarro in this container; a phone will be slower. Fine at
  init, but worth watching in B4.
