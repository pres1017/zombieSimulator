# Phase 3, looked back on

17 to 27 December 2026, pull requests #4 to #42. **Phase 3 set out to move the simulation from Python to a Rust engine fit for a phone. It ends with that engine, an Android app that shows a county from the map down to a room, and people and undead that behave believably when watched up close.** This is what was built, what was put right at the end, what is still wrong, and what Phase 4 can build on.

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
| Code | about 118,000 lines of Rust, of which 23,200 are tests, and 5,900 of Godot script |
| Tests | 540 in Rust, 15 files of checks from Python, the app's own checks on desktop and on an Android emulator |
| East Navarro (8,922 people) | 12 to 16 ms for five minutes of the county's life, 90 MiB |
| All of Navarro (57,200) | about 100 ms on a quiet first day, 180 to 270 ms in a contained outbreak, 400 to 500 ms on average in a severe one (several runs side by side). 300 MiB at first, 540 to 760 MiB after one to two weeks |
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
| In all of Navarro a single morning took up to 5.4 s to work out. Everybody who thought about leaving asked the whole county who else was in their house | They ask only if a child in their care is there. The same morning takes 1.3 s, and every outcome is the same |
| The trace of film 41 told of nine rounds and eight shots | A sentry had taken a neighbor for one of the undead and shot them. The trace now tells what every round went at |

In the app, "Compare close-range looks" has moved from the menu to the developer sheet, since D was chosen. And when the simulation runs at five minutes a second, nobody who is slow out of a door vanishes in the street any more. Nor does anybody race to a fight or run there twice: Preston saw undead "zip" past others in the films, and it was the playback that made them wait and then hurry ([more](phase-3g.md)).

**After that came a clean-up of the picture**: a hitch in fights, people who ran too fast, rescues and escapes one could not read, shots nobody seemed to hear, and undead who turned to the wrong shot or before the gun had flashed. [What was wrong and what it is now](phase-3-cleanup.md).

**The record, counted again.** Two Hard-won runs of East Navarro over 36 days (seeds 2 and 4) have no chain of tries at the same car or boat, nobody is told more than five times that a place is full, and nobody is turned away from the same door more than 14 times. Two chains are left, and they are rare: one person tried every five minutes for three hours to get to a place with no way to it, and two people went back and forth between home and the group in their refuge about every six hours for weeks.

**The severities with these repairs**, on the engine as it is now, with the slower Severe that Preston chose for Little Tallis. Eight seeds each for Severe, four for the others; the dead are medians, with the lowest and highest.

| | East Navarro | Little Tallis |
|---|---|---|
| Severe, dead by day 7 | 1,549 (372 to 2,366) | 3,548 (868 to 4,769) |
| Severe, dead by day 14 | 2,531 (890 to 3,351) | 4,612 (2,166 to 5,972) |
| Severe takes hold | 8 of 8, one of them slowly | 8 of 8 |
| Hard-won, dead by day 35 | 2,142 (306 to 2,547), all recovered | 3,966 (2,942 to 5,589), all recovered |
| Contained, dead by day 19 | 74 (58 to 85), all end | 55 (38 to 122), all end |

