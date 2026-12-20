# Phase 3 · C4e — the living move: walking, look-ahead, traffic, ongoing actions, rescuers

The rest of stage 4 of `Sim.step`, after `_decide`:

```
self.actions.tick_walkers()   # actions.py:425
self._look_ahead()            # sim.py:1222
self.traffic.step()           # traffic.py:153
self.actions.tick_ongoing()   # actions.py:687
self._rescuers()              # sim.py:2774
```

Once this is in, the trips that routines (C4c) and decisions (C4d) start actually go somewhere and
end: people arrive, followers come in with their leader, cars leave their parking spot, queue,
jam, crash and park again, and the county line takes those who reach it. The pending-trip form
those stages leave (`b = -1`, mode walk, `moving`, target and destination set, no `path`, `rode`
naming the car for a car trip, party members towed by the leader) is the hand-off.

## Proposed split (stop for review after each)

**C4e.1 · On foot** (`zsim step --through walk`)
- Route planning for a pending walk on its first step: `_land_route` / `_walk_roads` (roads in
  and between towns; straight across country for short hops, when fleeing or slipping away to
  the farms; never through water), the island marina and boat legs (`take_boat`). Uses the
  milestone A router.
- `tick_walkers`: the slowest-of-party pace (`_slowest`, every third tick), up to ten
  waypoints a tick, night pace, followers kept within a few metres of their leader (and
  released when the leader is gone or not on foot), arrival (`arrive_at_building`,
  `move_inside` for a commute, `reach_county_line`), and what arrival sets off (lock away a
  bitten member on arrival, a band reaching its exit).
- `_look_ahead`: turning back from a door the dead are milling around (`_shun`,
  `turned_from_door`), with the dash distance.
- `stealth.stop_at_hordes` if the start has stealth on.

**C4e.2 · Cars** (`--through traffic`)
- `traffic.step`: a pending car trip boards its car (`depart`), cars route and drive the road
  graph, queues per edge, jams and `stuck`, crashes, fuel, the cordon and roadblocks at the
  county line, off-road cars across the fields, arrival and parking (`parked_at`), leaving a
  car (`leave_vehicle`). Rerouting from decisions (`V.dest_b`/`dest_exit` with the route
  cleared) is already the hand-off.

**C4e.3 · Ongoing actions and rescuers** (`--through living`, the end of stage 4)
- `tick_ongoing`: shooting from windows at the dead pressing the walls (and taking ammunition
  from the house), fortifying (hit points, hammering noise), foraging, harvesting, deputies
  outdoors at roadblocks (`update_roadblocks`).
- `_rescuers`: a rescuer near a big horde leans on the horn and leads it to the far exit.

## Checks

As in C4c/C4d: invariants after every tick in the Rust tests (nobody in two places, occupancy a
recount, towed people beside a living leader on foot or released, car riders in the car and
nobody else, no child left alone by a trip ending, seats, nobody walks through water), causal
tests for what each traveler could know, exact save/resume mid-trip, a Navarro smoke (morning
commute and an outbreak in town over a day), and per-stage timings and peak memory.

Python remains a behavioral baseline only (docs/rust-migration-priorities.md).

## C4e.1 as built (on foot)

`rust/sim-core/src/tick/walk.rs` (stage `walk`: walkers, then followers, then the look ahead)
and `tick/walk/arrival.rs` (what arriving sets off). CLI: `zsim step --through walk`.

- Routes are planned on a walker's first step (`plan`/`route`/`land_route`/`walk_roads`) with
  the milestone A router, held in `Run.nav` (not state; synced to the road closures when
  `router.version` changes). Island and marina legs, boats (`take_boat`; no boat = that door
  shut for good).
- A trip to the county line is recognised by its last waypoint being an exit node, so no
  `exit_target` field is needed. Python's permanent `_refused` is kept in `sim._shun` with
  "until" = i64::MAX (Python's `refused_for` unites the two anyway).
- Arrival: an enclave's gate (`Social.gate`: family, skill, what they bring, under 13, the
  leader's compassion; turned away = grudge, shut out, that door shut for good), no room, a host
  at a home's door (`_host`/`_admit`: owes them for taking them in, or a grudge), in at a random
  floor with whoever they lead, visited kinds, places learned, then by purpose: scavenging
  (`_loot`: drink, room for water, what fits on their back and in the car they came in, guns and
  ammunition, medicine, a bare place remembered as dry), medicine at a clinic (`_loot` meds
  only), an errand's stop (`Intents.arrived` for food and water runs: collect, on to another
  place if bare, home, hand it over, `errand_end`, trust of those who waited). Then a band
  reaching safety ends, the family group here is joined or formed, a bitten member is locked away
  on arrival.
- The county line: cordon roll, screening with the evacuation rng, then out (departures queue,
  an open errand closed as "left"). The party is the leader's whole living tow chain (a child
  behind a parent behind a band's leader), collected once before anyone leaves, nearest first
  and in id order: one roll, one screening and one escape for all of them.
- `_slowest` every third tick: a leader running from the dead with someone too slow either
  leaves them (stopped, grudge, shut out) or waits (`waited_for`), once a day per pair
  (`actions._chose`).
