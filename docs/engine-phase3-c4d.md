# Engine phase 3, C4d: resident decisions

Status: **C4d.1 ready for review** (PR #19). C4d.2 follows after it merges.
Base: simulation-mobile at 51c9593 (C4c merged).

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

## Deferred to C4d.2

Raids and enclaves (groups other than family/band), intents, vehicles on the road, known bites
(isolate/conceal/confess, `know.shrugged`, carers), bunkers, lures, roadblocks with posts, and
radio rescue. A resident whose situation needs one of these is **not decided at all** this tick:
they are counted in the stage report and in `provenance.deferred_work` as `decide.<family>`
(since tick zero, carried across save and resume), and `decide_now`/`next_decide` stay as they
were, so C4d.2 picks them up unchanged. No other choice is substituted. Family and band groups
give nobody new information, physical access to a child or a completed rescue: a leader takes
only the followers who are in the same building, and help makes people aware only by telling
them (`HOW_TOLD`, from the helper).

## Notes

- No outbreak starts natively yet: combat and turning are not ported, so tests spawn the dead
  directly.
- `exit_target` is not persisted for the pending trip; movement will recompute it.
- Awareness granted by help uses `HOW_TOLD` with the helper as source.
- Python keeps `_refused` as an unsaved lazy attribute; Rust saves `_shun` (sorted) and prunes
  expired entries when read, so resume is exact.

## Tests

- `rust/sim-core/tests/decide.rs` (7): no danger no panic; the dead on their floor; refuges as
  heard; deferred situations wait (and stay counted across a save); who decides and when; a
  family held at a blocked door (12 families, two ticks, resume exact with the exit pending);
  the dead in town (30 ticks). Every scenario checks invariants each tick: departures only
  through a clear door, leavers moving and outside, towed people leave with their leader from
  the same building, tow links point at a living traveler on foot who is towed by nobody, no
  untowed small dependants, every follower present goes, no young child left alone at home by
  a carer's decision, occupancy equals a recount.
- `rust/sim-core/examples/c4d_smoke.rs`: the same checks on a real start (Navarro below).
- `tests/test_phase3_c4d.py` (2, CI): the CLI decides for people who see the dead; 20 ticks
  equal 10 + 10.

## Navarro (57,200 residents)

Smoke run: Monday 06:30 start, 200 of the dead placed in the streets of the biggest town,
96 ticks.

| Measure | Value |
|---|---|
| decide stage | 9.3 ms/tick average, 28.7 ms max |
| all stages, second half | 40 ms/tick |
| everyone aware at once | 49,344 decisions in about 300 ms |
| idle tick (nobody due) | under 1 ms |
| peak RSS, smoke run (96 ticks, plus the midpoint save in memory) | 458 MiB |
| peak RSS through decide (CLI, incl. writing the save) | 525 MiB (same as through routine) |
| resume from the midpoint | identical |
| left past the dead / broken tow links / children left alone / occupancy errors | 0 / 0 / 0 / 0 |
| residents deferred to C4d.2 | 0 |

Picks over the 96 ticks: stay 1,383; scavenge 551; reunite 417; flee 310; freeze 293; fortify
185; approach 171; hide 136; fight 85; evacuate 36. 1,210 departed; 117 waited to leave.
