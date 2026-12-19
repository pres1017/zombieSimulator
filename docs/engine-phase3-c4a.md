# Engine phase 3, C4a: perception and knowledge

Follows `docs/rust-migration-priorities.md`. The stage runs from `Sim._recount_occupancy()`
through perception (`_perceive`) and `Know.tick`, and stops before refuge updates and routines.
The clock is fixed. Stage selection from C1 to C3 is unchanged: `zsim step --through perceive`
runs world, fields, undead and then perceive.

The question for this milestone: *can we explain what a resident knows from what they could
plausibly have seen, heard or been told?*

## What was implemented

- `rust/sim-core/src/tick/perceive.rs` contains these parts:
  - The occupancy recount.
  - Threat from the dead nearby.
  - Waking.
  - Awareness, recorded with its evidence.
  - The alert, the radio and TV repeats, and phone calls to family.
  - Word of mouth on a floor.
  - Fear, rising threat, and the daily threat tally.
  - Night sleep and morning waking.
  - `Know.tick`, which covers kills, talk, family phone calls and the broadcast.
- `emit.rs` replaces `make_aware` with `make_aware_src`, which takes a source: how the person
  learned, from whom, and whether that source carried the evacuation or cordon order.
- `zsim step --through perceive --trace-resident P` prints one resident's state at each tick:
  awareness, `how`, `from`, the orders heard, the knowledge level, fear and threat.

## Intentional changes (not Python behavior)

1. **Official orders need a channel.** `heard_evac` and `cordon_heard` are set only in two ways:
   - by the alert or a repeat on a working channel: a TV with building power, a battery radio
     before the station goes off, or the phone alert while the network is up;
   - by someone who already has the order passing it on, in person or by phone.

   Delivery is gated by **missing information**, not by being unaware. A resident who already
   knows something is wrong (from a dog, a noise or a sighting) still gets the order from the
   alert, a repeat, a phone call from family or a neighbour who has it. Their first record of how
   they learned stays as it was. Each order carries its own receipt: `sim.evac_how`/`evac_from`
   and `sim.cordon_how`/`cordon_from` record how it came and from whom.
   - Each listener hears one person, and only what that person knows. A neighbour with only the
     evacuation order cannot pass on the cordon.
   - An aware listener can get each order they lack from someone on the floor who has it, with a
     separate draw for each order.

   The official channel announces the cordon only while it is in force: once the world update has
   lifted it, the alert and the station stop carrying it. A receipt taken earlier stays. A person
   who heard of the cordon may still pass it on after the lift; that receipt names them, not the
   authorities, so stale hearsay stays distinguishable from an official broadcast.

   The shared awareness path used to grant these orders from the global timers. Now a dog, a
   noise, a sighting or the global timer alone gives no order. Isolated residents with no
   channel learn nothing official until a credible contact reaches them.
