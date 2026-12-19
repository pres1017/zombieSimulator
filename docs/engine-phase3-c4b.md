# Engine phase 3, C4b: refuges and how news of them spreads

This milestone follows `docs/rust-migration-priorities.md`. It ports the refuge update
(`Refuge.tick`), which runs after perception and knowledge. It stops before routines, decisions
and movement. Run it with `zsim step --through refuge`; the earlier stages can still be selected
on their own. Design context comes from `zombiesim/refuge.py`.

## What was implemented

`rust/sim-core/src/tick/refuge.rs` keeps **what is so** separate from **what each resident has
heard**.

**What is so** lives in `sim.refuge.places`, which is unchanged from the Python layout.

- **Designation.** This happens `announce_hours` after the alert.
  - **The hospital:** the largest hospital that is whole and has no dead inside, or failing
    that a clinic. Specialist offices are skipped.
  - **Shelters:** up to `shelters` schools or churches, each one picked where the most living
    people within `cover_m` are not yet near a named site.
  - **Safety:** both picks count the dead inside **as they are now**, after this tick's
    entries. The undead stage's recount was taken before those entries.
  - **Cost:** people are binned on a `cover_m` grid, so each candidate looks only at its own
    neighbourhood, never at the whole population.
- **Arrivals and prior occupants.** Whoever was inside when a site was named is recorded in
  `before`. A newcomer is recorded in `arrived` (`reached_refuge`). People who live or work at
  the site do not count as arrivals.
- **Peak.** The largest crowd seen inside, starting from the crowd present at designation.
- **Fall vs. orderly closure.** A site falls when `fall_z` of the dead are inside, or when the
  doors are broken and any of the dead are in. Both counts are current. It closes in order when
  the broadcast stops naming it, after `close_hours`.
- **Fall cause, from evidence only.**
  - `turned_inside`: someone recorded as turning there is among the dead inside.
  - `overrun`: the doors broke, or the dead inside were not people sheltering there.
  - `unknown`: neither of the above can be shown.
- **Delayed toll.** `toll_hours` after a fall, the stage counts who came (arrivals and those
  present at the fall) and who has died.

**What each resident has heard** lives in `sim.refuge.news`, a new lazy native field.

- There is one report per person and refuge. A report holds:
  - the status as told: open, closed or fell;
  - `as_of`: when it was true;
  - when the person heard it;
  - how: the broadcast, being there, told, or phone;
  - from whom.
- **Sources.**
  - **The broadcast**, on a set that works, names the sites still on the air as open.
  - **A contact:** someone awake on the same floor who has news.
  - **A relative** with typed ties, on the phone while the network holds.
  - **Being there:** people at a site who are awake see how it is: open, closed or fallen.
    Sleepers stay in the occupancy and toll records but keep what they knew until they wake.
- **Order within an update.**
  1. Status changes come first: a closure or fall that happens this tick is settled before the
     broadcast, so a site is never announced as open on the tick it closes or falls.
  2. Then the broadcast, contacts and phone calls.
  3. Then what people at each site see.
- **Ties.** Of two reports about the same moment, what the person saw for themselves wins.
- **Choosing a source.** For each site, a listener hears the freshest report available, from:
  - anyone awake on their floor, as it stood when the stage began; or
  - any awake relative, by phone.

  Equal freshness goes to the lowest id. One teller who knows nothing new never shuts out
  another who does.
- A report covers one place. Hearing of one shelter from a neighbour says nothing about another
  shelter, and nothing about how that shelter is now.
- A report is replaced only by a newer one (a later `as_of`). Stale reports stay, with their
  source and time.
- Tellers pass on what they knew when the stage began, so news never travels two hops in one
  tick. Each floor gathers its best report per site in one pass over the people there, with no
  pairwise scans.
- `sim.refuge.heard`, Python's flag, is set for exactly the people who have a report.

Not in scope here: travel, destination choice and the refuge's pull on decisions (`options`).
Hooks from later stages are not ported either. `on_turned` belongs to combat; until combat is
ported, `turned` stays empty and no fall is attributed to a turn.

## Intentional changes from Python

| | Python | C4b |
|---|---|---|
| Knowledge | one flag ("has heard where to go"), and decisions see every site's true state | one report per site, with status, time and source; stale reports kept |
| Spread | same building; household phone | same floor, awake; typed kin by phone (the household only on starts without ties) |
| Safety counts | `z_in_b`, the recount before this tick's entries | the dead inside now |
| Fall cause | `overrun` whenever no turned person is found | `overrun` only with evidence; otherwise `unknown` |
| Shelter choice | every candidate measured against every person | grid neighbourhoods; same rule and tie-break |

## Schema

- `sim.refuge.news` is a 7-column table: person, building, status, as_of, heard tick, how and
  from. It is sorted by (person, building).
