# Engine phase 3, C4d: resident decisions

Status: **C4d.1 and C4d.2 ready for review together** (PR #19; Preston asked for both halves
in one review). Base: simulation-mobile at 51c9593 (C4c merged).

## Where it runs

Stage `decide` (`rust/sim-core/src/tick/decide.rs`) comes right after routines, as
`sim._decide` (`sim.py:1035`) does, and before walkers move. The stage stops there: no
movement, traffic, combat or needs. Run it with
`zsim step IN --ticks N --through decide [--native F] -o OUT`.

## What C4d.1 covers

1. **Who decides:** alive, aware, not dependent, not escaped; urgent (`decide_now`) or due
   (`next_decide`) and awake; walkers under way only when urgent; at most 6,000 a tick, urgent
   first.
2. **Short cuts** (`ai.decide`): immobile and locked-away residents (+48 ticks), followers with
   nothing near, the quiet spot (`_quiet`), the same place and danger as last time (`_sticky`).
3. **Situation** (`context`): the dead in the building and on the floor, pressure and breaches,
   near/far danger, nerve, night, food and water days, group and leader, family apart, home,
   days since the outbreak, rural.
4. **Options:** stay, seek a better shelter, fortify, hide, flee, fight, freeze, help, approach
   (confused), follow, leave a group, reunite, go home, evacuate, refuges, scavenge, seek medical
   care, a stronghold, a safe place, go rural, join, forage, harvest. Targets are resolved
   lazily, as in Python, and an option with nowhere to go is dropped.
5. **Choice:** commitment bonus, the nerve cut, keeping the plan (`mind`), a weighted pick from
   `sim.rng`; `decide` events (`run.log_decisions`, `run.log_why`).
6. **Memory:** plan, previous plan, where they set out from, scares (`_shun`, saved sorted),
   when to think again.
7. **Start** (`actions.start`) for these actions, including arming (`armed` event), learning of
   a place (`learn`), helping (a new "band" group; the vulnerable become aware, told by the
   helper; trust +1.5 "led us out"), leaving a group, leader hand-over and dissolving a group.
8. **Family and band groups** formed by perception (C4a) and by help: followers follow, a
   leader who sets off takes every follower who is with them.

### Trips

A resident who sets off is left with a pending trip, exactly as routines leave one: outside
(`b=-1`), walking, moving, target building, destination and speed set, no route (followers towed
by the leader). Movement plans and walks the route.

**Leaving past the dead:** when the dead are inside or pressing at the door of the resident's
building, the resident keeps the plan but stays inside, counted there, with the target and
destination set and `moving=false` (`decide.waiting_to_leave`). Followers stay with them. Being
held tells the resident nothing new: no scare, place or knowledge is recorded because of the
block itself. (What the resident already senses comes from the context, as in Python: the dead
anywhere in their building and pressure at the doors count towards danger.) Movement and combat
recheck the door before resolving the exit once, taking the followers who are with the leader
then.

A family trace from `a_family_held_at_a_blocked_door` (small county, Monday 21:00, one of the
dead placed on their floor; `cargo test --release -p sim-core --test decide
a_family_held_at_a_blocked_door -- --nocapture`):

```
tick 0: family in building 69:
  17 age 33      flee b 69 floor 2 target 1487 moving false tow -1 group 2
  18 age 33    follow b 69 floor 2 target -1 moving false tow -1 group 2
  19 age  7    follow b 69 floor 2 target -1 moving false tow -1 group 2
```

The family saw the dead and formed a group (perception). The leader chose to flee to building
1487, but the dead are inside, so all three stay in building 69 with the exit pending. The
next tick and a resume from the save after the first tick are identical.

Someone towed has no destination of their own, as in Python: they are carried along with a
traveler on foot, who may stop in the street (hiding there, say).

### Hidden information

Refuge options use what the resident heard about each refuge (C4b news, status OPEN), not the
true state, except for the refuge they are standing in. The Python occupancy check was dropped
because it reads hidden information.

## Groups give nothing for free

Family and band groups give nobody new information, physical access to a child or a completed
rescue: a leader takes only the followers who are in the same building, and help makes people
aware only by telling them (`HOW_TOLD`, from the helper).

## What C4d.2 adds (people and crises)

Each is a port of the Python option and of what `actions.start` does with it. Movement,
traffic and combat carry the results out later; nothing here moves anyone along a road.