- `_look_ahead`: turning back from a door the dead are around (`_shun`, 12 hours).
- `Stealth.stop_at_hordes` (stealth is on by default): no walking through a 100 m cell as
  thick with the dead as `stealth.horde_cell_n`. Each leg is looked along every ~50 m before it
  is walked, so a walker stops where they meet the horde, before any waypoint, door, scavenging
  or county line beyond it, and the distance walked is the way to the stop. Those fleeing, or
  who set out inside such a crowd, are not held (`walk.horde_stops`). (Python checks the
  straight line from the tick's start to its end, after arrivals have run.)
- A party waiting for its car (leader and passengers with `rode` set, not yet pulled out) is
  the traffic's: no slow-member choice, passengers stay put and cover no distance.
- Followers of followers are placed from the head of the chain down.
- Water: leaving the island the first leg is by boat, so the boat is taken when the trip is
  planned (none at the dock: no trip); a boat leg behind them is dropped. Water in the way with
  no road around it is no way at all (`no_way`): they stop, decide again, and keep away from
  that place for a day (Python walks straight across).
- A band reaching safety: only those who came in with the leader are saved (`band_safe`,
  `saves`); someone left behind on the way is not.
- New lazy save fields: `sim.social._drops` (trust falls from their peak, for
  `max_trust_drop` and broken bonds) and `sim.actions._chose`. Schema b5e4781b; b9d2c77b is read
  via PREVIOUS_HASHES.

Deliberate differences from Python:
- An errand runner sent on (to the next place, or home) keeps that trip: Python clears the
  target right after sending them, so the runner only got home via the errand watcher.
- Car trips wait for C4e.2 (`walk.awaiting_car`).

Deferred (counted in `provenance.deferred_work`): wound care on arrival (`walk.treat`, with
wounds), a raid's fight and its return (`walk.raid`, `walk.raid_returned`, with combat).
Trade and scout errands are not opened by any ported stage yet. Stealth's door check
(`at_the_door`) is part of leaving a building past the dead, which waits for combat.

Fixed on the way: `decide::learn` appended to a resident's known places without keeping the set
sorted, so a save could hold an unsorted set (the Python comparator rejects it); the walk
tests now check sets are sorted after every tick.

Tests: `rust/sim-core/tests/walk.rs` (13: the morning walk, the dead in town, food runs that
come home, scavenging, the county line, leaving the slow behind, an enclave gate, a horde in
the way, a horde before the door on a bent route, a car party waiting for traffic, only the
rescued count, leaving the island takes a boat, no way across the water; invariants
after every tick and exact resume mid-walk), `tests/test_phase3_c4e.py` (2, CI),
`rust/sim-core/examples/c4e_smoke.rs`.

Navarro (57,200 residents; Monday 06:30, 200 of the dead in the biggest town, 96 ticks):

| Measure | Value |
|---|---|
| walk stage (after the review fixes) | 14.7 ms/tick average, 69.7 ms max (before: 11.7 / 61.7) |
| all stages, second half | 58 ms/tick |
| peak RSS, first run (walk router built) | 514 MiB (C4d: 458) |
| resume from the midpoint | identical |
| BAD: occupancy / inside nowhere / walker inside / route destination / tow link / tow far / too fast | all 0 |

Over the 96 ticks: 10,918 routes, 2,513 arrivals, 2,204 commutes in, 532 followers in, 449
scavenging stops, 134 taken in and 99 refused at a door, 8 left behind and 91 waited for, 5
turned back from a door. About 10,000 people a tick wait for a car (C4e.2).

## C4e.2 plan (cars and traffic)

Stage `traffic` after `walk` (`zsim step --through traffic`), `rust/sim-core/src/tick/traffic.rs`:

- Boarding: a pending car trip (leader on foot with `rode = v`, the car still parked where they
  set out) boards as `Traffic.depart` does: the leader and the party they tow (to the car's
  seats) take their seats (mode vehicle, `veh = v`, tow cleared), the car leaves its parking
  spot with a drive route to the building, the exit, or the building nearest the place they
  were going. No drive route: the party walks instead (the pending trip becomes a walk).
- `Traffic.step`: entering the network, each edge's queue front to back (density slows it,
  the car ahead limits it), moving on to the next edge (room, flow per lane, a crash blocking
  it, roadblock throughput and inspection), arrival and parking (`arrive_at_building` for each
  rider, as C4e.1 ported it), the county line (cordon and screening, then out together),
  `stuck`, fuel burned driving and idling, out of fuel and siphoning, off-road cars across the
  fields back to a road, positions of cars and riders.
- Crashes: in dense, panicked, fast traffic; the wreck blocks the edge (and the router's
  closures), a car alarm, the utilities' chance of a downed pole, the crash event and counter.
  What happens to the people inside (a death, wounds) needs `Sim.kill` and wounds, which come
  with outcomes: the draws are made, the outcomes are counted as deferred work
  (`traffic.crash_death`, `traffic.crash_injury`) and everyone stays alive and unhurt.
- `Sim.inspect_vehicle` at roadblocks (deputies find a bite: everyone out).

Checks after every tick: every car's riders are in it and nobody else is; a car on an edge is
in that edge's queue exactly once and queues hold only moving or stuck cars; queues never
exceed capacity; parked cars are in `parked_at` and nowhere else; riders stand where their car
is; occupancy a recount. Exact resume mid-drive, a Navarro rush hour and outbreak smoke, and a
county-line exodus with a jam.

## Open items carried from C4d (end-of-C audit)

Urgent decision bursts above the 6,000 cap; care handoffs for households 3497 and 1659 once
trips end; separate versus shared exits for rescue credit (`led_out`).
