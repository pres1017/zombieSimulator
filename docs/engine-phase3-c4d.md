# Engine phase 3, C4d: resident decisions (proposed scope)

Status: **draft, scope proposal only.** No engine code yet. Base: simulation-mobile at 51c9593
(C4c merged).

## Where it runs

In the tick, decisions come right after routines (`sim._decide`, `sim.py:1035`), before walkers
move (`actions.tick_walkers`). The stage stops there: no movement, traffic, combat or needs.

## What the Python stage does

1. **Who decides:** alive, aware, not dependent, not escaped; urgent (`decide_now`) or due
   (`next_decide`) and awake; walkers already under way only when urgent; at most 6,000 a tick,
   urgent first.
2. **Short cuts** (`ai.decide`): immobile, locked away, a raid leader or someone fetching for
   others on the road, a scout, a follower with nothing near, a quiet spot (`_quiet`), the same
   place and danger as last time (`_sticky`). Each sets `next_decide` and returns.
3. **Situation** (`context`): danger near and in the building, nerve, food and water days,
   group, vehicle, town, family apart.
4. **Options** (`options`, about 300 lines): each option has a score, a nerve requirement and a
   target (or a deferred target finder). They draw on supplies, shelters, medical care, refuges
   (C4b), the cordon and evacuation (C4a), trust, groups, intents, bites and vehicles.
5. **Choice:** commitment bonus for the current action, raid adjustments, the nerve cut, a
   temperature pick from `sim.rng`, or keeping the plan (`mind` block); `decide` events.
6. **Memory:** plan, previous plan, where they set out from, scares (`_shun`), and when to think
   again.
7. **Start** (`actions.start`): sets the action and target; many actions set off on a trip.

## Proposed split

The stage is too large for one reviewable PR. I propose two PRs, in this order.

- **C4d.1, the decision core** (this PR):
  - steps 1, 2, 3, 5 and 6 in full;
  - the options for staying, hiding, fortifying, fleeing, fighting, freezing, seeking safety,
    evacuating, reuniting, going rural, seeking medical care and scavenging;
  - `actions.start` for those actions;
  - trips left pending for movement, exactly as routines leave them: target, destination and
    speed set, no route.
- **C4d.2, people and crises:**
  - groups and following, joining, helping, rescue, lures, guarding, raids and leaving a group;
  - bites (isolate, conceal, confess), bunkers, cars (off-road, abandon, wait);
  - foraging, harvesting, approaching and errands.

Until C4d.2, a resident who would have had one of its options does not get it. The stage records
each skipped option family in `provenance.deferred_work`. It never substitutes another choice.

## Tests planned

- Causal scenarios: a resident with no exposure to danger never panics; flight from the dead
  actually present; a closed refuge or a lifted cordon is not chosen on stale facts beyond what
  the resident heard.
- Decision timing: who is due, urgent first, the 6,000 cap.
- Exact save/resume, and repeat runs giving the same bytes.
- Navarro timings and memory.