- **Raids and enclaves** (groups made by the social stage, not ported yet: the tests make
  them). A raid leader on the road keeps going while the dead are not on them (+12 ticks,
  `decide.on_a_raid`); on a clearing party the fight is favoured (x2.5, nerve x0.7) unless the
  crowd is more than four per member. In an enclave: staying at its base counts more (x1.5);
  its leader away from it heads back (seek safety, 8.0); no better shelter, stronghold, safe
  place or the country for its members; its leader neither walks out at the line nor goes home
  at recovery. A raid starts as a pending trip to its target.
- **Errands** (`intents.py`). Someone fetching for others keeps going (+12), a scout keeps on
  (+6) (`decide.on_an_errand`). A group's leader who decides to scavenge, with a grown-up of
  theirs to mind the place, goes alone on a food or water run: the errand is saved
  (`intents.of`, `busy`, `counts`, an `errand` event), nobody is towed along, and the others
  stay; if someone is already out for it, the leader stays.
- **Bites.** Knowing what a bite means (`know.level` >= 2 and not only from fighting, or as
  Python without the `know` block): isolate (shut away, those in the building trust them
  more), conceal (and carry on), confess to the group, whose answer stands: locked away, or sent
  off (out of the group, to the nearest shelter away from the dead; `exiled`). On foot or in a
  car, the lock waits for the next building (`lock_on_arrival`). A bite thought to be only a
  bite (`know.shrugged`): see it seen to or go home; with the fever, lie down or get home to
  bed; whoever sits with them stays.
- **In perception** (`Know._bites`, `Know._loved_ones`, deferred since C4a): the fever comes at
  `fever_at` of the time to turning (`fever`), someone of theirs who doesn't know what it means
  sits with them (`sat_with`, moved to their floor), and someone who does know sees it for what
  it is (`recognised_bite`), or they realise it themselves (`realises_bite`). A relative who sees
  a husband, wife, child or parent who has just turned rolls once (`know.rolled`) and may go to
  them (`went_to_turned`, an approach). Kin are the native relationship ties (C4a), as for the
  rest of perception.
- **Cars on the road.** Stuck: wait (engine off if they know about sound), go off-road in a
  pickup or truck (`Traffic.start_offroad`: the nearest quiet minor road within 3 km, not
  across water, `offroad`), or get out (`abandon_car`: everyone out where the car stands, the
  car abandoned and empty, the driver's group walking with them, anyone else deciding for
  themselves). Fleeing from a car gets everyone out. Someone in a car who picks a new
  destination changes the car's (`V.dest_b`/`dest_exit`, route cleared for the traffic stage,
  `decide.rerouted`).
- **Bunkers.** With the dead on their floor or at the doors and none on the ground floor: down
  into the bunker under the building, with the followers there (`bunker`).
- **Lures.** Under siege, someone who knows how sound draws the dead throws tin cans 380 m away
  from where the dead are coming from: the sound is heard from the next build, and remembered
  as theirs (`noises`, for tracing a horde back to them).
- **Roadblocks.** Deputies, in the first three days, while a post has fewer than three: to a
  spot within 20 m of the post with the fewest.
- **Radio rescue.** A call for help (`help_calls`, made by a later stage) is answered only by
  someone who heard it (a radio of their own, or one in the building), has a car there, is not
  in the caller's group, trusts the caller enough or is that kind of person, and is within
  20 km of a call made in the last 24 ticks.

With C4d.2 nothing is deferred any more: `decide.deferred.*` is gone, and so are the
`know.loved_ones`/`know.bites` deferral counts of C4a.

### Differences from Python, on purpose

- A food run leaves the others only with someone of 18 or over (`pop::ADULT_AGE`, as routines
  count adults); Python counts 16.
- The `isolate`, `locked_away`, `fever` and `sat_with` events carry no `room`: rooms
  (`interiors`) are for the viewer and the story and are not ported.
- A deputy's `target_b` ends at -1 after the trip starts (the post index is replaced by the
  trip's destination building, none), as in Python.

## Notes

- No outbreak starts natively yet: combat and turning are not ported, so tests spawn the dead
  directly.
- `exit_target` is not persisted for the pending trip; movement will recompute it.
- Awareness granted by help uses `HOW_TOLD` with the helper as source.
- Python keeps `_refused` as an unsaved lazy attribute; Rust saves `_shun` (sorted) and prunes
  expired entries when read, so resume is exact.

## Review fixes (C4d.1 blockers)

- A party travels as one. A pending car trip that is re-decided keeps its party and car
  (`decide.rerouted`); a car is taken only if the whole party fits; on foot, a member who cannot
  walk keeps the party in place (`party_cannot_walk`). After the stage every tow follower shares
  the leader's car and destination, a leader back indoors brings the party in
  (`party_back_in`), and someone stopped in the street has no car waiting (`car_called_off`).
  Checked after every test tick and in the Navarro smoke (`BAD:tow_rode`).