2. **The evidence is explicit.** Each resident records how they learned in `how`, with these
   values:
   - `saw`: dead on the same floor, or outdoors in sight.
   - `heard`: pressure at the door, dead on another floor, or a loud alarming sound.
   - `dog`: the family dog warned them.
   - `told`: someone on the same floor told them.
   - `phone`: a call.
   - `alert`: the official alert.
   - `family`: kin present when the person learned.

   The resident also records `from`, the person who told them. The first report stands: a
   repeated or later report does not overwrite it. A direct warning in the same tick replaces
   hearsay. `saw` (the authorities' first-hand count) covers seen, heard and dog only.
3. **Address alone grants nothing.**
   - Word of mouth and `Know` talk require being awake on the same building floor.
   - A family group tells only kin who are awake on the same floor. Kin who are already aware
     elsewhere in the building join the group but learn nothing new.
   - A sleeper upstairs during a breach is woken only by noise or pressure that reaches their
     floor.
4. **Family means typed ties.** Phone calls, family groups and `Know` phone calls use partner,
   parent, guardian, grandparent and sibling ties. Unrelated housemates are not family. A
   relative at another address is reached by phone, and only while phones work.

## Schema (choice: new fields in the save file)

- `sim.evac_how`, `sim.evac_from`, `sim.cordon_how` and `sim.cordon_from` hold each order's
  receipt. They are created lazily and use the same codes as `aware_how`. `-1` means no person:
  the order came from the official channel.
- `sim.ties` holds the (a, b, relation) triples from population generation. It is written at
  start, is native only, and is kept unchanged through save and resume.
- `sim.aware_how` (i8) and `sim.aware_from` (i32) are created lazily, the first time anyone
  becomes aware.
- The schema hash changes. Older files (C3 `9e265eed`, C2 and earlier) still load through
  `tickzero.PREVIOUS_HASHES`.
- **Legacy snapshots** (no `sim.ties`): kinship is unknown. The household plus the recorded
  partner stand in for family, as before. In the trace, `ties_known` is `false`. Python-made
  states have no ties.
- **Companion data** stays inside the save. Nothing new goes to the `--native` file, so ties and
  evidence survive save/resume with the snapshot. A larger schema question was deferred:
  relationship strength, trust and obligation as their own graph. That belongs with the trust
  work below.

## Correctness and determinism

Same tick: threat and other-floor hearing count the dead inside **as they are now**. The undead
stage's recount (`z_in_b`), which is left intact, was taken before this tick's entries.

Phone calls are capped at 5,000 a tick. When more people want to call, the calls that get through
rotate deterministically with the tick, so low ids are no longer always first.

The Python comparisons now ignore only the family-group bookkeeping in `sim.social` (`groups`,
`next_gid`, `joined`). Trust, bonds and the other social fields are compared again.

- New Rust scenarios in `tests/test_phase3_c4a.py` (17 tests, in CI).
- Review fixes added:
  - aware first (dog), still gets the order by phone; with the network down, neither gets it;
    resume across the delivery;
  - a turn far away does not stop the county; a relative in sight counts as deferred work;
    resume equivalence;
  - each order comes from someone who had it on the tick before, in both id orders, with traces
    of all three people;
  - a newcomer downstairs does not hide the dead upstairs (threat checked exactly).
- The original scenarios:
  - no channel: no news, and a noise is not an order;
  - a credible contact brings the order later, with save/resume across the change;
  - told by someone on the floor who heard it;
  - the radio repeats, the first report stands, and trace on and trace off give identical files;
  - a breach seen on one floor and heard by sleepers on another;
  - a separated guardian phones the child, with resume and trace equality;
  - unrelated housemates in a legacy start (the household stands in);
  - two runs give the same result.
- Every scenario checks these invariants:
  - no order (evacuation or cordon) without awareness;
  - every aware resident has a kind of evidence;
  - `from` is set exactly for told, phone and family;
  - the teller was aware no later than the one told;
  - every order receipt belongs to someone who has the order, and a person named as the source
    has it too.
- Full Phase 3 suite: 254 passed. `cargo test`: all passed. fmt and clippy `-D warnings` are
  clean.
- The local RNG continuation test did not fail again.
- The historical C1 to C3 Python comparisons still run. They ignore the awareness path
  (`compare_state.py --ignore-c4a`), which changed on purpose. Everything else stays identical.

## Performance (72 ticks, 1,000 and 8,000 dead, quiet and with the alert at tick 0)

Perceive stage, ms per tick:

| map | quiet | alert |
|---|---|---|
| small | 0.8–1.3 | 1.3–1.5 |
| East | 0.6–1.3 | 1.1–1.3 |
| Navarro | 3.3–5.4 | 7.6–9.4 |

- Peak RSS of `zsim step` is unchanged from C3: small about 95 MiB, East about 112 MiB, and
  Navarro 504 to 548 MiB, most of it the map.
- On Navarro, the alert tick first cost 166 ms per tick. Each family group formed was rebuilding
  the join index, so the cost grew quadratically with the number of groups. The index is now kept
  for the whole stage, and the outcome is unchanged (same events).
- Scans are linear in the number of residents. Floors and buildings use hashed keys, and family
  comes from a cached kin index.
- Raw results: project files `engine-phase3/c4a/`.

## One resident

Small map, a guardian aged 43 in building 76 and their child, aged 10, in building 79:

- **Tick 0:** the guardian sees the dead (`how=saw`, threat 3.3).
- **Tick 2 (10 minutes later):** the guardian's call reaches the child (`how=phone`,
  `from=3`). The child knows something is wrong (knowledge level 1). The child has **no**
  evacuation order (`heard_evac=false`), because there has been no alert and the guardian had
  none to pass on.
- What the child still cannot know: what the threat is, or that it is spreading. Confirmation
  comes only through a broadcast or a better-informed relative.

## Limits and deferred work

- `_loved_ones` and `_bites` (going to a turned relative, sitting with a feverish one) start
  actions. They are part of the decisions milestone.
  - They are not run, and the rest of `Know.tick` runs as usual.
  - Whenever one would have had someone to act on, the stage counts it as deferred work:
    - in the stage report (`changes`);
    - in `zsim step`'s `deferred_work`;
    - in the snapshot's `provenance.deferred_work`, cumulative and carried through resume.
  - For loved ones, that means a relative in sight of the one they lost who has not rolled for
    them yet.
  - Nothing is drawn for them.
- Door-holding and sacrifice, and `base_trust`, still use the household id in `undead.rs` and
  the other modules. They are tracked separately from this PR.
- Pursuit indoors (C3) uses distance. That does not establish an unobstructed line of sight, so
  traces should not describe it as "saw them go in".
- Hearing a loud sound counts as awareness, but it does not say what made the sound.
- Pre-alert word of mouth trusts only first-hand witnesses.
- These probabilities are the engine's existing values and have not been recalibrated:
  - told: 0.4, or 0.15 before the alert;
  - alert: 0.5 on a set, 0.3 by phone only;
  - repeat: 0.25.
