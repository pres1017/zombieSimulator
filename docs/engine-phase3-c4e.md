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

## Open items carried from C4d (end-of-C audit)

Urgent decision bursts above the 6,000 cap; care handoffs for households 3497 and 1659 once
trips end; separate versus shared exits for rescue credit (`led_out`).
