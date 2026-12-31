# Phase 5A: a survival horror look on one neighborhood

30 December 2026, for Preston to judge. **Nothing here is spread over the rest of the game, and 5B does not begin before his verdict.** The look before it is one setting away (menu, Settings, "Look"), at the same place and moment, so both can be compared on the phone. The engine is untouched (version 17, the same runs, the same saves).

![One street from an ordinary evening to weeks later, before and after](phase-5a/one-street.jpg)

*Staged scenes, as they have been in the app since Phase 3F. The same place, moments and camera. [The same street, held](phase-5a/the-street-held.jpg).*

## What was built

| Part | What is new |
|---|---|
| **The world** | A real lens instead of a drawing board: near things are larger, far ones go into haze. Sodium lamps, cold light from the pharmacy and the grocery, the red of the fire station. Stained walls, patched roofs, cracked roads. Wet ground after the engine's storms and a little dew at night. |
| **People** | Low-poly people of true proportions (MakeHuman, CC0) in place of the small figures: eight bodies, their own clothes and skin, about 1,050 triangles each. The undead have the same bodies: gray, torn, bloody, and each special kind its own color. |
| **Portraits** | 48 heads of the same people, each modeled alive, undead, and undead with the mouth wide open, painted anew for each resident by sex, age, skin, hair and shirt, and for how they are: well, hurt, ill, dead, undead, and the four special kinds. [All of them](phase-5a/portraits.png). |
| **WATCH, PEOPLE, MAP, LOG** | An aging county emergency system: green panels in worn metal, ivory pixel letters, keys that go down. Everything the app could do is still there. [Views](phase-5a/views.jpg). |
| **The file of a person** | Who they are, how their body is, what they do now, their people, what happened, **what they know**, and in blue **what only you know**. |
| **The map** | From county distance the land is the sheet on the wall of a county office. |
| **Upright and lying** | Upright, everything is at the lower edge, under a thumb; the world has at least three quarters of Watch. Lying, the keys go to the left edge. Turning the phone keeps the selection, the camera and the run. A key hides everything but the subtitles. [Lying](phase-5a/landscape.jpg). |
| **Sound** | Wind, crickets, birds at dawn, the hum of power, tubes in stores, dripping; steps, blows, shots, breaking doors, wrecks, cars, the undead. Every event sound comes from an event of the run, where it happened: quieter with distance and height, muffled farther off, from its side. Crickets stop when one of the undead is within 42 m. Two short pieces of music, at least 3.5 minutes apart, and only for what is already in the picture. |

## After Preston's first look (29 December, evening)

"Looks good!", with three wishes for the portraits of the undead, all in: their eyes are dull and off-white, without a pupil; their mouths are open because the jaw hangs, with teeth and tongue behind it, where a dark oval was painted before; and no two hold their heads alike: over to a shoulder, sunk, thrown back, looking another way.

## After his second look (30 December, night)

- **Brutes** were an undead face in purple and a body a third larger. Now nobody could say who they were: sixteen heads of their own (`art/wrecks.py`), swollen to one side, the scalp open to the bone, the cheek torn to the teeth, the jaw askew, one eye out of its socket, gone or grown over. In the street a hump, arms like trunks, no hair, split skin.
- **Hair of the undead** was as they had combed it. It is torn out in patches, on end, and hangs in matted strands, with dirt and dried blood in it; in the street too.
- **Fights** are hard to come upon. Films 92 and 97 to 99 were four of real runs (made anew after his third look, below).

![Brutes, and the hair of the others](phase-5a/brutes.png)

**Replaying somebody's last moments in the app** is possible: a run opened at a save without keeping what follows (`SimHost.open`, `trial`) plays the same scene again, and one goes back to the present. What is missing: the app keeps its last three saves only (18 hours of the run), a way there from a person's file, and the way back. Proposed for later in Phase 5, after the verdict.

## After his third look (30 December, morning): fights, and who rises

"This look is much stronger", and "the models look great". But fights were rough, indoors above all: one of the undead swings its arms, and somebody noticeably far away just dies. He sent two clips of Project Zomboid for what a fight should be like: they walk in with their arms out, crowd in close, take hold, and the victim goes under them.

**What was wrong.** Measured over all fights of a run (`sim-host/examples/contact.rs`), some blows indoors landed from 5 to 17 m: one of the undead was still stuck in a doorway while the fight went on without it. And everybody had few poses: arms that swing, somebody who falls.

**What is seen now** (`proto/clash.rs`, `walls.rs`, `live.rs`, `art/figures.py`: 32 new poses)

- They come through doors one after another, and a fight waits for them. Whoever they come for steps out from between tables and corners to where there is room.
- In the open they come up to whomever they are after and stop at arm's length, where some walked past and turned back.
- They press in with their arms out, seize, pull and tear; the person wards them off, twists free, buckles, falls back.
- Whoever goes down has up to ten of them kneeling around, feeding; legs kick from under the pile. Blood is on the ground there, not in the air.
- Between two bouts of one struggle the undead keep pressing and clawing, where they stood about before.
- The look of Phase 4 plays the same fights with the figures it has.

