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

**C4e.3 · Ongoing actions and rescuers** (`--through ongoing`, the end of stage 4)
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

## C4e.2 as built (cars)

`rust/sim-core/src/tick/traffic.rs` (stage `traffic`, after `walk`; `zsim step --through
traffic`).

- **Boarding.** A pending car trip (on foot in the street, moving, `rode = v`, the car parked
  where they set out) boards: the leader drives, the party they tow (tow chain order, to the
  car's seats) rides along (mode vehicle, `veh = v`; `tow` is kept, so the party arrives as one
  and a band's leader is credited only for those who came with them). The car leaves
  `parked_at` with a drive route to the target building, the exit (a destination exactly on an
  exit node, not for a commute) or the building nearest the place. No drive route, or the car
  is gone: the party walks (`rode = -1`, the slowest member's pace; the walk stage routes it).
  The routes for a tick's departures are asked for grouped by destination (same answers, the
  router keeps the tree).
- **`Traffic.step`** as Python has it: entering the network behind the last car (held while
  the first edge is full or wrecked), each edge's queue front to back (density slows it, the
  car ahead limits it, a decoy's horn crawls), moving on to the next edge (room, flow per lane,
  a wreck, roadblock throughput and inspection), `stuck`, fuel driving and idling, out of fuel
  (`out_of_fuel`) and `_siphon`, off-road cars across the fields and back onto a road (a new
  route, or the nearest building), positions of cars and riders.
- **The end of the route.** A car parks at its destination (±10 m), leaves the active set and
  its riders get out and arrive as the walk stage has it (`arrive_at_building`: the driver
  first, with the party they lead). A car headed for the line crosses it (unless the cordon or
  the screening holds it in the queue): everyone in it escapes together (`Evacuation.leave`
  with the riders as the party), `traffic.exited` counts them, an errand closes "left".
- **Crashes.** In dense, panicked, fast traffic (`crash_base × panic × density × driver
  skill`): the car is wrecked where it stands, the edge is blocked for traffic and for the
  router (`router.blocked`, `version`), the crash event and counter, a car alarm (sound field
  emitter, next tick's fields), `Utilities.on_crash` (its own rng; a pole down faults the
  feeder). The riders' rolls are made; what they mean (`Sim.kill`, `wounds.hurt`) comes with
  outcomes and is counted as deferred work (`traffic.crash_death`, `traffic.crash_injury`):
  everyone stays alive and in the car, and thinks again (`decide_now`).
- **Roadblocks** (`Sim.inspect_vehicle`): an infected rider found (0.45, or 0.25 concealed):
  `turned_back`, the car is pulled over (abandoned, off the road and out of the queue),
  everyone gets out on foot and thinks again.
- **Rerouting** (decisions, C4d): a rider choosing a new destination now gets a new route at
  once (`Traffic.reroute`: from the end of the car's edge, or from where it waits to pull out;
  none: the car keeps its old destination and route, and the decision counts as
  `decide.reroute_failed`, not `rerouted`), where C4d cleared the route for this stage to fill
  in. The destination changes only together with a route to it.
