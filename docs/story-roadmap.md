# Story roadmap: more variety, more events, every thread closed

(Written for the Python simulation. "Guide" is [its guide](python-simulation.md), which was the README then.)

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
- **Brains that empty out**: people keep a plan through running and hiding,
  remember where the undead drove them off and lie low until they move on (`mind:`,
  [guide](python-simulation.md) "A plan, and a memory of where the undead were"). East Navarro, 12 seeds,
  12 days: A>B>A flips within an hour 111 -> 52 per 1,000 decisions, person-days
  with 4+ flips 2,903 -> 960, median alive 85.7% -> 86.3% (outbreak strength
  unchanged). What is left is mostly the undead coming back to the door: run, settle,
  run again.
- **Not knowing what they are**: understanding spreads person to person,
  by phone and by a vague-then-clear broadcast; the confused go up to the
  undead, people go to turned loved ones, and the frail are easier prey (`know:`,
  [guide](python-simulation.md) "Not knowing what they are"). East Navarro, 12 seeds, 12 days: day-0
  deaths 2,447 -> 2,829, frail share of day-0 deaths 28% (22% of the
  population), median alive 86.3% -> 80.8%. Later days are deadlier too, from the
  bigger horde, so the first two days' share of all deaths is unchanged (28% -> 27%).