**The rule of who dies (engine 18), as he asked for it**

- A scratch or a laceration gives nobody anything (it was one time in four since 24 December). It is still a setting, under "Customize infection"; a run saved before goes on with its own.
- None of the ordinary undead kills somebody who is on their feet. Pain puts them out, and then they are fed on: from then on they carry it. Whoever is dragged off in time lives, infected. A brute alone kills outright.
- With scratches at nothing and all else as it was, only half as many rose. So it is teeth eight times in ten when they get hold of somebody, where it was six.

East Navarro, severe, 8 outbreaks of 5 days each, on average (one outbreak differs from the next by far more than most of these rows do):

| | Dead | Risen | Bitten | Killed, and stayed dead | Knocked out, and lived |
|---|---|---|---|---|---|
| Engine 17 | 1,079 | 828 | 676 | 19 | – |
| Scratches nothing, teeth 60% | 573 | 421 | 571 | 3 | 6 |
| Scratches nothing, teeth 70% | 582 | 436 | 583 | 2 | 8 |
| **Scratches nothing, teeth 80% (engine 18)** | **1,215** | **945** | **1,213** | **4** | **18** |
| Scratches 25%, teeth 60% | 1,354 | 1,059 | 1,287 | 6 | 14 |

Films: 92 and 99 indoors, 97 and 98 in the street.

**The other severities under this rule**, 8 outbreaks each, on average:

| | Dead | Undead | Bitten |
|---|---|---|---|
| Little Tallis, Severe, day 5: engine 17 | 2,536 | 1,647 | 1,596 |
| Little Tallis, Severe, day 5: engine 18 | 2,499 | 1,491 | 2,497 |
| Little Tallis, Hard-won, day 14: engine 17 | 3,799 | 1,462 | 2,262 |
| Little Tallis, Hard-won, day 14: engine 18 | 4,096 | 1,953 | 4,069 |
| East Navarro, Hard-won, day 14: engine 17 | 2,068 | 1,311 | 1,243 |
| East Navarro, Hard-won, day 14: engine 18 | 2,460 | 1,665 | 2,437 |