These runs were made before the boats were put right. That repair acts only once there is an all-clear, so Severe, which has none, stays as it was. Hard-won and Contained were played again, 16 runs: 12 are the same to the last count, 4 part after their all-clear by one to seven dead, and the table has the new figures ([the four](phase-3-cleanup.md#how-it-was-measured)).

On the engine that Astra passed, East Navarro had 1,471 dead by day 7 and 2,265 by day 14 in Severe, 3,061 by day 35 in Hard-won and 57 in Contained. So the repairs change how single runs go, and Severe and Contained hardly as a whole. Hard-won is lower in the median, over four seeds, and one of them was over early with 306 dead. That has happened before (301 in the eight seeds of the [first measurement](outbreak-severity.md#after-phase-3g-engine-6)).

**All of Navarro, played for the first time beyond a day** (57,200 people, the strains set by hand for East Navarro):

| | Runs | What came of it |
|---|---|---|
| Severe, day 5 | 8 | 7 take hold, 3,183 to 10,605 dead; one never does. The median of all eight is 7,836 |
| Severe, day 14 | 2 | One has 19,262 dead and 13,288 undead. The other is the one that did not take hold: over with 214 dead |
| Hard-won, day 14 | 1 | 21,556 dead, 12,006 undead. Help had come, and the undead have stopped growing in number |
| Contained, day 14 | 1 | Over on day 10 with 257 dead |

So the names hold for the whole county too, but Severe fizzles in one run of eight. Eight first cases are few among 57,200 people. More of them there would be a setting to try with the counties of Phase 4; nothing was changed now.

## Still wrong, in the order I would take it

**For Phase 4, since players will see it** (1, 2 and 5 are [done in 4B](phase-4b.md#in-the-picture))

1. **Blows out of reach in a large fight.** Where more than eight stand on each side, 140 of 767 strokes were shown farther than an arm's length away, 49 of them more than 10 m (26 fights, seeds 4 and 5). Such fights are 3 in 200, with one blow in ten. In smaller ones it is one in thirteen. Most likely there is not enough time on the screen for everybody to get from one to the next; then the fight has to be told with fewer blows.
2. **Shots from far away.** Somebody who covers several hundred meters in the tick in which they shoot is shown firing from where they began (8 of 201 looked at).
3. **Orphans.** Children with nobody left are found and fed, but nobody ever takes them in for good.
4. **An ordinary day before the outbreak.** Runs begin on the evening it starts, so nobody has been seen living as usual.
5. **Which door was broken** is not in the record, so the picture shows a likely one.

Off the list: fights that begin in a house and go on before its door in the same tick were not shown. In three runs with 3,725 fights out of doors there is none any more, and the test that left them out no longer does.

**For the engine, when it is next opened**

6. **True outlines of buildings.** Houses are rectangles, in the middle 1.4 times too large. Since 3G walls count, so this changes how runs go, and doors and yards with it.
7. **Rooms decide nothing.** A fight is settled for a whole floor and people are given rooms afterwards. Holding a bedroom door is not possible yet.
8. **Doorways hold any number.** Nobody is slowed or crushed in one.
9. **Leaving is weighed by the whole house.** Whether to go depends on how many undead are about it, not on the door that is free.
10. **Little Tallis has no outlines**, so its houses have no sides and its people keep the old rule for leaving.
11. **Somebody without a way tries again at once.** One case in two runs of 36 days: 37 tries in three hours. A wait like the one at the dock would end it.

**Not known yet**

- Whether the hitch in fights is gone on the desktop with the RX 9070. It was explained and is gone on a computer without a graphics card (1,147 ms before, 13 to 22 ms now).
- How warm the phone gets in a long session. (How the last version runs on it is known since 27 December: 60 frames a second in all of Navarro, at most 959 MiB, [figures](phase-4b.md#what-it-costs).)
- How the phone copes with all of Navarro after a week. The engine alone holds more than twice as much memory by then as on the first day.

## What to keep doing, and what not

- **Watching found what tests did not.** The hours-long mauling in a house where everybody hid passed every test and every statistic. It turned up when a scene was chosen for a film. Phase 4 should begin each part by following a few people through a whole day.
- **Counting found what watching did not.** 225 children sat at school at eight in the evening, and the first version of the noise rule caught four fifths of the undead at one running engine.
- **A change to behavior moves the severities.** Each has to be measured over several seeds, and a single seed proves nothing: in 3G one seed went from 5,000 dead to 96 with no fault anywhere.
- **Tests tied to one seed break when the engine changes.** About a dozen had to be given a stronger outbreak in 3G. New ones should make their scene by hand.

## Is Phase 4 ready to begin?

**Yes.** Everything it needs to tell a household's story is recorded: who was where, what they knew and when, who hurt whom, who left with whom. None of the points above changes the shape of a save. I would take 1 to 5 as part of Phase 4 and leave 6 to 11 for a small engine milestone of their own.
