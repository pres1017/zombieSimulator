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