Severe stays what it was in Little Tallis. **Hard-won is harder, and still a comeback in 15 of 16 outbreaks** played to day 36 ([table](outbreak-severity.md#after-engine-18)). In one the county is lost: people who carry it get out to other counties, the state is strained by day 7, and so the Guard never comes. That can happen by the rules since Phase 3; more people who are bitten and live makes it likelier. Nothing was tuned.

## His verdict (30 December, midday)

**"I'm satisfied with the Phase 5A artistic direction."** What fights still lack is for the combat checkpoint of 5C in the [roadmap](product-roadmap.md); no more is done to them here. What was left to verify, and what came of it:

| | |
|---|---|
| **The same crowd on the phone in both looks** | "Measure both looks" (menu, Developer). It saves, opens this moment in Phase 5, 4, 4 and 5, measures the largest crowd in the street from two distances, standing still and playing the same ticks, and puts the player back where they were, also when that is an older save than the newest one ([issue 52](https://github.com/pres1017/zombieSimulator/issues/52)). The run is not changed; checked in `check.gd`. |
| **Sound behind a page that covers the picture** | Nothing is in sight behind the keys, the log, Find, a file or "Unfolding now", upright and lying, so nothing there is heard as if it were. Checked in both looks. |
| **A drive, beside its lines** | Below. |

**A person who drives is now seen in their car.** Whoever was in one house before a step and in another after it had only their mark going along the road, with no car under it. Looking through the new film of a drive showed it. Whoever is followed is now in the car that takes them there, from door to door, and the camera keeps it in the middle at any pace (at a minute a second it was near the edge). A test follows seven drives of an outbreak frame by frame (`proto.rs`).

**Film 96 against its lines** (Harmony Clark, 90, Little Tallis, severe, seed 3; an outbreak of engine 18, where Jane's is another):

| Clock | In the picture | The line under it |
|---|---|---|
| 09:45 to 09:49 | She is bitten outside the care home | – |
| 09:50 | A car at the farm, about to leave | Harmony is bitten by what had been Francis Batson |
| 09:51 to 09:55 | She drives back through Ashford | Harmony leaves Trinity Gardens Care Home for a farm 2 km south of Ashford |
| 09:55 | She is in the hospital | the same |
| 09:56 | She is in the hospital | Harmony comes to a farm 2 km south of Ashford |

So the lines are up to one step of five minutes late, as in Jane's film; and her way to the farm is not seen, because the camera stays with the fight until it is over. Both are the same question to Watch, which the roadmap has in 5D.

## After Astra's first review

| What she found | What it was, and what is done |
|---|---|
| In film 90 the street disappears behind gray shapes | **It was in the app too**, on a phone held upright and zoomed out a little from the street: the farther the camera, the more surely it stood outside the ring of sky, whose wall or lid then lay before the town. The ring now goes with the distance of the eye, and from above the clouds there is none. Looked at from 1 to 30 pixels to the meter, upright and lying, level and tilted; checked at 45 places in `check.gd`. The pictures of this page were taken closer by and did not show it. |
| Crickets and music gave away what is not in the picture | They now go by who is in the picture with no panel over them, upright and lying, whichever panel is open (her second review found that a full page did not count). Steps and moans from just beside it can still be heard, as from behind one's back. The undead inside an open building had been silent; they are heard now. |
| News somebody has been told stood under "what only you know" | It is in their history only. What they do not know yet stays there. |
| Settings, the other look: one is over the county again | One is where one was: the place, the closeness, the turn and tilt, and whoever was followed. |
| The digest of a watched run did not have the new look on | It has, with buildings opened, bodies drawn and all of it listened to; the run is the same. |
| No film of somebody without a family | Film 96 (as it was then, engine 17): Jane, on her own, leaves a church, crosses the town, looks for shelter in two houses and drives to a school. The manifests of the films say which line stood under the picture, and when. |

**The Pixel 7a** has answered since, see What it costs.

## Treatments that were tried

- **Pixels:** [fine, medium, coarse](phase-5a/pixels.jpg), in the settings. Medium is set: the textures look old and a person still reads as one. Coarse is nearest to 2001, but in the street people lose their arms and faces.
- **People:** the old small figures in the new light, then the present bodies. The first pictures of the street showed white shirts brighter than the paint on the road; cloth now stays below it.
- **Dark:** nights were first as dark as the references. On a phone people were lost in them, so there is some moonlight on whoever moves.

## Compromises, and why

| What | Why |
|---|---|
| No dramatic fixed cameras | The county can be looked at from everywhere, and the automatic camera must find people anywhere. It leans lower and has a longer lens close by. Fixed shots for staged moments can be tried in 5F. |
| Fog is thin by day | Thick fog at the height of the camera hides the very streets that are watched. |
| Children under five have the head of an older child | The free source has no good head for them. 5C. |
| Voices of the undead are the weakest sounds | They are made from oscillators. **Recorded or generated voices, screams and gunshots would do the most for the sound**; the format is in [credits](credits.md). |
| The street is empty by day | It is so in the engine: once the broadcasts begin, people stay in. Ordinary life is seen in the first hours or in the staged street. |
| The interface does not fall apart yet | Only the pulse in the file changes with the person. How far it may go is a question for 5D. |

## Correctness

- Watching and **listening** change nothing: a run that is watched and listened to in every frame ends with the same digest as one alone (`proto.rs`).
- Killed in the middle of play and saving and opened again, a run is as if it had never been stopped (`godot/tools/check.sh`).
- Switching the look saves the run, opens it again and goes on at the same tick.
- What is heard also has something to see: events are in the subtitles and the log, and the settings have sound off.

## What it costs

At 1080 × 2400, drawn by a desktop's processor. Its times say nothing about a phone; work, memory and draw calls carry over.

| Little Tallis, tick 300 | Before | Now |
|---|---:|---:|
| Pixels of the world drawn, street and crowd | 362 × 802 | 272 × 602 |
| Draw calls: crossroads, close, crowd, whole town | 39, 30, 25, 49 | 28, 27, 57, 48 |
| Triangles, same places | 107k, 99k, 73k, 71k | 85k, 81k, 142k, 71k |
| The app's own work a frame | 1.1 to 1.3 ms | 1.1 to 1.3 ms |
| Memory; of it for pictures | 619; 129 MiB | 651; 135 MiB |

**On the Pixel 7a** ("Measure drawing", app 0.3.309, East Navarro, severe, 30 December): 60 frames a second on average in all 18 views and in the buildings, 95 of 100 frames within 18.1 ms everywhere, the slowest single one of the session 147 ms. Fights: 95 of 100 within 17.5 ms. Memory 857 MiB at tick 3,948 and 918 at tick 6,278, at most 962; thermal state 1 of 6. The report did not say which look was on; from now on it does (`phase`). It was not measured in the look of Phase 4 at the same place; "Measure both looks" does that.

## Films

Rendered offline at true timing, with the app's own sound (`godot/proto/tools/film.sh DIR 90-one-street` and 91, 93, 94, 95, 96). They show movement, not speed.

## Open

- **A line under the picture can come a step late.** Since Phase 4 nothing is told before the step of five minutes in which it happened has been seen to its end. On foot that is hardly noticed. Whoever takes a car is there within that step: In film 96 as it was with engine 17, Jane is already in the school when it says that she leaves for it (64 s), and "is at a house" is said of her on the road (50 s). To be told of a departure when it is seen, the camera has to be allowed the events of the step that is being shown. That is a change to Watch, and in the roadmap for 5D. Film 96 of today shows the same ([table](#his-verdict-30-december-midday)).
- Some shops face their neighbor's wall instead of the street (`land.rs`); it shows more at the new camera. 5B or [issue 45](https://github.com/pres1017/zombieSimulator/issues/45).
- There is no reduced-gore setting yet, neither before nor now. All blood is drawn in three places (marks on the ground, stains on people, portraits), so one switch can leave it out. 5C.
- Only the parts that this neighborhood shows were painted: farms, churches, schools and the hospital use the same new surfaces but got no attention of their own. 5B.
