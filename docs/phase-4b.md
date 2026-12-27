# Phase 4B: watching

Second of the three parts of Phase 4 ([plan](https://claude.ai/artifact/LQCUPaKDjWQEPod3KNbXTj)). [4A](phase-4a.md) told people's stories to whoever asked. **4B is for whoever only watches: a camera that finds the moments, marks and alerts, and a way back through what has been.** It also brings what Preston wished for after 4A, better portraits and groups that say who is who.

## What there is

**A camera that goes its own way** (`director.gd`), by the eye at the top. It begins with whoever is on the sheet, or with a story it finds.

- It keeps to one household and those they went through it with, and goes from one of them to another when something happens to somebody else. Close by it moves over; far off the picture goes dark for half a second.
- It takes the pace itself: slow in danger, hours at a time through a night in which nothing happens. Danger that stays as it is holds the slow pace for half a minute and the camera for a minute and a half. What only sums up what has been seen does not begin that anew, nor does looking at somebody else for a moment.
- A line says who they are and what has just happened, with what they do not know in blue.
- **One touch gives the camera back**, always, with the sheet of whoever was in the picture.
- **It never goes somewhere because of what is about to happen.** It asks the record only for what has been shown (`{"do":"watch"}`), and tests hold it to that.

**Marks** (`watching.gd`). The ribbon on a sheet marks a person, a house or a town. Marked ones are at the top of "Find someone".

- **"Tell me"** chooses what is told at once: a death, a bite or a fever, somebody who gets back up, those who lose or find each other, a marked place broken into, and, off at first, news of a death, undead close by and moves. The clock can stop for it.
- **"Since you last looked"** says what has become of them and of the county since. At the two fastest paces, once six hours have gone by, a line offers it.
- Marks are kept beside the run in `watching.json`, never in it.

**Step by step** (`past.gd`). From a story or the news one goes from one event to the one before or after. The camera goes there and the faces of those who were there stand over it as they were then. **The town around them is as it is now, and the screen says so**: a full replay of the past is not part of Phase 4.

![Marks, what has happened since, what to be told, finding](phase-4b/3-marks-and-alerts.jpg)

![Since you last looked, and going through what has been](phase-4b/4-since-and-stepping.jpg)

**Portraits** (`proto/face.rs`), after Preston's picture: a lit head made coarse, 18 cells across, so that one can tell features without being sure of them. The undead are rotted and have no red eyes, as in the town. **The four special kinds have portraits of their own, and look like them in the town too.**

![The special undead](phase-4b/2-the-special-undead.jpg)

**Who is who** (`story/circle.rs`). "Everyone" puts the people around somebody under Family, In the same home, From work or school, and Met since it began, each with what they are to them. A crowd of undead is told by what its members had in common: families, one place of work, the house they got up in. Whoever got up has a line that shows them before and after and says what that means.

![One of the undead, a crowd, and the people of a nurse](phase-4b/1-who-they-are.jpg)

**The camera goes in one of four ways** (Settings, in the menu). Preston chose the first as the usual one and wished for the others beside it. The same family and the same ten minutes, from the same moment:

| | What it does | Gets to | Cuts | Lines |
|---|---|---|---|---|
| **Slow for new danger, then faster** | A line that only sums up does not slow the clock again | Day 2, 22:55 | 19 | 31 |
| Slow for all that is told | Every line about danger slows it | Day 2, 16:55 | 17 | 29 |
| Fewer words | The same, with only who it is, bites, deaths and people finding each other | Day 2, 16:45 | 16 | 16 |
| Calmer, fewer cuts | Stays at least twice as long, leaves smaller events to the sheet | Day 2, 16:30 | 8 | 16 |

![The menu and its settings](phase-4b/5-settings.jpg)

## Eight people nobody picked

Drawn by number in Little Tallis (Severe, seed 3), read on an ordinary day without an outbreak and until day 6 of one.

| | An ordinary day | Day 6 of the outbreak |
|---|---|---|
| Matthew Frame, 42 | Takes Kay and Ricardo to school and fetches them | Two days at home. Then all six are killed within a quarter of an hour. **None lives** |
| Linda Perry, 55 | At home, her partner goes to work | Goes from house to school to house with the Redmonds. **All three at home are alive**; she does not know that both Redmond women are dead |
| Dolores Allen, 15 | At school until 15:15 | **All five at home, 15 km out, four days behind the door** |
| Alexis Mojica, 67 | At home | All four alive. She turns a stranger away on day 3 |
| Mary Shattuck, 25, nurse | At work from 15:00 to 23:00 | Three days inside the hospital, where the undead reach her seven times. **She walks home at 22:40 on day 3 to a family that is whole** |
| Jeremy Mayfield, 71 | Takes Linwood to school and fetches him | On day 4 more than a hundred undead come to the house. **None of the four lives** |
| Craig Hunter, 2 | With the Husseys while his mother works | **Over the county line with her at 05:35** |
| John True, 46 | At the depot from 07:05 to 15:00 | Runs from the church without his family. Mary phones: Kyle is dead. He is still apart from her and Jamie |

**What reading them found:** on an ordinary day somebody who left for work was told as "Teressa goes on without her", as if they had lost each other. That is gone, with a test over 1,400 people.

## In the picture

Three faults left over from Phase 3 ([the list](phase-3-retrospective.md)), all of them in the playback and none in the engine:

| A stretch of 30 ticks with many fights | Before | Now |
|---|---|---|
| Strokes shown out of reach of whom they hit | 27 of 115 | 1 |
| Shots by somebody drawn far from where they stood | 8 of 42 | 1, and 4 by somebody who has just run there to help |
| The door or window that breaks | A guess | The one that gave |

Somebody in several fights of the same five minutes set out for the next while still in the last, and the undead who fought inside a house stayed at its wall. In 7 strokes the two still do not get to each other in time; the wound is shown and the stroke is not. `examples/reach.rs` counts all this for any stretch of a run.

**The engine's log has one new entry**: where the way in was that gave (`ENGINE_REV` 9). Nothing plays out differently: the same run on engines 8 and 9 (East Navarro, Severe, seed 3, 420 ticks) has the same 23,994 lines but for that.

## What it costs

**On the Pixel 7a, before 4B** (version 0.3.192, all of Navarro, Severe, by "Measure drawing", 27 December 2026): 60 frames a second at every closeness, single frames of 100 to 148 ms, at most 959 MiB, about 350 ms a tick, 4.6 s to open and 0.6 s to save.

**"Measure drawing" now also measures** the camera on its own way, the same with a cut every second and a half, a whole story over the running town, all the news since the beginning, and how long answers take. **The phone's figures for these are still to come.**

On a desktop, in milliseconds, median and longest of five, Little Tallis after eight days while the picture is drawn by the processor:

| A story | Everyone | Family | Since the beginning | Whom to follow |
|---|---|---|---|---|
| 130, 192 | 130, 202 | 212, 282 | 218, 248 | 138, 150 |

## How it is tested

- `tests/story.rs`: the camera hears of everything that happens to a household, once, by name, and never early. "Everyone" has each person once and under the right heading. Every one of a crowd stands under one heading that holds for them. What is new since a moment is the same asked at once or bit by bit. Asking any of it changes nothing.
- `--check=watch` and `--check=keep` in the app: a touch gives the camera back; marks and alerts are there after the app is closed; nothing is told twice. **A run that was watched, marked, closed and opened ends at the digest of one left alone.**
- **After Astra's first review**, each with a check of its own: what is said of somebody waits until they are in the picture; that somebody gets up again is told once, when it is seen, however long after their death; "Since you last looked" moves to what was shown and not to now; the tap that takes the camera back touches nothing; the same number in another run has another portrait. The four ways of the camera each do what the settings say, and the choice is kept.
- **After Astra's second review**, likewise, each failing without its fix: one of the undead that was put down is no danger, neither as a body in an open house nor from the moment it is seen to fall, and one that is up beside it is; going through what has been, nobody stands in one thing as they were in another, also when the answer is late, comes out of turn or not at all; what happens in the tick one last looked at is new, and a place has been looked at as of what its card says. The last two through closing and opening the run.
- **After Astra's third review**, likewise: when the camera begins with somebody else, or goes on to another story, what it hears of them does not count as seen of whoever it was with before, and a touch before the first picture opens the new one; a household drawn by lot is drawn from those who are alive and there in the picture, not in the tick that is still on its way.
- `tests/interiors.rs`: what is broken is where it gave. `tests/fights.rs`: all twenty, with the changed playback.

## Open

- **The phone**: the new stages of "Measure drawing", and how the gestures feel.
- When the camera follows somebody behind a large flat roof, the roof can fill half of the picture.
- Those who stand in the past are shown at the place, not on the floor or in the room they were in.
- A bite that is only found out hours later is told in the story at the hour it happened. If one looked in between, "Since you last looked" does not bring it up; the alert for bites and the story do.
