# The last repairs of Phase 4

28 December 2026. [The retrospective](phase-4-retrospective.md) of Phase 4 left a short list, and Preston played all of Navarro on the same evening and made another. **Parents now find their children on a school day, every house has a way to the road, and one can see at a glance who is alive and who is not.** On 29 December he asked for two more: **a crowd breaks up into survivor groups once it leaves its shelter, and whoever is too frightened to run stands still.** The engine goes from version 13 to 15; runs that were kept go on, but the same seed gives another outbreak.

## Parents and children

An outbreak that became known on a school day left up to 557 children apart from their parents for days. A ride home skipped every child who already knew, parents expected them at home, and calm people hardly ever thought again.

- Whoever comes for one of theirs takes them along, alarm or no alarm.
- A parent looks first where the child was, then where they hear the child has gone: from those who stayed there, or over the phone. Whoever goes on with other people's children leaves word where to. Nobody knows a place they have not seen or been told.
- A child under 13 waits with a grown-up for as long as one stays.
- Finding each other again after a day apart is in both their stories.

| Children apart for a day or longer | Before | Now |
|---|---|---|
| Three outbreaks that became known on a school day | 557, 428, 154 | 27, 19, 12 |
| Two others | 19, 7 | 0, 8 |

Four more outbreaks, played only with the new engine, have 0 to 4. (The 27 is from a build shortly before the last one, the others from the last.) The rules are in `rust/sim-core/src/tick/apart.rs`.

