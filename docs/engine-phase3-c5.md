# Phase 3 · C5 — outcomes: the last stage of the tick

Stage 5 of `Sim.step` (zombiesim/sim.py:346), after the living have moved and acted:

```
self._recount_occupancy()            # 5
self._recount_zombies(full=False)
self.watch.step()                    # watch.py: riflemen on watch
combat.encounters(self)              # combat.py, gunfight.py: the dead and the living meet
self._turning()                      # the bitten turn; the dead rise (reanimate)
self.evacuation.step()               # evacuation.py: what happens to those who got out
self._needs()                        # hunger, thirst, meals, 06:00 daily bookkeeping
self._social()                       # social.py, mood.py, intents, scout, news, radio, help calls
(drowned log)
self.interiors.tick()                # rooms.py
self.snap.maybe(self); self._live()  # frames and live output (desktop export: milestone D)
self.tick += 1
if self.tick % ticks_per_day == 0: self._record_day()
```

So far no Rust stage kills anyone or makes anyone turn: crash deaths and injuries from traffic
are counted as deferred work (`traffic.crash_death`, `traffic.crash_injury`), and the only
destruction of the dead is window fire (C4e.3). C5 brings death into the engine, then the
fights, then the slow causes (evacuation's consequences, hunger and thirst, the social stage),
and finally closes whole ticks: no more partial ticks.

## Proposed split (stop for review after each)

**C5.1 · Deaths and turning** (`zsim step --through turning`)
- `Sim.kill` with what a death sets off: occupancy, a car left without a driver, tow released,
  `social.member_died` (a group's leader replaced, a band dissolved), `intents.on_death`,
  `mood.on_death`, `news.died` with who grieves (`_griefs`), the `death` event, and the
  reanimation queue (`sim.reanimate`) for the infected and some of the killed.
- `wounds.hurt` (a part's damage and stage), so the deferred crash injuries and deaths from
  C4e.2 are applied here, where Python applies them (in `traffic.step`; ported deferral moves
  them to the first stage that can kill).
- `_turning`: the bitten turn when their time comes (`Z.spawn`, `specials.on_rise`, contained
  if isolated, someone ready puts it down as it rises: `_watching_turn`), witnesses learn
  (`saw_turn`, `make_aware`, `know.saw_turn`), a turn in a car is a fight in the car (fight
  deferred to C5.2 and counted), and `reanimate` raises the dead when due.
- The `drowned` log line (the undead stage already fills `drowned_this_tick`).

**C5.2 · Encounters** (`--through encounters`)
- `combat.encounters`: outdoors (the dead near those on foot; stealth's unseen and break-away;
  the armed shoot first across open ground: `approach`; the fight: `fight`, `_Side`, melee and
  guns with the dice of `tick/arms.rs`, bites and scratches: `Sim.bite`), indoors per floor;
  `gunfight.exchange` between the living; `near_miss`.
- `watch.step`: riflemen on roofs, at windows and roadblocks, shooting at range on the stored
  sight grid; a hard enclave's sentry and strangers; mistakes at dusk.
- The C5.1 deferral of a turn in a car resolves here.

**C5.3 · Evacuation and needs** (`--through needs`)
- `evacuation.step`: what happens to those who got out (turning outside, companions bitten,
  route incidents, closures and screening, a party sent back).
- `_needs`: hunger and thirst, meals four times a day (`_eat_drink`), the 06:00 bookkeeping
  (`_daily`: wounds healing or going bad, illness, scarcity), deaths from thirst and hunger.

**C5.4 · Social life and interiors** (`--through social`)
- `_social`: gossip, raid watch, strays, guardians, car shelter at night, mood (hourly,
  together, talk), door holders, restoration, intents, scouts, news, the radio hour, calls
  for help.
- `interiors.tick` (rooms).

**C5.5 · Whole ticks** (`--through day`)
- The tick closes as `Sim.step` closes it: `tick += 1`, `_record_day` (census, curve,
  `know.daily`, `_check_ending`). Runs stop being partial. Frames and live output
  (`snap.maybe`, `_live`) stay with milestone D (checkpoints, history, desktop export).
- The plan's exit: 1, 12, 288 and 1,440 consecutive native ticks, continuous and resumed.

Then the end of Phase C: stop for Preston's evaluation of the whole phase.

## Checks (each part)

Invariants after every tick in the Rust tests (the dead are dead everywhere: no rider, no
group leader, no tow, no occupancy; every turned person is one of the dead where they were;
counts agree with events), causal tests for what each person could know, exact save/resume,
negative controls, a Navarro smoke with an outbreak, timings and peak memory. Python remains a
behavioural baseline only (docs/rust-migration-priorities.md).

## C5.1 as built: deaths and turning

`zsim step --through turning`: a new stage after `ongoing` (rust/sim-core/src/tick/outcome.rs,
`Run::turning_stage`; `Run::turning_alone`, `Run::kill` and `Run::hurt` are test hooks).

- **The stage:** the recount of stage 5 (`_recount_occupancy`, `_recount_zombies(full=False)`:
  the dead in buildings, per cell and per 3x3; z_near and z_far keep the undead stage's), then
  `_turning`, then the `drowned` line. Watch and encounters run between the recount and the
  turning in `Sim.step`: they come with C5.2, which will move the recount into its stage.
- **`Sim.kill`:** alive false, cause and tick; the building's count; a car: out of its riders,
  and a car left with no one in it while moving, stuck or off-road is abandoned (speed 0, out of
  the active traffic); dead mode, not moving, tow released; `social.member_died` (left quietly:
  a leader is replaced, an empty group ends); `intents.on_death` (an errand ends "died"; whoever
  shut them out within the day, if compassionate, feels guilt; without news, friends grieve
  now); `mood.on_death` (without news, the household and friends take the shock now; a partner
  is a partner no more); `news.died` (`_griefs`: family who know something is wrong, bonds,
  the partner; those there grieve at once, the rest wait for word in `news.pending`); the
  `death` event (cause, building, place, and the one that did it with its horde); the infected
  and, with `infection.reanimate_prob`, the killed are queued to rise 10-60 minutes later
  (`sim.reanimate`).
- **`Wounds.hurt`:** harm on one part (named, or head .05, torso .35, each limb .15), divided by
  the part's weight (head 9, torso 7, limbs 2.2), capped at the whole part, opened; a dirty
  wound may go bad (infected, its clock reset); injury and `wound_inf` resynced (`Wounds.sync`:
  float32, as the engine computes it).
- **Crashes (traffic):** the draws C4e.2 made and deferred are applied where Python applies them,
  inside the wreck: under .04 `kill(crash)`, under .35 `hurt(uniform(1, 5))`. Reported as
  `traffic.crash_deaths`/`traffic.crash_injuries`; `traffic.crash_death`/`crash_injury` are no
  longer deferred. The stage's index of car riders is rebuilt after a death.
- **`_turning`:** the infected whose time has come (`turn_tick <= tick`) die (turned) and get up
  where they were (`Zombies.spawn`: inside the building on their floor, or in the street);
  `Specials.on_rise` decides the body (strength, pace, crawling for the bedridden, the very old
  and, for the killed, the mauled) and the kind (brute, howler, lurker, runner) from the
  specials' own two generators; contained if they were locked away; logged `turned` (bitten at,
  contained, put down by, scratch); a scratch's turn makes everyone in the building wise to
  scratches (`sim.seen_scratch_turn`); someone who knew of the bite and knows what a bite does,
  awake and able on the same floor (or within 20 m outdoors), may put it down as it rises
  (`_watching_turn`: .75 if they know the rules, .4 if they only know the danger, times .6 if
  they are all family; `put_down_turning`, a kill); a refuge records who turned there; whoever
  is there and awake watches (the building, or 60 m outdoors): `saw_turn`, aware ("saw"), and
  `know.saw_turn` (.5 it clicks: `understands`). Then the queued dead rise when due (`rose`).
- **A turn in a car:** the fight in the car is C5.2's (`combat.resolve`), counted as deferred
  work `turning.car_fight`; until then the others get out where the car is and think again
  (`leave_vehicle`, as after the fight in Python).

New save field (lazy, absent until first used): `sim.seen_scratch_turn` (who has watched a
scratch turn someone; Python's lazy attribute). The C4e schema (b5e4781b) is still read.

### Divergences and gaps

| What | Python | Rust | Why |
|---|---|---|---|
| A due person already dead this tick | spawns another of the undead | skipped | can only happen once the car fight exists; one body, one rising |
| Putting down a turn in the street (review 6433208506) | anyone within 20 m, indoors too | only someone on foot outdoors | it must be within reach: not from behind a wall or a window; a car's fight is C5.2's |
| Witnesses of a turn in the street (review 6433208506) | everyone within 60 m, indoors too | those outdoors (on foot or in a car) | no line of sight from indoors is modelled |
| Crash casualties' place (review 6433208506) | the riders stand at the wreck (Python moves them with the car) | the riders are placed at the wreck before the casualty rolls | the active-car pass that places riders runs later in the Rust tick; a rider died (and was logged, and would rise) back where they set off |
| The room in `turned` | `interiors.room_of` | left out | rooms come with C5.4 (interiors) |
| A turn in a car | fight, then the survivors get out | the others get out; fight deferred | C5.2 |
| `drowned` line | after `_social` | at the end of the turning stage | moves after the social stage in C5.4; never fires (the engine never fills `drowned_this_tick`) |
| A scout's errand ending "died" | `scout.closed` | event only | scouts come with the social stage (C5.4); no scout errand exists before it |

### Checks

- rust/sim-core/tests/turning.rs (8): a bite at home (the death, the rising in the house, the
  household sees it and grieves now, the count of the living), someone ready to put it down
  (and nobody without the bite seen), locked away (contained), the killed get up when due (and
  an infected body; an uninfected one stays down), death lets go (an abandoned car leaves the
  traffic, a partner, a group leader), a wound on one part, a turn in a car, and twenty bites
  through whole ticks with the invariants after every tick and an exact resume. Invariants: the
  dead are in dead mode with no car, no tow, no group and no seat; the living inside are a
  recount; every turned person rose once; no car has an empty rider list; no abandoned car is
  active; partners agree and are alive.
- rust/sim-core/tests/traffic.rs: `wrecks_kill_and_hurt` (every car wrecks: deaths and injuries
  happen and agree with the tally; no car carries the dead); `a_wreck_blocks_the_road` now
  checks nothing is deferred and the dead died in the crash.
- tests/test_phase3_c5.py (2, CI): patient zero turns in the emergency room at the start's time
  and rises there, and a run resumed midway is the same.
- Negative controls: 12 mutations of the port (no occupancy drop, no seat freed, no group left,
  no body queued, no put-down, not contained, the others kept in the car, the partner kept,
  rising in the street, a limb's weight, no witness, no crash death) each fail their test.
- examples/c5_smoke.rs on Navarro (57,200 residents; 300 bitten, due over 48 ticks, every
  stage through `turning`): 294 turned (6 were due at tick 48), 3,875 witness sightings, 1,710
  came to understand, 1 special, 7 turns in a car (fight deferred); every BAD check 0; resume
  from the midpoint identical. The stage: 2.9 ms/tick with nobody turning (the two recounts),
  ~10 ms/tick average and 26 ms at most with six turns a tick (each turn scans for outdoor
  witnesses; the decision context for group changes is built once a stage when a group member
  dies). Peak memory 522 MiB without the bites and 808 MiB with them, of which the midpoint
  save is the same transient as before; before that save, 400 vs 540 MiB: the other stages'
  reaction to 294 new undead in the buildings (decisions, routes), noted for the end-of-C audit.
