# Story roadmap: more variety, more events, every thread closed

Where the stories are thin or broken today, and what to build next, in order.
Numbers come from 30-day runs of the small county (`configs/small.yaml`,
seeds 1 and 2) unless noted; days 30-100 and the full county still need the
same check.

## What the runs show

| | seed 1 | seed 2 |
|---|---|---|
| People alive at day 30 (of 10,000) | 2,459 | 2,151 |
| Got out after day 1 | 5 | 1 |
| Enclaves, peak -> day 30 | 39 -> 22 | 40 -> 22 |
| Event kinds that never fired | boat, no_boat, crash, turned_back | same, plus bunker |

- **The late game is attrition.** After day 15 the log is mostly `decide`,
  `trust`, `learn`, `death`, `bitten`. Taking people in, refusing them and
  gate events fall from hundreds a day in week 1 to a handful.
- **Enclaves form only in days 2-7** and then decay; none form later, and none
  is overthrown, split or starved out with an event of its own.
- **The world script is fixed.** Every run: one bite at 20:00 on a Friday,
  then alert -> roadblocks -> cordon -> power -> water, only the timing varies.
- **Escape closes after the first night.** The cordon lifts, but almost nobody
  leaves.
- **Raids** were the worst dead end: 147 planned in two runs, 13 happened,
  95 parties died with no event saying so. Fixed (see "Done"), but the raids
  themselves are still one dice roll with no fight.

## Done

- **Confession loop** and **flee <-> go_rural flip-flop** (`289a531`).
- **Story miner**: repeated moments count less (`289a531`).
- **Every raid ends in exactly one `raid_end`** (this change): `called_off`
  (the party talks the leader out of it; no new raid talk for 3 days),
  `home`, `home_empty` after a `raid_turn_back` (leader killed, half the party
  dead, 1.5 days without arriving, or cut off by the dead 5+ times),
  `wiped_out`, `scattered` (1.5 days and never home) or `fell_apart`. A leader
  pulled away by a fight or the night is put back on course once it is quiet.
  See `Social.raid_watch` and `Social._raid_end`.

  Same two seeds, 30 days, after the change: 187 raids planned, 186 ended
  (the other set out on day 29.4 and was still on the road). 51 raids
  happened, up from 13, because stalled parties now get back on course.

  | outcome | seed 1 | seed 2 |
  |---|---|---|
  | called off | 45 | 31 |
  | home with a haul | 22 | 21 |
  | home empty-handed | 33 | 18 |
  | fell apart / scattered / wiped out | 9 | 7 |

  To tune: most turn-backs are "cut off by the dead" (46 of 58). That counter
  also counts a leader stopping for the night, so 5 detours may be too few.

## 1. Close the remaining threads

A story reads as broken when something starts and nothing ends it.

- **Raids as fights.** `Social.resolve_raid` kills defenders only if the
  leader's violence is 6.5+, on one roll each, and defenders never shoot back
  (0 of 426 defenders died in the runs above). Use the combat dice from
  `combat.py` for both sides, let defenders with guns hold the door, and log
  the losses on each side.
- **Consequences.** Raided people remember: a `grudge` toward the raiding
  enclave that can drive a revenge raid, moving out, or refusing that
  enclave's people at their own gate.
- **Enclave endings.** Log why an enclave ends: overrun (breach while the
  group is inside), starved (food per head at 0), split (two candidates for
  leader with similar support), overthrown (see coups below), abandoned.
  Today it is a silent `group_end`.
- **A thread layer for the miner.** Some events open a thread (`raid_planned`,
  `confess`, someone missing, `radio_help`, a promise of rescue) and others
  close it. The miner scores complete arcs over loose ends, and a sweep report
  lists threads that never close: that is how the raid and confession bugs
  would have shown up on their own.

## 2. Vary the script

- **Outbreak start:** origin (hospital, truck stop, school, a farm, the
  interstate), hour and day of week, one bite or several.
- **The authorities:** alert fast or very late; roadblocks that hold or fall
  in an hour; a cordon that never lifts; an evacuation convoy that comes, or
  is promised on the radio and never comes.
- **Utilities:** power that fails town by town; a water tower that lasts
  weeks; a cell network that comes back for an hour now and then (a window for
  calls between families).
- **Weather:** cold snaps (the dead slow down, fuel goes faster), rain (sound
  carries less), fog (sight drops), a creek flood that cuts the bridges.

Put these behind a per-run "scenario" drawn from the seed in `Sim.__init__`
and log it as the first event, so a sweep can compare stories by scenario.

## 3. Events from the systems already there

Each of these is a rule on top of sound, trust, knowledge or groups, so it
fires or not depending on circumstances rather than on a script.

**Sound and the dead**
- Car alarms and gas leaks: a breached building or a crash makes a noise that
  pulls a crowd somewhere new.
- A horde drifts into a town: a slow siege, and a choice between leaving
  before it arrives and staying quiet.
- Fire: a generator, a candle, a gunshot or a breach starts a fire that spreads
  between buildings and drives people into the open; the smoke is seen from
  kilometers away and becomes a rumor.
- A dog barking or a baby crying in a hiding place: quiet them, or leave.
- The dead in the house: someone killed inside who may or may not rise, and
  someone has to check.
- Slow decay: over 100 days in December, the dead could slow down or fall
  apart, so the late game changes character instead of just thinning.

**People and trust**
- Coups: when trust in a leader collapses, someone challenges them (a vote, a
  fight, or a split) instead of members quietly leaving (`_dissent`).
- Hoarding and theft inside a group: caught or not, then trust and exile.
- Bonds and grudges: high mutual trust becomes a bond that changes choices
  (won't leave without them, takes risks for them); betrayal by a bonded
  person becomes a grudge.
- Someone goes missing: search or not; they may come back days later, maybe
  bitten.
- Trade between enclaves, as the alternative to raiding, with trades that go
  wrong.
- Bite paranoia: a group demands everyone be checked, and someone refuses.

**Knowledge and radio**
- False rumors: "the island is safe" when it is overrun, a fake rescue point
  that gathers the living and then the dead.
- Broadcasts that bait: an enclave recruiting skills, or raiders using a call
  for help as a trap.
- Last messages: a radio operator's final broadcast, which others hear and
  act on.

**Places**
- Boats and the island never fired: find out why routing never picks a boat
  crossing (`actions.travel`), and give the marina and the island a reason to
  be wanted.
- Running dry: fuel, insulin and other chronic meds already exist; make
  running out a visible event that forces a trip.
- Late escapes: a gap in the cordon, an abandoned checkpoint, a convoy, so
  getting out stays possible after the first night.

## 4. How to add a lot of events without a mess

- **Write events as rules.** Each one is a precondition, a chance per tick or
  per day, an effect and a log line, kept in one list (or YAML) so a new event
  does not touch `sim.py`. Rules that want the same thing (a building, a
  person) take turns, so one place doesn't get every event.
- **A coverage report for every sweep.** For each event kind: how many runs it
  fired in, how often, on which days. Flag kinds that never fire and threads
  that never close. A test runs a short sweep and fails when a rule has never
  fired.
- **A miner that rewards range.** Score a life higher for different kinds of
  moments (repeats already count less) and for arcs that rise and resolve,
  and keep the top list from being ten lives with the same main moment.

## Suggested order

1. Raids as fights, with grudges.
2. The thread layer in the miner and the coverage report.
3. A per-run scenario for the start and the authorities.
4. The event rule framework, starting with fire, coups, false rumors and late
   escapes.