**Severity** was measured again over 98 severe outbreaks (with engine 14; [below](#survivor-groups-and-people-who-freeze) with 15). Little Tallis, behind closed doors, 50 seeds: 2,559 dead on average before, 2,383 now (95% of the difference between −521 and +140). East Navarro, emergency room, 48 seeds: 1,172 and 1,224 (−100 to +207). Neither is more than chance, and nothing was tuned.

## Survivor groups, and people who freeze

People who hide together at a school or a market become one group, of up to 245 people. All of them walked behind one leader when that one left, even to look for food.

- **At most twelve walk together.** Only a family that is larger, a raid, and up to fifteen people led out of danger may be more.
- **Who stays together:** first a household, then relatives elsewhere and the people closest to them. Children without a grown-up of their own stay with the leader. Those who have nobody go together, up to six of them.
- **On an errand** the leader takes only their own along, and the others wait inside. **Whoever leaves for good** goes with their own, and the others choose somebody else to lead them. **With the undead at the door** every group decides for itself: some run, each its own way, and others hide or stay in fear.
- **Whoever freezes in the street stands there for five minutes**, and then tries to get away. They used to walk on. Somebody of their own who keeps going takes them by the hand, and a small child goes with whoever leads it. Nobody freezes twice in a row.
- Whoever follows a leader who stands frozen may run without them, and takes the small children of the home along.
- Both are in people's stories: "The group breaks up, and she goes on with five others. They had been 35, too many to stay together."

In one severe outbreak of five days 1,083 people stood frozen in the street, and 376 more were taken along by their own. A severe outbreak in Little Tallis has about 18 such partings. The rules are in `rust/sim-core/src/tick/parting.rs` and `decide.rs`.

| 98 severe outbreaks, dead on average | Engine 14 | Engine 15 | 95% of the difference |
|---|---|---|---|
| Little Tallis, behind closed doors, 50 seeds | 2,383 | 2,330 | −331 to +224 |
| East Navarro, emergency room, 48 seeds | 1,224 | 1,188 | −197 to +125 |

Neither is more than chance, and nothing was tuned. That holds because nobody freezes twice in a row: in a trial where people could, about a quarter more of them died in Little Tallis.

## What is told

- Two people who lose touch on an ordinary day and find each other in the outbreak have that in their stories.
- "Dead" at the top counts those who lie still. Whoever got up again is one of the undead.
- "Since you last looked" counted people twice who had left the county bitten and turned outside.
- The four faults in the retrospective's list of stories are corrected.
- A family torn apart on the road is told of after an hour. It took three.

## Watching

- **Speeds are times**: real time, 4, 10 and 30 seconds a second, 1, 5 and 30 minutes a second, and fastest. The camera takes 10 seconds a second when danger is new.
- **The view turns**: Q and E, the right mouse button, a finger that rests and then moves, or two that twist. The county map keeps north up.
- **Highlights**, a button at the right edge: the undead dark red, special ones bright red, the living yellow, also through roofs and walls. Whoever is bitten is one of the living there, for nobody knows yet. Off at first, and remembered.
- The eye button says whom it follows and why.

![Highlights: a school full of people at night, and the undead at its door](phase-4-repairs/6-highlights.jpg)

## The county

| In all of Navarro | Before | Now |
|---|---|---|
| Homes without any way to a road | 7,040 | 37 |
| Cars on the grass on an ordinary evening | 5,747 | 273 |
| Of those at the hospital | 139 | 0 |

About 8,500 lanes lead from houses, farms and works to the nearest road, around what stands in between. A road that ended in nothing has a turning circle, a barrier, a farm gate or somebody's lot now. Apartments, public buildings and works have places to park, as many as they need; along streets comes next, and grass last. A shed has the walls and the roof of the house it stands by. People on foot take the lanes, too.

| | |
|---|---|
| ![Apartments](phase-4-repairs/1-apartments.jpg) | ![A street with a turning circle](phase-4-repairs/2-turning-circle.jpg) |
| ![A farmhouse](phase-4-repairs/3-farmhouse.jpg) | ![A road that ends at a gate](phase-4-repairs/4-gate.jpg) |

To lay all of this out takes the land of Navarro 1.7 s here, 1.1 before. It is done once, when a county is opened.

## The old footage list, [issue 45](https://github.com/pres1017/zombieSimulator/issues/45)

| Seen | Now |
|---|---|
| The camera jumped as Janet pulled free (film 81) | Found. At another pace everybody kept their share of the way, but whoever had just set out was still gathering speed, and came to stand up to 18 m from where they were. In a test that follows 29 people through fights and 125 changes of pace: 11 leaps before, none now |
| Janet walked through two fences (film 81) | Whoever crosses a fence climbs over it. The engine still knows of no fences: they slow nobody |
| Rows of the same furniture | A large kitchen had only counters. It has stoves, sinks and refrigerators between them now. Wards with rows of beds are as they should be |
| Fights indoors are hard to read (films 63, 81), and markers are lost when one zooms in (film 15) | Highlights keep the undead and the living apart at every distance but that of the whole county. Without them it is as it was |
| A wound without a stroke | As it was, and by intent: where the two do not reach each other in the five minutes, the wound is shown and no stroke in the air |

Two more came up on the way. A camera that stayed with somebody about to set out from a building could jump to where they would end up, 150 m off, and back. And one of the undead who joined a fight from another side than expected cut through the corner of a house.

## Three moments in this engine

About a minute each, unedited, from severe outbreaks in Little Tallis behind closed doors. In 83 and 85 everybody is highlighted.

| Film | Where | What happens |
|---|---|---|
| **83** | Seed 22, from tick 751, from above | Day 3, 10:35: somebody who was bitten the night before dies in Prairie Market, where 52 people hide as one group, and gets back up. **10:40**: they break up into 14 groups. Eleven run, each its own way, and three stay inside in fear |
| **84** | Seed 46, from tick 772, following Jane Parker (8088) | Day 3, **12:30**: one of the undead reaches Crossroads Market. The 35 people there part, and she leaves for the high school with five of them. Two other groups leave as well, and five stay |
| **85** | Seed 1, from tick 173, following Israel Gonzalez (7045) | Day 1, 10:25: he walks into the undead. **10:30**: six of them are right there, and he stands still for five minutes. 10:35: he runs, and gets away |

## Not done here

- **Police who answer calls** when an outbreak begins: Preston wants them, in [Phase 6](product-roadmap.md#phase-6--customization-and-replayability).
- An app that installs over the one before, whichever branch it comes from, needs a signing key that only Preston can add.