- **Only a bite, and refuges** ([guide](python-simulation.md) "Only a bite", "Refuges"): the bitten who don't
  understand go home or to the hospital and lie down with a fever, a loved one at their
  side; the broadcast names a hospital and shelters, crowds gather, and some fall when
  one of them turns. Day-0 deaths 2,829 -> 3,529, day 1 2,989 -> 5,544; days 0-1 now
  34% of all deaths (27%); median alive 80.8% -> 78.1%; 7 of 12 runs lose a refuge.
  Full county, 100 days: days 2-6 three to seven times deadlier. To do: scale the
  number of shelters with population (Corsicana's drew under 90 people).
- **Every raid ends in exactly one `raid_end`** (this change): `called_off`
  (the party talks the leader out of it; no new raid talk for 3 days),
  `home`, `home_empty` after a `raid_turn_back` (leader killed, half the party
  dead, 1.5 days without arriving, or cut off by the undead 5+ times),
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

  To tune: most turn-backs are "cut off by the undead" (46 of 58). That counter
  also counts a leader stopping for the night, so 5 detours may be too few.

## Strains, special infected and the spread of outcomes

Every run used to end the same way: 1.0-1.5% alive in the small county,
whatever the seed. Now each run draws its own kind of undead (`strain.py`),
fights are fought out in rounds (`combat.py`), the undead rot, enclaves send
clearing parties that learn from how the last one went, and a few of the
undead come back as brutes, howlers, lurkers or runners (`specials.py`).
40 seeds: median 3.7% alive, log10 sd 0.72 (was 0.48, all of it from one
day-1 fizzle); the undead gone in 2 runs, one run down to a single survivor.
See the [guide](python-simulation.md) for the table.

Three things the calibration turned up:

- **Followers died of thirst waiting on their leader.** A group follower
  had no way to go for water; in a weak-strain run, dehydration killed more
  people after day 40 than the undead did. Followers now go for water or food
  themselves when nobody brings any.
- **Quiet survivors were never found.** In the worst strains about forty
  people held out to day 100 among 4,000 of the undead, because nothing drew
  the undead to a house that made no sound. The strain's scent trait now
  does, rarely in a typical strain and often in a bad one.
- **Weak undead never quite went away.** Without people going out to kill
  them, a few hundred slow undead lasted the run. Rot that follows the strain
  and clearing parties that grow bolder with each clean win now finish them
  in the weakest strains.

Still to do: day-1 fizzles (patient zero's chain dying out) count as "the
undead gone" alongside the late flame-outs; the sweep could report them apart.
The Navarro check ([guide](python-simulation.md)) runs a little higher than the small county at
the same strain, and its worst strain left 451 people, not 1: a wipeout of a
big county would need a stronger tail or a longer run.

## The granularity pass: a miner and a director

Seven steps toward the moment-to-moment stories of the video that started
the project: who held the door, whose gunshot brought the horde, who went
out for water for whom and never came back. The miner still scores every
life; the director (`zombiesim direct`) now picks an ensemble and tells
their story in chapters.

1. **Noise out.** Families move as one: a child comes in with the parent,
   a family turned away stays together outside, the cordon turns back the
   whole car, and an adult goes looking for a child left alone (467 of 480
   stranded children found in a 10-day Navarro check). Repeat loops
   (off-road 175 times for one driver) are gone. The miner no longer lets
   raids crowd the top list.
2. **Calibration.** Enclaves need a defensible building and 10 days of food
   a head. Groups share carried food and water. Runners fetch water from
   wells and creeks once the taps fail. Dehydration deaths in the first
   10 days of Navarro went from about 1,200 to 230 (children: 724 to 49).
   The small county keeps 1.9% of its people alive in the county at day
   100 (193 of 10,000; another 1,091 got out). Navarro, seed 1:
   2,920 of 57,200 (5.1%) at day 100, plus 2,436 who got out. The 1% target
   is not met there; the long middle (days 30-60) loses only 2-3% of the
   living a day, mostly to bites during breaches and errands.
3. **Hordes** have ids, a history (`horde_formed`, `_moved`, `_merged`,
   `_split`, `_grew`, `_siege`, `_dispersed`) and a cause: the noise that
   drew most of them, and who made it. Bites, kills and breaches carry the
   horde id, so "Dale's shotgun brought horde 12 to the church" is in the
   log, not inferred.
4. **Intentions and bonds.** Errands (fetch water, food or medicine for
   named people, trade with another enclave) open and close with an
   outcome: back, empty, gave up, bitten, died, left. Debts (`owe`) come
   from being taken in, given medicine, a door held. Trust that runs high
   both ways becomes a bond, and a death leaves grief or guilt.
5. **The director** casts a lead and the people tied to them (family,
   bonds, debts, errands, the person who shut the door), picks the beats,
   links each to its cause (bitten by what had been Amanda; drawn by the
   gunshots Keith made; the errand Christina set out on), cuts chapters
   at turning points, and says why a choice was made from the `decide`
   log ("21 of the undead right there, no food or water; fear ruled out
   flee").
6. **Checkpoints and branches.** `--checkpoint-every N` saves the whole
   sim at midnight; `zombiesim resume` copies the run up to that day into a
   new folder, applies one change (`--set` or `--do kill:ID`,
   `gunshot:BLD`, ...) and runs on. A branch with no change replays the
   original event for event (a test checks it).
7. **Smaller mechanics.** Trade at another enclave's gate (traded, turned
   down, robbed); living in a car and siphoning fuel; holding the door so
   others get out; radios that die with their batteries and broadcasts
   that go silent; dogs that warn; the Navarro lake houseboat and island
   cabin, reached by boat; and once the cordon lifts, word that you can
   walk out, which some take: of 383 people who set out on foot after
   day 40 in the small county, 93 got out and 236 died on the way.

What the director still does badly:

- **Ensembles are loose.** Casting by ties pulls in people who only
  "waited on the same errand"; a story of 8 strangers in one town reads
  as a patchwork until one of them dies. Weight ties by how much the two
  people shared (days in the same building, debts both ways) and cap
  the cast at the people who meet on the page.
- **Leads who live go quiet.** A survivor's own log thins out after the
  first two weeks; their chapters fill with other people's errands. The
  long middle needs its own events (see section 3: hunger, fights over
  rations, someone leaving).
- **Gate lines** are folded per host and door over 12 hours ("turns Willie
  Gonzalez and Joe Martin away"), but week 1 is still mostly doors.

## Next: normal life, scarcity, and how groups are run

A run with no outbreak at all (the "dud" seed, 40 days, power and water
holding) still lost 4,535 people to starvation, 3,201 to thirst and 733 to
untreated illness. Nothing in the sim keeps normal life going: food only runs
down (no store or pantry is ever restocked, nobody shops), people drink only
inside a building, and everyone is on a survival clock from the first tick.
A man stuck in traffic on day 1 chose to wait in his car and died of thirst
there 3.7 days later. And groups are all run the same way: one leader, picked
by a fixed score, whom everyone follows until their trust drops below 1.5
and they walk off alone.

### A. Normal life holds until it breaks (done: `supplies.py`)

Done, with an outbreak switch (`run.outbreak=false`) to test it. 40 days
with no outbreak at all, before and after:

| | before | after |
|---|---|---|
| small county (10,000) | 2,621 dead (2,186 starved, 377 thirst, 48 illness); a false alert on day 28 sent everyone running | 0 dead |
| Navarro (57,200) | | 21 dead (13 illness, 8 starved) |

The false alert: the alert counted every death as the outbreak's, so the
first starvation deaths set it off. It now counts only the infected and the
people the undead killed. Also fixed on the way: a crowd of children and the
bedridden could qualify as an enclave with nobody to lead it (a crash), and
one crashed seed no longer sinks a sweep.

The outbreak sweep moved ([guide](python-simulation.md)): median 5.8% alive (was 3.7%), with the
best runs near 80% because a won run stays won. The median is now just
above the 2-5% target; nudging the typical strain up a little would bring it
back. Still open: 417 of Navarro's 889 shops were nearly empty by day 40 on
an ordinary run, so its shops hold too little for its people.


- **Supplies come in while the outside world works.** Stores and pantries
  restock at a normal rate; deliveries thin out and stop as the state's
  stress rises (the power and water model's Texas stress number is the
  switch). Panic buying strips the shelves first.
- **Routine eating and drinking.** People who aren't sheltering eat and drink
  as part of the day: at home, at work, at a gas station or a store, at any
  working tap.
- **Nobody dies waiting in a car.** Hours with no movement, or no water,
  and they walk home or to the nearest open building.
- **Test:** a 40-day dud run ends with thirst and starvation deaths near
  zero and total deaths near a normal county's death rate.

### B. A lead-in: the days before (after A)

Start the run 1-3 days before the first bite, cheaply, with routine only.

- **A quiet first chapter** for the director: who works where, who is
  estranged from whom, who keeps a full pantry and who doesn't.
- **A natural start:** people are where their routines put them when it
  begins, not at assigned start positions.
- **A built-in check:** anyone who dies of thirst or hunger before the
  outbreak is a bug.

### C. Hunger strains a group, and can break it (done: `scarcity.py`)

Done, tested on East Navarro, with a switch (`scarcity.enabled=false`) that
gives the old run byte for byte. What went in is below the results; what was
left for D is at the end.

Across 12 East Navarro seeds the groups went on rations 229 times, food was
stolen 462 times and noticed missing 293 times, 96 households or groups of
mouths were thrown out and 130 groups split, spread through day 80. The
outcomes moved a little:

| 12 seeds, East Navarro | before | with C |
|---|---|---|
| median alive | 10.5% | 9.1% |
| middle half | 7.7-49.2% | 7.7-30.0% |
| the undead gone | 4 | 3 |
| median escaped | 1,678 | 2,152 |

Three weak strains did much worse with C on (89.8% to 36.8% alive, 98.9% to
71.2%, 35.7% to 27.8%), but the extra dice C rolls make a run go its own way
from day 1. To tell C's effect from chance, 8 more seeds ran on one weak
strain (`strain.virulence=-1.5`) with C on and off:

| 8 seeds, virulence -1.5 | C off | C on |
|---|---|---|
| median alive | 21.4% | 42.4% |
| middle half | 13.2-57.5% | 13.6-83.4% |
| the undead gone | 3 | 3 |
| median escaped | 3,235 | 2,924 |

Six of the eight seeds land within a few points either way; the other two
(49% to 84%, 22% to 68%) did better with C on, from how the run went, not
from hunger. So C doesn't push outcomes one way; the drops above were the
spread of chance.

What went in, against the list below:

- Rations, eats-last, and trust lost each hungry day: as planned. "Seen
  eating better" is the leader on full rations while the group is on less.
- Suspicion: theft is real (hoarders, who then stop sharing, and parents
  feeding a child); blame lands on the thief if seen, else on whoever has the
  least standing.
- The group acts: only the harsh answer is new here (turning out mouths below
  4 days a head). Sending people out, moving, trading and raiding were already
  there and still fire on their own triggers; tying the choice to how the
  group is run is D.
- Splits: as planned, along trust lines, behind a rival, with families, a
  share of the food, and the old gate shut to them for 10 days (30 for those
  thrown out).
- Personality made visible: cast lists and the miner's life view show each
  adult's temperament from the traits that stand out.

Left for D: enclave leaders change hands quietly when the leader goes out on
a raid or a clearing party, and much of the leader churn in families is
deaths and departures, not politics. The median nudge back toward 2-5% waits
until D is in.

- **Rations.** A group short of food cuts rations; each day of hunger
  erodes members' trust in the leader, faster if the leader or the leader's
  family is seen eating better, slower if the leader goes hungry too.
- **Suspicion.** Food that goes missing gets blamed on someone (the newcomer,
  the one who ate last); trust in them drops for everyone who believes it.
  Some of it really is theft (a hoarder, a parent feeding their child).
- **The group acts before it starves.** An empty larder forces a choice:
  send someone out, move the whole group, trade, raid, or turn out the
  mouths it can't feed. Which one depends on how the group is run (D).
- **Splits, not just leavers.** Today members walk off one at a time. A group
  under strain should break along its trust lines: a faction leaves together
  behind its own leader, taking (or fighting over) a share of the food.

### D. How a group is run (done: `rule.py`)

Done, tested on East Navarro, with a switch (`rule.enabled=false`) that gives
the C-only run byte for byte. Across 12 seeds: 225 changes of rule (14
councils and 19 rules by fear from the start; 21 starving councils handed
power to someone promising to fix it), 466 rivals courting a group, 100
challenges (58 coups, 2 leaders killed, 14 splits, 12 exiles, 14
backdowns), 290 votes (raids pass 59 of 131, throwing someone out 40 of
115, clearings 30 of 44), and 63 contested successions.

| 12 seeds, East Navarro | C only (D off) | C and D |
|---|---|---|
| median alive | 9.2% | 10.9% |
| middle half | 7.4-35.6% | 8.0-67.3% |
| the undead gone | 4 | 3 |
| median escaped | 2,120 | 1,952 |
| enclaves formed | 200 | 227 |
| enclave leader changes | 477 (2.4 each) | 581 (2.6 each) |

Outcomes are within the spread of chance. Leader churn did not fall, but it
changed: with D off most changes were silent (the leader joined a raid, a
family that took them in, or a new enclave where they sheltered, and the
group's leadership moved without a word). With D on, every change has an
event and a reason, about 140 of them are politics on purpose (coups,
successions, councils handing over), and the rest are deaths and leaders
who don't come home: 105 "never came back" from a raid, 68 "stayed away"
3 days, 46 "died on the raid". Still open: why so many raid leaders are
alive but not back with their party when it gets home.

What went in, beyond the list below: a leader out on a raid or clearing
stays the leader (someone minds the place); an enclave leader elsewhere is a
visitor, not absorbed into another enclave or family, heads home when it's
safe, and is replaced after 3 days away; a raid party that scatters still
belongs to its enclave. Councils need relationships to grow, and trust
between people sheltering together barely moves from where strangers start
(3.5 against 3.0), so councils come from kind, sociable groups with nobody
standing out rather than from trust built up over weeks: that is the next
thing to fix for group dynamics.

The plan as written:


Groups shouldn't all be cults. How a group is run should come out of who is
in it and how they feel about each other, and change under pressure:

- **One strong leader**, followed willingly: high trust in the leader, a
  leader with nerve and leadership. Fast decisions; stable while things go
  well.
- **Authoritarian:** a leader with violence and little compassion, members
  who fear more than trust. Strict gate, harsh rationing, exiles. When the
  leader is weak (low nerve or leadership, or just lost people), rivals make
  plays for power: they court followers with food, favors and protection,
  then challenge when the leader's support (members' average trust) falls
  below theirs. A challenge ends in a backdown, a coup, a split, or a killing.
- **Council or shared leadership:** high trust all round, sociable and
  compassionate members, no one standing out. Big calls (raid, clearing,
  gate, exile) go to a vote weighted by standing. Slower and sometimes
  deadlocked, but fewer splits, and they share food more evenly.
- **Drift between them:** a council that starves can hand power to whoever
  promises to fix it; a tyrant who loses a raid can be overthrown; a strong
  leader's death leaves a contested succession.

Every turn logs an event (`ration_cut`, `accused`, `faction`, `challenge`,
`coup`, `split`, `vote`, `exile`), so the long middle gets its own chapters.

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
- **Weather:** cold snaps (the undead slow down, fuel goes faster), rain (sound
  carries less), fog (sight drops), a creek flood that cuts the bridges.

Put these behind a per-run "scenario" drawn from the seed in `Sim.__init__`
and log it as the first event, so a sweep can compare stories by scenario.

## 3. Events from the systems already there

Each of these is a rule on top of sound, trust, knowledge or groups, so it
fires or not depending on circumstances rather than on a script.

**Sound and the undead**
- Car alarms and gas leaks: a breached building or a crash makes a noise that
  pulls a crowd somewhere new.
- A horde drifts into a town: a slow siege, and a choice between leaving
  before it arrives and staying quiet. *(Hordes and sieges are now named and
  logged with their cause; the choice to leave ahead of one is not yet.)*
- Fire: a generator, a candle, a gunshot or a breach starts a fire that spreads
  between buildings and drives people into the open; the smoke is seen from
  kilometers away and becomes a rumor.
- A dog barking or a baby crying in a hiding place: quiet them, or leave.
  *(Dogs now warn of the undead; the cost of the noise is not yet.)*
- A body in the house: someone killed inside who may or may not rise, and
  someone has to check.
- Slow decay: over 100 days in December, the undead could slow down or fall
  apart, so the late game changes character instead of just thinning.

**People and trust**
- Coups: when trust in a leader collapses, someone challenges them (a vote, a
  fight, or a split) instead of members quietly leaving (`_dissent`).
- Hoarding and theft inside a group: caught or not, then trust and exile.
- Bonds and grudges: high mutual trust becomes a bond that changes choices
  (won't leave without them, takes risks for them); betrayal by a bonded
  person becomes a grudge. *(Bonds, debts, guilt and grief: done. Grudges:
  not yet.)*
- Someone goes missing: search or not; they may come back days later, maybe
  bitten.
- Trade between enclaves, as the alternative to raiding, with trades that go
  wrong. *(Done: traded, turned down, robbed at the gate.)*
- Bite paranoia: a group demands everyone be checked, and someone refuses.

**Knowledge and radio**
- False rumors: "the island is safe" when it is overrun, a fake rescue point
  that gathers the living and then the undead.
- Broadcasts that bait: an enclave recruiting skills, or raiders using a call
  for help as a trap.
- Last messages: a radio operator's final broadcast, which others hear and
  act on. *(Broadcasts now go silent when the operator dies; the last words
  themselves are not yet.)*

**Places**
- Boats and the island: *(done for Navarro: the houseboat and island cabin
  on the lake, reached from the marina when it has a boat.)*
- Running dry: fuel, insulin and other chronic meds already exist; make
  running out a visible event that forces a trip. *(Done through errands:
  water, food and medicine runs for named people; siphoning fuel.)*
- Late escapes: a gap in the cordon, an abandoned checkpoint, a convoy, so
  getting out stays possible after the first night. *(Done: word spreads
  that the line is open, and some walk out.)*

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

## 5. Animals

Today there are dogs (a count per house: they bark at the undead, warn the
people inside, and someone who understands sound keeps them quiet) and hens
(a count per farm: they lay for whoever tends them). Nothing else lives in
the county. Animals never turn; whether the undead go for them is a switch.

- **Kinds.** Pets (dogs, cats), livestock (cattle, horses, pigs, goats,
  chickens) and game (deer, feral hogs). Herds and flocks are counts on a
  farm or a pasture, not agents; a dog can belong to a person and go where
  they go.
- **`animals.dead_attack`**: `none` (the undead ignore them), `livestock`,
  or `all`. When the undead do attack them, a herd under attack is a noise
  and a feast that draws and holds a crowd: a farm can buy its people a
  night, or bring every one of the undead for miles. Killed animals don't
  rise.
- **What they give.** Meat (slaughter, with a carcass that spoils within
  days without power), milk and eggs while someone tends them, horses
  instead of fuel, and hunting, where every shot is heard.
- **What they cost.** A dog that barks in a hiding place; cattle bawling
  when nobody milks or waters them; stock breaking through fences onto the
  roads; pets left behind, then packs of them gone feral.
- **Attachment.** People go back for the dog, won't leave without the
  horse, and grieve them; a dog can hold off one of the undead long enough
  for a child to get away.
- **Viewer.** Herds drawn on their pasture, a dog at its owner's heel.

## 6. Building interiors

**Phase 1 done** (`rooms.py`, `interiors:`): rooms you can see. Layouts for every
building type, the living and the undead placed in rooms by what they're doing,
rooms in the frames and in `bitten`/`turned`/`fever`/`sat_with`/`isolate`/
`locked_away`, a floor plan in the viewer's building tab, and story lines that
name the room. It changes no outcome (same log with it on or off, bar the room
fields). Next, phase 2: rooms that matter (a fight in one room, a locked door the
undead must break, hiding in a closet), which will need the sweep recalibrated.

Before, a building was a set of floors: people and the undead are on a floor,
a fight is everyone on that floor, and the viewer lays the figures out in a
grid. So you can't tell the bedroom from the gym, and "locked in a room" or
"sits at their bedside" has nowhere to happen.

- **Rooms.** Generated from the footprint and the building type: a house
  has a kitchen, a living room, bedrooms and a bathroom; a school has
  classrooms off a hallway and a gym; a hospital has wards, an ER and a
  stairwell; a church a nave and a back room. Doors, stairs and windows join
  them.
- **Mechanics that need them.** Locking someone in (isolation, the bitten);
  hiding in a closet or under the stairs; barricading one room while the
  undead have the rest of the house; a fight in one room, not the whole floor;
  sound and sight through doors; the gym of a refuge falling while the
  classrooms hold; a fever in the back bedroom.
- **Cheap by default.** Rooms only matter where the undead are inside or a
  crowd is gathered: keep floor-level bookkeeping everywhere else and
  switch a building to rooms when it gets interesting.
- **Viewer.** Click or zoom into a building for a floor plan: rooms, who
  is in each, the undead, doors open or shut, barricades.
- **Story.** Events name the room ("in the back bedroom of the Reed
  house"), and the director can stage a scene inside.

## 7. Ranged combat: what's there and what isn't

There:
- **Fire before contact.** Out in the open, the armed with nerve shoot at the
  undead closing on them, a round for every ~40 m, with range penalties and
  less sight at night (`combat.approach`).
- **Keeping watch.** Rifles on roofs, at windows and at roadblocks, with
  line of sight through roofs, trees and fences (`watch.py`, `sight.py`).
  They pick targets (the undead coming for the building, brutes, howlers
  first), and every shot is heard for kilometres and draws more of the undead.
- **People against people.** Raids met at the door, sentries warning off or
  shooting strangers, a guard at dusk taking a bloodied survivor for one of
  the undead, skirmishes that close from range (`gunfight.py`).
- **The dice.** Shots a round, magazines and reloads, penetration against
  armour, range bands, carried ammo. Aiming for the head comes from
  knowing to (`know.py`).

Not there yet:
- Stray rounds: a miss in a crowded room never hits anyone else.
- Shooting from a moving car, or at one.
- Choosing a quiet weapon to avoid drawing the undead (the sound is modelled;
  the choice isn't).
- Shooting down a hallway or across a room (needs interiors, section 6).
- Hunting (needs animals, section 5).

## Suggested order

0. **Normal life, scarcity and how groups are run** (the section above, in
   order A, C, D, then B). This is most of what "the long middle" below
   needs.
1. **The long middle.** Weeks 3-10 are errands and attrition. Rations,
   hoarding and theft, coups, someone leaving, someone going missing and
   coming back: these give a surviving lead their own chapters.
2. **Raids as fights, with grudges**, so a raid is a battle with losses on
   both sides and a memory afterwards.
3. **A tighter cast** in the director: weight ties by time spent together,
   and keep the cast to people who meet on the page.
4. **The thread layer and coverage report**, so loose ends and event kinds
   that never fire show up in a sweep instead of in a reading.
5. **A per-run scenario** for the start, the authorities and the weather.
6. **A seed sweep for calibration** (done: `zombiesim sweep` reports the
   spread, the strain of each run, and which side was gone and when). Still
   true: one run per setting can't separate a knob from chance; tune on
   20-40 seeds.