- Reunions by kin and expectation. Only household members with a typed kin tie (or the
  partner) count as family apart; apart means not seen with them (same building, car or
  group). The meeting point is where the weekly plans put a child now (or home), never their
  unseen building. Legacy starts without typed ties: the household stands in.
- Unseen places do not steer. Supplies are judged by what anyone would expect (a shop's usual
  shelves from the start's `Supplies`, a household pantry, visible water), never actual stock;
  crowding, breaches and the dead at a place count only within sight (900 m) for supplies,
  medical help (remote: staff and medicine by kind of place), shelters, safe places and finding
  people. A place found bare is still remembered dry.
- Thanks once out. `help` forms the band and warns the others, but "led us out" trust is owed,
  not given: a band's `party0` (otherwise a raid field) holds who is still owed and is saved
  with the band; it is paid once both are actually out together (`led_out` event), and dropped
  for anyone who died, left the band or stayed behind. Intentional divergence: Python credits
  at the offer.
- Off-road only at the wheel. Only the driver (first rider, as in Python's traffic) is offered
  taking a stuck pickup or semi across the fields, on their own skill and cooldown, and the
  event names them; a passenger who picked it before this fix waits instead. Python lets any
  occupant choose it (a deliberate divergence). Test `only_the_driver_goes_offroad`.
- Regressions: `a_party_travels_as_one`, `reunions_by_ties_and_plans`,
  `unseen_stock_does_not_steer`, `thanks_once_out` (each fails on the code before its fix).

## Tests

- `rust/sim-core/tests/decide.rs` (14), every scenario checked after each tick (below) and
  resumed exactly:
  - C4d.1: no danger no panic; the dead on their floor; refuges as heard; who decides and
    when; a family held at a blocked door (12 families, two ticks, resume exact with the exit
    pending); the dead in town (30 ticks).
  - C4d.2: bitten and knowing (isolate, conceal, confess follow through; nobody who doesn't
    know does any of it); only a bite (fever, someone sits with them, a carer who learns sees
    it); a house under siege (lures from those who know about sound, 300 to 460 m out; down into
    the 7 bunkers); stuck on the road (wait, off-road only in pickups, abandoned cars empty);
    roadblocks and radio calls (guards to a spot at the post; only those who could hear and
    drive answer; an old call, nobody); raids, enclaves and a confession; a food run (alone,
    the errand saved, someone grown minding the place); going to a turned loved one (once per
    pair, only to their own).
  - Checked after every tick: departures only through a clear door; leavers moving and
    outside; towed people leave with their leader from the same building; tow links point at a
    living traveler on foot who is towed by nobody; no untowed small dependants; every follower
    present goes with a leader who sets off (a food run excepted, with a grown-up staying); no
    young child left alone at home by a carer's decision; whoever is in a car is among its
    riders and nobody else is; occupancy equals a recount.
- `rust/sim-core/examples/c4d_smoke.rs`: the same checks on a real start (Navarro below).
- `tests/test_phase3_c4d.py` (2, CI): the CLI decides for people who see the dead; 20 ticks
  equal 10 + 10. `tests/test_phase3_c4a.py`: a relative next to someone who turned now rolls for
  them (no longer deferred).

## Navarro (57,200 residents)

Smoke run: Monday 06:30 start, 200 of the dead placed in the streets of the biggest town,
96 ticks.

| Measure | Value |
|---|---|
| decide stage (C4d.1 + C4d.2, after the review fixes) | 10.4 ms/tick average, 32.0 ms max |
| all stages, second half | 40 ms/tick |
| everyone aware at once | 49,344 decisions in about 300 ms |
| idle tick (nobody due) | under 1 ms |
| peak RSS, smoke run (96 ticks, plus the midpoint save in memory) | 458 MiB (same with C4d.2) |
| peak RSS through decide (CLI, incl. writing the save) | 525 MiB (same as through routine) |
| resume from the midpoint | identical |
| left past the dead / broken tow links / tow follower in another car than the leader / children left alone / occupancy errors | 0 / 0 / 0 / 0 / 0 |

The smoke run's picks are the same with C4d.2 (none of its situations arise there: no raids,
cars on the road, bites or calls without the stages that make them). Picks over the 96 ticks:
stay 1,383; scavenge 551; reunite 417; flee 310; freeze 293; fortify
185; approach 171; hide 136; fight 85; evacuate 36. 1,210 departed; 117 waited to leave.
