# Phase 3, looked back on

17 to 26 December 2026, pull requests #4 to #42. **Phase 3 set out to move the simulation from Python to a Rust engine fit for a phone. It ends with that engine, an Android app that shows a county from the map down to a room, and people and undead that behave believably when watched up close.** This is what was built, what was put right at the end, what is still wrong, and what Phase 4 can build on.

## What was built

| Part | Pull requests | What it gave |
|---|---|---|
| A, B: the start | #4 to #11 | Roads and routes, random numbers, settings and strains, geography, residents with families and names, jobs, schools and care, and the first moment of a run, all made by Rust |
| C: the tick | #12 to #14, #16 to #27 | Sound and light, the undead, what people notice and know, refuges, routines, decisions, walking, driving, deaths, fights, evacuation, needs, groups, rations, grief, rooms |
| D: the past | #28 to #31 | Saves that survive being killed, the history of anybody at any moment, playback, export, and an audit over 100 days with 14 repairs |
| D.1: afterwards | #32 | Ordinary life comes back after an outbreak that is over |
| E: the app | #33 to #36 | The county in Godot, an Android app at 60 frames a second on the Pixel 7a, long runs that stay fast |
| Severities, infection | #37, #39 | Four named outbreaks; bites always infect, scratches one time in four |
| F: the look | #38, #40, #41 | Pixel art from the county down to a room, interiors, what an outbreak leaves behind, look D, fights blow by blow, a performance audit |
| G: behavior | #42 | The undead sense, choose, remember and take hold; doors, walls and crowds; nobody sits by. [Report](phase-3g.md) |

Two things changed on the way. **Matching Python was given up on 18 December** in favor of a better simulation with its own exact replay ([priorities](rust-migration-priorities.md)): milestones A to B2 match it to the bit, and later ones use it as a guide. **Godot replaced the planned Flutter app** on 23 December.

### In numbers

| | |
|---|---|
| Code | about 116,000 lines of Rust, of which 22,500 are tests, and 5,700 of Godot script |
| Tests | 538 in Rust, 15 files of checks from Python, the app's own checks on desktop and on an Android emulator |
| East Navarro (8,922 people) | 12 to 16 ms for five minutes of the county's life, 90 MiB |
| All of Navarro (57,200) | about 100 ms on a quiet first day and up to 250 ms at the worst measured before 3G, 300 to 350 MiB |
| On the Pixel 7a | 60 frames a second, 597 MiB in East Navarro and 941 in all of Navarro. Last measured with version 0.3.96, before fights and 3G |

### What holds

- **The same seed gives the same run**, to the last byte, and a run that was saved, killed and resumed ends where one never stopped does. Every stage has a test for it.
- **Watching changes nothing.** The camera, open buildings and played fights leave the run as it is.
- **What the picture shows comes from the record.** Blood, broken doors and every blow belong to something the engine wrote down.

## Put right in this look back

Found by going through the open points of all the reports, and by counting, in the record of a 36-day Hard-won run, who does the same thing again and again.

| What was wrong | What happens now |
|---|---|
| Children were left at school when whoever was to fetch them couldn't: 225 of them at eight in the evening | On the hour, somebody at home whose days are ordinary goes for them |
| Whoever was still hurt after the all-clear lived on as if the undead were at the door | A wound that lets them be moved heals at home |
| When a group left the county together, each of them took over as leader from the one before, all within the tick | Whoever stays leads those who stay. If all go, nothing is said |
| Families set out at night on foot, with children, over many kilometers | Farther than 1 km they wait for the morning |
| People looking for a child or a husband walked back and forth between two places every few minutes | If nobody is there they wait, an hour at first and up to twelve, and a place that turned them away counts for less |
| On an island without a boat people tried the dock every five minutes, and stayed there after the all-clear | They think again after six hours, and somebody comes for them once it is over, with a boat of their own |
| A family could be told that their own home was full of strangers | Their own home always has room for them |
| A camera on the way to a fight that is out of view saw whoever ran there run by again, up to three times in five minutes and at up to 65 m/s: they were forgotten on arrival and begun anew | They come by once. Whoever comes into view halfway is where they would be had one watched all along |
| In an open house somebody could go to a window through an inner wall, when no way led there | They stay where they are, and take a window that they can get to |
| The trace of film 41 told of nine rounds and eight shots | A sentry had taken a neighbor for one of the undead and shot them. The trace now tells what every round went at |

In the app, "Compare close-range looks" has moved from the menu to the developer sheet, since D was chosen. And when the simulation runs at five minutes a second, nobody who is slow out of a door vanishes in the street any more. Nor does anybody race to a fight or run there twice: Preston saw undead "zip" past others in the films, and it was the playback that made them wait and then hurry ([more](phase-3g.md)).