- It is absent until someone first hears of a refuge.
- On a pre-C4b state, `heard` may be set with no reports. That means the person has heard of
  refuges, but which ones is unknown. Such people pass nothing specific on.
- The new hash reads older files through `tickzero.PREVIOUS_HASHES`, including C4a's
  `636dc44b…`.
- The Rust codec gains 7-tuples.

## Correctness and determinism

`tests/test_phase3_c4b.py` has 17 tests and runs in CI. Movement is not ported, so arrivals,
departures and deaths are made by patching the state.

- **Disabled refuges:** nothing is named, heard or logged.
- **No eligible site:** nothing is named, and nobody hears anything.
- **Designation counts the dead inside now:** a hospital with a fresh entrant is passed over.
- **News of one place is only that place.** A and B have each seen a different shelter. C learns
  only X, from A, with A's `as_of`. D learns only Y, from B. Nothing reaches anyone by broadcast
  or phone.
- **The broadcast needs a working set:** power on gives broadcast reports, all of them open;
  with the grid down and no radios there are none.
- **Kin by phone, not housemates:** a separated ward is called by their guardian, and an
  unrelated housemate is not called. On a legacy start, the housemate is called.
- **Closure and stale news.** Someone who left keeps "open" as of when they left. Those still
  inside see "closed". The broadcast stops naming the site. A save/resume across the closure
  equals the uninterrupted run.
- **A breach on the update tick, and the toll.** The site falls on the first update with the dead
  inside, cause `overrun`, and those inside see it fell. The toll counts two patched deaths. A
  save/resume across the fall equals the uninterrupted run.
- **One household, two pictures:** traced or not, the run is identical.
- **Two runs are the same.**
- Review fixes added these tests:
  - a site closing this tick is not broadcast as open, to a radio at home or one at the site,
    with resume across the closure;
  - the same on the tick a site falls;
  - a sleeper keeps the old report through the closure and sees it closed on waking;
  - two tellers on one floor with two sites: each passes on their own;
  - a newer closed report beats an older open one, with both id orders;
  - the peak counts the crowd present at designation, even after half of them leave.

Invariants run in every scenario:

- every report is about a named site;
- a broadcast report says "open";
- broadcast and witness reports have no person as their source;
- a person-to-person report names someone who has a report of that site at least as recent;
- `heard` is set for exactly those with a report.

The full Phase 3 suite passes (274), as do fmt and clippy `-D warnings`.

## Performance

Setup: 72 ticks with the alert at tick 0, so the sites are named at tick 24, with 1,000 and 8,000
dead. The refuge stage runs on even ticks.

| map | refuge ms/tick (average) | naming, once | sites considered | distance checks | peak RSS |
|---|---|---|---|---|---|
| small | 0.5–0.7 | 1.3 ms | 12 | 49 k | 94–103 MiB |
| East | 0.3–0.7 | 1.2 ms | 17 | 38 k | 110–117 MiB |
| Navarro | 3.6–6.4 | 61 ms | 124 | 3.6 M | 543–559 MiB |

- In the first draft the report table was rebuilt as a tree on every update, which cost Navarro
  about 6 ms per tick. The stage now keeps the saved sorted table and records the tick's changes
  in a hash, then merges them once.
- The remaining cost is linear in the number of residents: the broadcast, floor and kin passes.
  Choosing the freshest source per site added about 0.5–2 ms per tick on Navarro.
- Arrivals are batched: one binary search per person and one sort per tick. The toll list is
  built only once the toll is due.
- Raw results are in the project files under `engine-phase3/c4b/`.

## One household

Trace: project files `engine-phase3/c4b/household-trace.json`, small map. Resident 3 and
resident 5 are a guardian and their child.

- **Resident 3** is at home with the power on. At tick 2 they hear the broadcast name four sites,
  all as open: the hospital and three shelters (`how=alert`). Each broadcast they hear later
  refreshes `as_of`.
- **Resident 5** is out across town. They have no set, nobody on their floor, and the phones are
  down. Through tick 11 they have heard nothing, even though their guardian knows all four sites.
- Why the pictures differ: only resident 3 had a channel. With phones up, the guardian could have
  called, and resident 5's report would then read `phone`, from resident 3.

## Limits and risks

- When the broadcast reaches someone, it names every open site at once, as a real broadcast list
  would. Contacts pass on everything they knew. A per-report "which site was mentioned" draw
  could make spread sparser; this is a calibration question.
- Broadcast, talk and phone probabilities are Python's values (0.05, 0.08, 0.04 per even tick),
  with the floor rule replacing the building rule.
- Arrivals and deaths come only from patching until movement and combat are ported.
- The report table can hold one row per person and site (up to 4 sites per person on these
  maps). A cap or summarising old reports is the lever if memory matters later.