- **One tick, once** (review of 2339601): incidents (crash event, car alarm, power fault,
  where a roadblock drops its riders, where a dry car's driver looks for a car to siphon) use
  the point the car reached this tick (its edge and offset), not where it started the tick. A
  car held at the line (pulling out from a house on it, or at the front of the queue) tries
  once a tick and waits one tick a tick. Fuel for the distance driven is taken once and never
  below empty; a car that parked, crossed the line or was pulled over stands still (speed 0,
  no `stuck`). An off-road car burns fuel too: it goes as far as the tank takes it (twice the
  road burn), the engine dies once (`out_of_fuel`, a siphon if someone can) and it moves no
  further. A car on the road finishes the tick it runs dry in (fuel is taken per tick).

Deliberate changes from Python (each with a test; Python is a baseline only):

| Python | Here | Why |
|---|---|---|
| A car moves on one edge a tick | A car alone at the front keeps going while the tick lasts (≤ 64 links) | Short junction links (1 m) held an ordinary commuter for an hour on an empty road: the small county's 08:30 had 253 cars "stuck" 15+ minutes; commutes in 4,203 → 5,597 |
| A commute by car runs `arrive_at_building` | Goes in as a commute on foot does (`move_inside`) | A family car at the school gate formed a family group there and made everyone in it aware: 49 people aware on an ordinary morning |
| (walk stage) a child walked in by a commuting parent arrived | Goes in as a commute | the same: the aware families above came from here (C4e.1 fix, `walk.rs` followers) |
| A drive to work out on the road ending on an exit node crossed the line | Only a car headed for the line crosses; a mobile worker stops at their road spot | Two truckers left Navarro on an ordinary Monday at 08:00 |
| A car bound for a building whose road node is a crossing left the county | It parks there | the same |
| A car whose route to the line is empty from the start parked next door | It crosses | a house on the county line |
| An out-of-gas car drove on (fuel 0, engine off) | It stops in its lane (the cars behind wait) until someone siphons | a dead engine |
| Leaving a car kept `rode` (the car they came in) | `rode = -1` on foot (C4d's `leave_vehicle` too) | `rode` on someone in the street marks a car trip yet to pull out |

Not here (later): `Sim.kill` and wounds (outcomes); the viewer's route bends (`snap.bend`);
`V_STUCK` is never set (as in Python).

Tests: `rust/sim-core/tests/traffic.rs` (12): the_morning_drive (resume mid-drive; nobody made
aware, no family group, nobody leaves the county), the_road_out (1,000 cars for the line: a
67-car queue, 742 out in 40 ticks; with the cordon nobody gets out and cars wait at the line;
resume), a_wreck_blocks_the_road (resume with wrecks), a_roadblock_finds_the_bite, out_of_gas,
no_road_for_the_car, a_party_rides_together, and from the review of 2339601:
a_failed_reroute_keeps_the_trip (both ways: a car for a building told to go to a closed
crossing still parks there, nobody escapes; a car for the line told to go to a building behind
closed roads still crosses), a_wreck_happens_where_the_car_is (car, driver, event and alarm at
the interpolated point), one_try_at_the_line_a_tick (one hold and one tick of waiting a tick,
from a house on the line and at the front of the queue), a_low_fuel_arrival_stops (parked,
speed 0, empty tank), an_offroad_car_runs_dry (as far as 0.05 litres goes, one `out_of_fuel`,
then still). Checked after every tick: riders in their car,
in vehicle mode, standing where it is, in one car only, and everyone in a car among its riders;
a car on the road in its edge's queue exactly once and only there; parked cars listed once
where they are parked (a car left at the roadside at the start, `b = -1`, is parked nowhere);
the active set sorted and holding every moving or off-road car; no trip still waiting for its
car; occupancy a recount; fuel never below empty; parked, left, wrecked and gone cars at speed
0. CLI: `tests/test_phase3_c4e.py` (+2: cars drive and park, resume
mid-drive). Negative controls: the morning test fails on the old walk commute (49 aware), the
party test on the old line rule (the car left the county), the road-out test on the old empty
route (a driver parked next door). Each of the five review tests fails on 2339601's
traffic stage (destination changed; wreck logged at the old point; held twice in a tick;
parked at 3.6 m/s; 1,800 m off-road on 0.05 litres), and the new every-tick checks fail all
12 (negative fuel, parked cars moving).

Navarro smoke (`examples/c4e2_smoke.rs`, Monday 06:30, 36 ticks, all stages):

| Measure | no outbreak | 200 of the dead in town |
|---|---|---|
| cars boarded / riders | 15,329 / 22,905 | 13,174 / 19,673 |
| parked / commuted in / out on the road | 7,712 / 11,372 / 393 | 5,847 / 7,775 / 431 |
| peak cars on the road at once | 9,477 | 7,847 |
| crashes / escaped by car | 4 / 0 | 1 / 16 |
| traffic stage, ms/tick: median / average / max | 57 / 101 / 1,021 | 54 / 88 / 812 |
| peak RSS, one run | 523 MiB | 603 MiB |
| resume from the midpoint / BAD checks | identical / all 0 | identical / all 0 |
| aware at the end | 0 | 17,865 |

The busiest ticks are the 07:00-08:00 departures: each new destination is a whole-map drive
search (as in Python; Python's worst Phase 2 tick was 8.6 s). Bounding drive searches (as walks
are bounded) or a per-tick batch with a larger tree cache is the next speed step; not done here.
Cars wait at the network's entry when the first edge is full (10,820 waits in the rush hour):
a short link holds only its jam capacity (2 cars on a 1 m link) and a car that has just moved
onto an edge behind another stops there for the tick, so short links are bottlenecks.

## C4e.3 as built (ongoing actions, rescuers)

`rust/sim-core/src/tick/ongoing.rs` (stage `ongoing`, after `traffic`; `zsim step --through
ongoing`), with the dice of a fight in `tick/arms.rs` (`body.Arms`, `Weapon`, `combat.Target`,
`strike`, `put_down`; encounters in outcomes will use the same) and line of sight in
`tick/sight.rs` (`Sight.p_clear` on the grid the start already stores in `sim.watch.sight`).

- **Window fire** (`_shoot_from_building`): someone fighting from a building with the dead
  pressing its walls fires a volley every `window.every_ticks` (3): two rounds of fire, never
  more than the magazine or the rounds they carry, so many shooters a floor
  (`window.per_floor`). The dead at the walls first (shuffled, point blank), then those out in
  the street within `window.street_m` (60 m; `night_m` 40 at night; the gun's reach), each only
  with a clear line from the window (`p_clear`, from their floor's height; a crawler is low).
  To hit by skill, light, a bad arm and nerves (`arms.nerves`), the head pulled by skill and
  range, through the armor, damage to that part: the head (or the torso with
  `arms.torso_downs`) puts one down, a leg or the spine leaves it crawling. A gunshot at the
  building, remembered as theirs (`noises`, `b_noise_tick`), rounds counted (`rounds_fired`,
  `rounds_window`, `shots`), the dead put down counted (`zombies_destroyed`, `kill`,
  `special_down` for a special's story), a little more skill. Out of rounds: a gun and rounds
  from the house (`b_ammo_take`, the gun's kind by the building as when arming in decisions),
  else they stop and think again.
- **Fortifying**: the walls gain 1.2 + 0.25 x mechanic + 0.1 x fitness a tick, up to 2.5 times
  what they were built with, to hammering (a noise remembered every half hour), until built up
  or the time set runs out.
- **Foraging** by day: 0.01 x (survival + farming) / 2 food a tick (a house's yard at
  `humans.forage_house`, 0.5; not on an island or the lake), none at night; when the time is
  up they stop, a little better at it (`farming` +0.03). **Harvesting**: the standing crop comes
  in over the time set, into the building's food, to the combine's noise in the field;
  `harvest_end`.
- **Roadblocks** (`update_roadblocks`): a post is closed while a deputy stands within 80 m of
  it (on foot, not going anywhere) and the posts were not overrun.
- **Rescuers** (`_rescuers`): a rescuer in a car within 3.5 km of the place they answered a call
  from, with a big horde about (`z_far` over 30 in the car's cell), leans on the horn and leads
  it toward the major crossing farthest from that place (`decoy`); a car on the horn crawls at
  1.5 m/s (traffic already holds it to 1.4) until it stops or runs dry. A car on the horn is a
  decoy: `V.horn` is the set Python also keeps as `sim.decoys` (no new state). The crawl holds
  across junctions too (review of 142d937): a car on the horn goes through a junction no
  faster than 1.4 m/s and its time is counted at that speed, so a tick covers at most
  1.4 m/s x 300 s (Python, and this stage before the fix, capped only the first road: 3,742 m in
  a tick across five junctions in the test).

Deliberate change from Python (with a test):

| Python | Here | Why |
|---|---|---|
| A rescuer leans on the horn and sets the far crossing as the destination even with no road there (the route stays the old one, toward the horde) | Only with a route to the far crossing; otherwise they keep on as they were (`ongoing.decoy_no_route`) | The C4e.2 rule: a destination changes only together with a way there |

Tests: `rust/sim-core/tests/ongoing.rs` (9). Most run the stage alone on a prepared state
(`Run::ongoing_alone`) so decisions cannot change the action under test:
window_fire_at_the_walls (a volley every third tick, at most two rounds, the gunshot where they
stand and remembered as theirs, kills logged = the dead put down = the counter, out of rounds
with none in the house: stop and think again), windows_and_the_gun_rack (three windows on one
floor for eight shooters; a gun and its rounds from the rack instead of firing),
the_street_from_a_window (45 m: hit by day, out of reach at night, no clear line with heavy
clutter), fortifying_a_house, foraging_by_day (farm by day, not at night, half from a house),
bringing_in_the_crop, deputies_hold_the_roadblock (at the post, moved off, walking past,
overrun), a_decoy_leads_them_away (the far crossing, the horn, the crawl, also across a
junction in a traffic tick; the horn stops with
the car; no road there: no decoy, course kept), the_dead_at_the_walls (30 armed households at
night through every stage: counts agree, no negative rounds, resume exact). CLI:
`tests/test_phase3_c4e.py` (+1: the stage runs and resumes exactly). Negative controls: each of
seven mutations (no volley spacing, no window cap, foraging at night, roadblocks held after the
overrun, a decoy with no route, the horn left on, street fire past the gun's reach at night)
fails its test.

Navarro smoke (`examples/c4e3_smoke.rs`, Monday 06:30, 36 ticks, all stages through
`ongoing`, 200 of the dead in the biggest town): 27 volleys, 109 rounds, 26 put down, 13
crippled; 5,572 ticks of fortifying (107 finished); resume from the midpoint identical; BAD
checks (negative rounds, put-down count, horn on a stopped car, roadblock against its post) all
0. The stage takes 0.5 ms a tick (max 0.8). Peak RSS 703 MiB against 547 MiB for the same run
through `traffic`; the high-water mark is set by the smoke's own midpoint save (the encoded
state is the same size, 124 MB, in both), and before that save the runs stand at 426 and
416 MiB; without the dead in town the run through `ongoing` peaks at 523 MiB, as through
`traffic`. Allocator behaviour around the save, not stage data; not chased further.

## Open items carried from C4d (end-of-C audit)

Urgent decision bursts above the 6,000 cap; care handoffs for households 3497 and 1659 once
trips end; separate versus shared exits for rescue credit (`led_out`).

From the C4e.2 review: short-link congestion. Before changing capacity or flow, compare commute
completion and wait times by link length on the same ordinary and outbreak seeds.
