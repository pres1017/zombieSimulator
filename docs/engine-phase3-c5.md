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
- Two PRs: groups first (enclaves, raids, food rules, leadership, the hourly stage and radio),
  then mood, errands sent out, scouts, news and rooms.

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
- **A turn in a car:** each of the others fights it in the car (`combat.resolve`, since C5.2),
  then whoever still can gets out where the car is and thinks again (`leave_vehicle`).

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
| A turn in a car | fight, then the survivors get out | the same since C5.2 (was: fight deferred) | |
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

## C5.2 as built: encounters and the watch

A new stage, **encounters** (`zsim step --through encounters`), between the ongoing stage and
the turning, does what `Sim.step` does at the start of stage 5: the recount after everyone has
moved (moved here from the turning stage), `Watch.step`, then `combat.encounters`. The turning
stage follows it. `Run::encounters_alone` runs it on a prepared state for tests;
`Run::turning_alone` recounts on its own.

- **tick/encounter.rs** (`combat.py`, `Sim.bite`/`_infect`, `Know.on_bitten`, the stealth that
  bears on a fight):
  - outdoors: everyone in view (on foot, not commuting; cars under 3 m/s) with the dead in the
    3x3 sound cells around them, in shuffled order; the people standing with them (same cell,
    within twice contact range) fight together; the careful may go unnoticed by the dead in
    contact range that aren't after them (`_unseen`: `Stealth.notices` with the side's worst
    multiplier) and slip past (`slipped_past`), or walk away from one or two of the slow ones
    (`Stealth.break_away`: 40 m on, `broke_away`); the armed shoot at the dead coming across
    open ground (`approach`: a round of fire per ~40 m, fewer at night); the rest is a close
    fight, capped at `max_attackers` a person; a near miss when the dead were close but not on
    them;
  - indoors: every floor with the dead on it and people (`people_in`), everyone on the floor
    against all the dead there;
  - `fight`: four rounds; `_Side` per person (who fights, with what, how likely a lunge lands:
    asleep, unaware, in a car, fleeing, fighting, frail, seasoned); the sight of a brute breaks
    the faint-hearted; the living strike first (guns with magazines and reloads, a dry gun
    becomes a club; melee picks a target first so people can gang up on a brute), then every
    one of the dead not staggered lunges (the easiest to reach first, spread over the rest);
    a free fighter may pull one off, two or more together a brute; a grab kills outright (more
    likely with more of them on you, asleep, or a brute) or bites or scratches; the bitten
    already are torn worse; what's left (crippled, put down, gunshots heard, the kills
    credited, near misses and `survived_threat` for those still on their feet, the dead left
    standing go after whoever got away), the `combat` line for every fight and a `fight` line
    for the big ones;
  - `Sim.bite`: a scratch (shallow, dirty, sometimes carries it; a nurse or a doctor or anyone
    who has watched a scratch turn someone knows better) or a bite (clean now and then); the
    infection's clock (lognormal, clamped, in ticks); `Know.on_bitten` (most who don't know
    what a bite means shrug it off);
  - `combat.resolve` for one person: the fight in a car when someone turns in it (C5.1's
    deferral, resolved).
- **tick/watch.rs** (`watch.py`, `gunfight.exchange`/`_attack`): who keeps watch (on guard, an
  enclave's riflemen at its base, a steady hand with a rifle in a house with the dead about;
  two a building, the best shots, on a flat roof where there is one); shots at the dead
  (specials first, then those coming for the building, then the nearest; a line on each from
  the stored sight grid; never into the last `ammo_reserve` rounds; `sniped` at range); a hard
  enclave's sentry and a stranger at the gate (a warning shot and a shunned door, or not a
  warning); a jumpy guard taking a limping figure for one of the dead (worse at night and at
  dusk, less the longer since they last saw one, less after the first time), what their
  people think of it, and being taken off the watch for a death.
