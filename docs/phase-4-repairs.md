# The last repairs of Phase 4

28 December 2026. [The retrospective](phase-4-retrospective.md) of Phase 4 left a short list, and Preston played all of Navarro on the same evening and made another. **Parents now find their children on a school day, every house has a way to the road, and one can see at a glance who is alive and who is not.** The engine goes from version 13 to 14; runs that were kept go on, but the same seed gives another outbreak.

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

**Severity** was measured again over 98 severe outbreaks. Little Tallis, behind closed doors, 50 seeds: 2,559 dead on average before, 2,383 now (95% of the difference between −521 and +140). East Navarro, emergency room, 48 seeds: 1,172 and 1,224 (−100 to +207). Neither is more than chance, and nothing was tuned.

## What is told

- Two people who lose touch on an ordinary day and find each other in the outbreak have that in their stories.
- "Dead" at the top counts those who lie still. Whoever got up again is one of the undead.
- "Since you last looked" counted people twice who had left the county bitten and turned outside.
- The four faults in the retrospective's list of stories are corrected.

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

One more came up on the way: one of the undead who joined a fight from another side than expected cut through the corner of a house.

## Three families in this engine

The films of [4D](phase-4d.md) show outbreaks of engine 13, and with parents who find their children these go another way. New ones, a minute each, unedited:

| Film | Where | What happens |
|---|---|---|
| **83** | Little Tallis, seed 44, `closed_doors`, from tick 394, following Genevieve Neill (7621) | Day 2, 04:25: she takes the Days in, parents with two small children. 04:50: she leads them to the high school. **05:00**: 17 of the undead come, and she goes on without them. The four stay together |
| **84** | Seed 2, from tick 248, following Bruce Hendrickson (612) | Day 1, **16:45**: four of the undead reach the family at home. He gets one off John and one off Joshua, and dies there. All five are dead by 18:15 |
| **85** | Seed 44, from tick 319, following Isabella Beecher (9320) | Day 1, 22:40: she and her three brothers turn back at night. **22:45**: she goes on without Mike, who is too slow. She is dead at 23:15, he hears it at midnight and dies at 02:20 |

## Not done here

- **Police who answer calls** when an outbreak begins: Preston wants them, in [Phase 6](product-roadmap.md#phase-6--customization-and-replayability).
- **Up to 245 people go as one**, behind one leader. I would let them part into families once they are out of a shelter. That is Preston's to decide.
- **Whether who freezes in the street stands still.** The same.
- An app that installs over the one before, whichever branch it comes from, needs a signing key that only Preston can add.