**After that came a clean-up of the picture**: a hitch in fights, people who ran too fast, rescues and escapes one could not read, shots nobody seemed to hear. [What was wrong and what it is now](phase-3-cleanup.md).

**The record, counted again.** Two Hard-won runs of East Navarro over 36 days (seeds 2 and 4) have no chain of tries at the same car or boat, nobody is told more than five times that a place is full, and nobody is turned away from the same door more than 14 times. Two chains are left, and they are rare: one person tried every five minutes for three hours to get to a place with no way to it, and two people went back and forth between home and the group in their refuge about every six hours for weeks.

**The severities with these repairs**, on the engine as it is now, with the slower Severe that Preston chose for Little Tallis. Eight seeds each for Severe, four for the others; the dead are medians, with the lowest and highest.

| | East Navarro | Little Tallis |
|---|---|---|
| Severe, dead by day 7 | 1,549 (372 to 2,366) | 3,548 (868 to 4,769) |
| Severe, dead by day 14 | 2,531 (890 to 3,351) | 4,612 (2,166 to 5,972) |
| Severe takes hold | 8 of 8, one of them slowly | 8 of 8 |
| Hard-won, dead by day 35 | 2,144 (306 to 2,540), all recovered | 3,966 (2,942 to 5,589), all recovered |
| Contained, dead by day 19 | 74 (58 to 85), all end | 54 (38 to 122), all end |

On the engine that Astra passed, East Navarro had 1,471 dead by day 7 and 2,265 by day 14 in Severe, 3,061 by day 35 in Hard-won and 57 in Contained. So the repairs change how single runs go, and Severe and Contained hardly as a whole. Hard-won is lower in the median, over four seeds, and one of them was over early with 306 dead. That has happened before (301 in the eight seeds of the [first measurement](outbreak-severity.md#after-phase-3g-engine-6)).

## Still wrong, in the order I would take it

**For Phase 4, since players will see it**

1. **Fights that move outside.** When people run out of a house and are caught at the door in the same tick, only the fight inside is shown.
2. **Shots from far away.** Somebody who covers several hundred meters in the tick in which they shoot is shown firing from where they began (8 of 201 looked at).
3. **Blows out of reach in a large fight.** With a dozen on each side, a quarter of the blows are shown before the two have reached each other (one in thirteen in smaller fights).
4. **Orphans.** Children with nobody left are found and fed, but nobody ever takes them in for good.
5. **An ordinary day before the outbreak.** Runs begin on the evening it starts, so nobody has been seen living as usual.
6. **Which door was broken** is not in the record, so the picture shows a likely one.

**For the engine, when it is next opened**

7. **True outlines of buildings.** Houses are rectangles, in the middle 1.4 times too large. Since 3G walls count, so this changes how runs go, and doors and yards with it.
8. **Rooms decide nothing.** A fight is settled for a whole floor and people are given rooms afterwards. Holding a bedroom door is not possible yet.
9. **Doorways hold any number.** Nobody is slowed or crushed in one.
10. **Leaving is weighed by the whole house.** Whether to go depends on how many undead are about it, not on the door that is free.
11. **Little Tallis has no outlines**, so its houses have no sides and its people keep the old rule for leaving.

12. **Somebody without a way tries again at once.** One case in two runs of 36 days: 37 tries in three hours. A wait like the one at the dock would end it.

**Not known yet**

- How warm the phone gets in a long session, and how the last version runs on it. "Measure drawing" in the developer menu takes three minutes and is still wanted from the Pixel.
- How an outbreak in all of Navarro goes with the new strains. Only its first day was played.

## What to keep doing, and what not

- **Watching found what tests did not.** The hours-long mauling in a house where everybody hid passed every test and every statistic. It turned up when a scene was chosen for a film. Phase 4 should begin each part by following a few people through a whole day.
- **Counting found what watching did not.** 225 children sat at school at eight in the evening, and the first version of the noise rule caught four fifths of the undead at one running engine.
- **A change to behavior moves the severities.** Each has to be measured over several seeds, and a single seed proves nothing: in 3G one seed went from 5,000 dead to 96 with no fault anywhere.
- **Tests tied to one seed break when the engine changes.** About a dozen had to be given a stronger outbreak in 3G. New ones should make their scene by hand.

## Is Phase 4 ready to begin?

**Yes.** Everything it needs to tell a household's story is recorded: who was where, what they knew and when, who hurt whom, who left with whom. None of the points above changes the shape of a save. I would take 1 to 6 as part of Phase 4 and leave 7 to 12 for a small engine milestone of their own.