- **tick/arms.rs**: `Weapon.name` and `reload`, `Arms.melee`, `h_armor_of`, `h_part_max`
  (`arms.human_hp`), `Target.arms_gone`; **tick/outcome.rs**: `Wounds.strike` (weapon damage on
  a person's part: dead, down, maimed).

No new save fields: `Z.bites_this_tick`, `scratch_used`, `bite_seen`, `stealth.slipped_t`,
`know.shrugged`, `watch._seen/_last_dead/_mistakes/_benched` and `_shun` were all stored
already.

### Divergences and gaps

| What | Python | Rust | Why |
|---|---|---|---|
| The recount at the start of stage 5 | before the watch | the same, in the encounters stage; `turning_alone` recounts for itself | one recount a tick |
| Rooms in an indoor fight and in `bitten` | `interiors.gather`, `room` | left out | rooms come with C5.4; they change nothing that happens |
| Fighting out of a door (`actions.exit_building`) | the dead inside on the way and at the door fight whoever leaves | the resident waited inside to leave (C4d) until C5.3, which ports it | agreed on the PR of C5.2: see "C5.3 as built" |
| `gunfight.exchange` options | cover, non-lethal, indoors | open ground, lethal only | the watch uses only those; the social stage (C5.4) brings the rest with `skirmish` |
| Order of approach shooters' gunshots | set order | by person id | sets have no order worth keeping |
| The watch's targets and people in range | `cKDTree.query_ball_point` order (then sorted for targets) | by index (then the same sort) | only ties could differ |
| Who is in contact outdoors (review of #24) | the dead within contact of the person whose turn it is | the dead within contact of anyone standing with them | someone beside them was counted as in a fight while the dead on them never attacked, depending on the shuffle |
| A sentry's empty gun (review of #24) | eligibility checked once a watch turn | no warning shot, stranger shot or mistaken shot without a round; a shot heard only when fired | the second of two warnings took the ammunition to -1 |
| Stage tally `encounters.bitten` | (no tally) | counts teeth, clean bites included; the `bitten` event and the `bites` counter count infections | a tally of what happened in fights |

### Checks

- rust/sim-core/tests/encounters.rs (9): a street fight (one combat line with everyone in it,
  the dead free again after, survived threat and understanding, the dead left standing go
  after them, the counters), shots on the approach (rounds from their ammunition, heard and
  remembered as theirs, kills credited, no close fight), indoors floor by floor (the one
  upstairs is not in it), the bite starts the clock (thirty caught unaware: every bite on
  someone in a fight, the clock within bounds and known, scratches marked, counters agree), slipping
  past (the stealthiest, 24 m off), walking away (odds set to certain: 40 m on, no fight), the
  watch shoots (never into the reserve; the put down counted), a jumpy guard (mistakes made
  certain: logged, remembered, the one shot at trusts them less), and an outbreak through 24
  whole ticks with every stage (fights, bites, the bitten turning when due) with the invariants
  after every tick and an exact resume. Invariants: occupancy a recount; none of the dead left
  marked as in a fight; no ammunition below zero; the dead dead everywhere; every bite has a
  clock.
- Review of #24 (+2): contact with anyone on the side (eight pairs 45 m apart, the dead on B:
  B fights it with A exactly once, whichever goes first), a sentry with one round (two
  strangers at the gate, certain warnings: one warning, one round, an empty gun, one shot
  heard); undoing either fix fails its test.
- rust/sim-core/tests/turning.rs: `turning_in_a_car` now checks the fight in the car (the other
  rider and the new dead in one combat line) and that nothing is deferred.
- tests/test_phase3_c5.py (+1, CI): the emergency room fights patient zero from the tick after
  it rises (combat lines in the hospital, with it in them).
- Negative controls: 15 mutations of the port (the dead not freed after a fight, the dead left
  standing not pursuing, no survived threat, approach shots not taken from the ammunition, no
  approach fire, the indoor fight ignoring floors, no infection clock, a bite not known, the
  bites counter, stealth noticing at twice the range, no step away, the watch shooting into its
  reserve, no trust lost by a mistaken shot, mistakes not remembered, no fight in the car) each
  fail their test.
- examples/c5_smoke.rs on Navarro (57,200 residents; a fresh native start at 20:00 with a slow,
  soft strain; 300 bitten due over 48 ticks and 400 of the dead loosed beside houses across the
  county, the alert raised; every stage through `turning`, 48 ticks): 2,046 street fights and
  4,419 floor fights (most are the same few households fighting the dead in their house tick
  after tick), 618 infecting bites, 310 scratches, 22 killed outright, 139 put down in fights
  and 46 by the watch (783 watch turns, 518 shots, one mistaken shot), 1,306 near misses, 13
  fights in a car; 363 turned. Every BAD check 0 (occupancy, the dead everywhere, ammunition,
  bite clocks, the dead left marked in a fight, bites and turns against the log); resume from
  the midpoint identical. The encounters stage: 9.4 ms/tick average, 8.1 median, 20 ms at most
  (the turning stage 7.9 ms/tick with these turns). Peak memory 413 MiB before the midpoint save
  and 708 MiB with it (the save's transient, as before).

## C5.3 as built: the way out, evacuation and needs

`zsim step --through evacuation|needs`: two stages after `turning` (tick/evacuation.rs,
tick/needs.rs; `Run::evacuation_alone`, `Run::needs_alone`, `Run::leave_for` are test hooks).

- **The door** (`actions.exit_building`, tick/encounter.rs, used by tick/decide.rs): leaving a
  building with the dead inside or at the door is a fight on the way out, or a quiet step past
  them (stealth). The leader goes first, then each of the party still inside; those who die drop
  out; if the leader dies the rest stay in. Nobody waits behind a blocked door any more.
- **Those who got out** (`Evacuation.step`): the bitten turn outside, companions on the road may
  be bitten, an incident closes the route and has the others screen, one displaced party may
  come back to the line. Its own dice; a second departure voids what was due from the first.
- **Hunger and thirst** (`_needs`): every tick; a meal every six hours (sharing within a
  household and with children, own food, the building's stores split evenly, rations, the tap,
  stored water), stopping in at a calm store, the bath filled, deaths of thirst and hunger.
- **06:00** (`_daily`): shelves restocked by the supply level, shopping, prescriptions and
  untreated illness, wounds (healing, infection, necrosis, amputation, sepsis, treatment by a
  medic), decay of the dead, the all clear and relief, radio batteries and pairs. Its social half
  (`Social.daily`, `rule.daily`, `scarcity.daily`, `Mood.daily`) is deferred to C5.4
  (`needs.social_daily`).
- **Save format:** one new field, `sim.radio_batt` (absent until the power fails). Files written
  by C5.1 and C5.2 are still read.

### An ordinary week

The first run of several whole days showed faults no shorter run could:

| Fault | Now |
|---|---|
| A car out of fuel stopped in its lane (C4e.2) and nobody unaware ever gets out: one empty tank shut a road for good, the drivers behind it at the wheel for days | An ordinary driver who parks below a quarter of a tank has filled up, while a gas station has power. A breakdown pushes the car onto the shoulder and the party goes on on foot. Those who know of the dead still decide for themselves |
| Full roads in a ring, each front car waiting for the next road (Navarro: 38 roads, 4,660 cars behind them the next morning) | The front cars of the ring move on together, at most 30 a tick, until one wants out of it; each counts in its road's flow and stops at its limit. Capacities and flow limits are unchanged |
| An ordinary driver behind a wreck waited for good | They go round it; with no way round, after two hours they walk |
| Someone who stepped out to a spot on the road kept their last trip's target, looked as if still travelling, and was never fetched in | The target is cleared |
| An ordinary walk home with no way on foot (water) ended in the street for good | Someone gives them a lift |
| Meals only indoors: a road crew missed two a day and starved slowly | An ordinary day out, or at a workplace with nothing stocked, comes with a lunch, while the water runs (the services' sign) |

**Still open: short roads.** On an ordinary Navarro Monday (no outbreak) about 9,300 cars are
still on the road at 05:00 on Tuesday, 7,900 of them hardly moving for over two hours. No
deadlock is left: every queue leads to a road with room. A road takes only as many cars a tick as
the next has room for when its turn comes, so a 100 m block (13 cars) passes a few cars every five
minutes where a lane should pass hundreds an hour, and roads with low ids wait on those with high
ones where they merge. This is the short-link item of the end-of-C audit, which is to compare
waits by link length before capacity or flow changes; it is not changed here. Agreed on #25: its own
PR before C5.5, with waits by link length, morning arrivals and the overnight backlog on the same
outbreak-free Navarro seed before and after.

### Deliberate differences

| What | Python | Here | Why |
|---|---|---|---|
| Drivers leaving past the dead | walk to the car untouched | fight or slip out like anyone | the car is outside the same door |
| `stop_in` | any building in reach, in tree order | the nearest first | no meaning in tree order |
| Eating and drinking | could pass below nothing | clamped at zero | hunger below zero is a store of meals |
| Less than a meal in the pack (review of #25) | left uneaten: a share of too little helped nobody | eaten and drunk as far as it goes, with that much relief; the stores make up the rest of one meal, never a second | people died with water in their packs |
| Care for an old loss (review of #25) | a lost limb was "treated" every morning, with skill and trust for it | credit only when something was done for a wound | nothing was treated |
| Fuel, breakdowns, gridlock, lunch, lifts | (above) | (above) | ordinary days must run as ordinary days |

### Checks

- tests/needs.rs (13): a bite carried out, a void trip, sharing (food conserved), a share of too
  little (against no aid, amounts counted), an old loss is no care, short commons,
  thirst and hunger, stopping in, wounds and a medic, rot and the all clear, the Guard, radio
  batteries, and an ordinary week through every stage (nobody starves or is left in the street or
  in a car overnight, resume from the third day exact).
- tests/encounters.rs (+3): a blocked exit, a careful one slips out, the party stays if the
  leader falls. tests/decide.rs: a family fights its way out; "walked out past the dead" is now
  counted against the door fights of the tick.
- tests/traffic.rs (+4): an ordinary breakdown clears the lane (and an aware one does not),
  filling up, a ring of full roads comes undone, going round a wreck.
- tests/test_phase3_c5.py (+1, CI): a morning through `needs`, resumed just before 06:00.
- Negative controls: 23 mutations (six for the review of #25: small shares left in the pack, a second
  meal from the shelf, sips ignored, the shelf's drink not counted, credit for no care, the ring's
  flow not counted; and stealth off at the door, occupancy kept, the party leaving
  without its dead leader, a void trip still counting, nobody bitten on the way, no share for
  children, a hoarder sharing, no death of thirst, stopping in near the dead, no necrosis, no
  lunch, the stale target, never pulling over, the passenger left behind, no filling up, no
  turns in a gridlock, no way round a wreck) each fail their test. Three passed at first; the
  stopping-in, wound and breakdown tests were tightened until they caught theirs.
- examples/c5_smoke.rs on Navarro (05:00 start, 300 bitten, 200 of the dead loosed, every stage
  through `needs`, 24 ticks): every BAD check 0, resume identical; evacuation under 0.01 ms/tick,
  needs 0.85 ms/tick on average, 14 ms at 06:00; peak memory 298 MiB before the midpoint save and
  574 MiB with it.

## C5.4 as built, first half: groups and how they live

New stage `social`, last of 15 (`zsim step --through social`). The hourly part runs there; the
06:00 part (`Social.daily`) runs inside the needs stage, where Python has it.

| File | What |
|---|---|
| `tick/social.rs` | the hour: gossip, strays, children taken in, nights in cars, door holders, restoration (opt-in), the radio at 20:00, calls for help |
| `tick/enclave.rs` | 06:00: enclaves form or move, gate and quiet rules, who is sent to trade, clear or raid |
| `tick/raids.rs` | a party from setting out to its one end: the way, the raid or the clearing, the way home |
| `tick/scarcity.rs` | rations, strain, theft and blame, people turned out, splits |
| `tick/rule.rs` | style (one leader, fear, council), rivals, challenges, votes, succession, leaders away |
| `tick/gunfight.rs` | firefights between people (cover, indoors, breaking off) |

Not yet, and counted as deferred work: `needs.mood_daily` and `social.second_half` (mood, errands
sent out by the hour, scouts, news). Rooms come with them.

### What residents can know

- A raid's target is a place one of them has heard of, weighed by what such places usually hold
  and how long ago the shops would have been emptied. Its real stock and who is inside are never read.
- A trade partner is chosen by distance and by how the leader feels about theirs. Python read the
  partner's stores. Many more runners are therefore turned down (below).
- A clearing party goes for a crowd within sight of the walls (900 m), sized by eye.
- Gossip recommends places by reputation: the same words whether or not a place has been emptied.
- `radio_silent` gives the reason in the log; the person listening doesn't learn it.

### Deliberate differences

| What | Python | Here | Why |
|---|---|---|---|
| A raid's haul | on the enclave's shelves the moment the raid is won | carried by the party (`social.raid_loads`), on the shelves when they are home, as much as those who get back can bring; shared among the survivors if the party breaks up | the food was home before the people |
| How a party ends | a party that broke up or died out on the way could leave no line | exactly one `raid_end` or `clear_end` for each | stories need an ending |
| Trade goods | moved between stores at the gate | leave the shelf with the runner; come home if there is no deal | nothing is in two places |
| Who goes out | could be everyone, a leader too ill to walk | a fit leader leads or stays in charge; a grown-up who can walk always stays (review of #26) | children were left alone; an enclave that all went out was gone when they came home |
| A leader who isn't there | still made policy | policy, rations, theft, splits and votes wait till they are home, also when they are out with a party and someone else minds the place (review of #26) | nobody rules from the road |
| A runner who can't carry any food back (review of #26) | the goods for nothing, "traded", trust up | `no_room`: they keep the goods, nobody thinks better or worse of anyone; no offer of zero jugs of water | nothing changed hands |
| An enclave whose people have moved | the old place kept the name, a new enclave formed | the enclave moves with most of its people | one group, one history |
| Whoever holds a door | could think better of it and walk off (48 of 57 "lived" in one run) | stays until their time is up; then the dice (last run: 21 died, 6 bitten, 15 lived) | the sacrifice cost nothing |

### Older faults that long runs exposed

Runs of up to 20 days on the small county are possible now. They showed four:

| Fault | Now |
|---|---|
| Someone who ran into the lake shallows was taken for an islander: they waited in the water for a boat for good (up to 148,000 `no_boat` lines in a run) | only the island is the island; they walk out |
| Trips back and forth for a place's last mouthful of water | less than 0.05 of a day is not taken; a place with nothing useful, or no water for someone who has none, is remembered as such |
| When someone's joining or death ended the group they were the last of, the group looked up next was the one after it: thanks for being let in, or anger at a sentry, went to strangers, or the run stopped (review round of #26: a 12-day run crashed) | groups are found by id each time, at the gate and by the watch |
| A runner sent every day to the enclave that had just said no | not asked again for 14 days |

### Checks

- tests/social.rs (24): an enclave forms (and five reasons it doesn't) and moves; rations and who
  eats last; stolen food (conserved); people turned out and kept out; a split's share; a contested
  succession; challenges; a raid there and back (saved on the road, resumed to the byte), fought
  off, and wiped out; someone always stays home; nobody rules for a leader who is out; clearing what can be seen; trade both ways and with a full runner; gossip; the radio; calls for
  help; a child alone; children taken in; a night in a car; the door; a door rehung; two ordinary
  days with no social event at all. Group, enclave, party and load invariants after each step.
- tests/walk.rs (+2): out of the shallows; crumbs. tests/test_phase3_c5.py (+1, CI): an ordinary
  evening through `social`, resumed just before 20:00.
- tests/walk.rs and tests/encounters.rs also cover the last of a group, let in at a gate or shot at one.
- Negative controls: 36 rules broken one at a time; each fails its test. Two mutations changed
  nothing as first written and were rewritten.
- examples/c5_smoke.rs, every BAD check 0 and resume identical in each:

| Run | Social, ms/tick (avg / max) | Needs, ms/tick (avg / max) |
|---|---|---|
| Small county, 12 days, seeds 1 to 3 | 0.9 to 1.0 / 17 | 0.2 / 49 |
| Navarro, an ordinary day | 0.03 / 0.3 | 0.5 / 27 |
| Navarro, a day with 300 bitten and 200 of the dead loosed | 7.5 / 57 | 0.7 / 74 |

What happened in those 12 days (small county, 10,000 people):

| | Seed 1 | Seed 2 | Seed 3 |
|---|---|---|---|
| Enclaves formed | 43 | 17 | 72 |
| Raids planned / carried out / fought off | 10 / 4 / 0 | 0 / 0 / 0 | 11 / 3 / 1 |
| Clearing parties | 1 | 3 | 1 |
| Splits, people cast out | 17, 18 | 0, 2 | 18, 14 |
| Challenges to a leader | 1 | 1 | 2 |
| Trades made / turned down | 1 / 60 | 0 / 1 | 2 / 62 |

**Open: trade almost never succeeds.** An enclave only sells what it has beyond 45 days of food a
head (Python's rule), and few have that in the first two weeks; now that runners can't know who
does, nearly all are turned down. Decided in the review of #26: keep the 45 days, and in the second
half let dated reports of a surplus travel by gossip and radio. Count at dispatch how many
reachable sellers really have a surplus, and tell apart at arrival no surplus, no host, a refusal
and a robbery, to see whether word can help or there are simply too few sellers.
