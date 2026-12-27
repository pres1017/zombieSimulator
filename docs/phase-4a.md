# Phase 4A: people and families

First of the three parts of Phase 4 ([plan](https://claude.ai/artifact/LQCUPaKDjWQEPod3KNbXTj), approved by Preston on 27 December 2026). 4B is watching, 4C is beginnings and endings.

**Follow anybody and the app tells you what they have been through, why, who they belong to, and what they do not know.** It reads all of it from the run's own record. Where the record has no reason, none is given.

![One girl's story](phase-4a/1-one-girl.jpg)

## What there is

**A sheet that grows** (`town_card.gd`), Preston's layout A. Small, it has who somebody is, how things stand and the faces of their household. Pulled up, it has their story. Pulled up all the way, or by "Side by side", it is the page of lines. On a wide screen it stands at the side and is always open.

- **The story** (`rust/sim-host/src/story.rs`), newest first: where they lived and worked, how word reached them, who decided to leave and for what, partings, wounds, deaths, news, reunions, and quiet days. What they do not know yet stands in blue ("She does not know", "She hears of it five hours later").
- **An infection nobody has noticed is not told**, to them or to the player. Once it shows, the sheet says so, and "Where it came from" leads back from person to person.
- **After a death** the sheet stays and offers whom to go on with: what they became, or somebody of theirs. The camera goes with the body, also when it gets up.

**Lines side by side** (`lines_page.gd`), Preston's favorite of the mockups, for more than families:

- a household
- the people somebody went through it with, who are no family of theirs
- any people at all, up to eight
- a crowd of undead: who each of them was, and when they came together
- the way of an infection, back to the first and on to those it reached

**Finding somebody** (`{"do":"discover"}`). "Find someone" offers people by what has happened to them: families in more than one place, the last of a family, those found again, strangers who stay together, families still whole, those who left. "A random household" does what it says.

![Any people, a crowd, one of the undead](phase-4a/4-anyone-side-by-side.jpg)

![On a wide screen](phase-4a/5-desktop.jpg)

![After a death](phase-4a/6-after-a-death.jpg)

## Twelve people nobody picked

Six were drawn in Little Tallis (Severe, seed 1) and followed twice: on an ordinary day without an outbreak, and until day 6 of the outbreak. Six more were drawn in East Navarro (Severe, seed 1).

| Little Tallis | An ordinary day | Day 6 of the outbreak |
|---|---|---|
| John Oster, 53 | At the glass works from 07:15 to 15:00. His partner works too, two children are at school | His family of five moves to the school on day 3. 96 undead reach them on the way. **None of them lives** |
| John Johnson, 12 | At school until 15:15, home at 15:40 | His father is bitten on day 2 and shuts himself away in a bathroom. The boy and his mother go on with five others. **He does not know that his father is dead** |
| Barbara Clayton, 17 | At school from 07:50 to 15:15, as are her four brothers and sisters | **All six at home and alive** |
| Gloria Donald, 40 | At home. She has no work | At home alone for four days |
| Arturo Marcos, 60 | At home with his partner | **Both across the county line** on the first morning |
| Timmothy King, 67 | Alone on his farm | At the church in Kemper, where the broadcast said to go |

| East Navarro | Day 6 of the outbreak |
|---|---|
| David Wagner, 6 | With his whole family, and with the Summers family |
| Abigail McDonnell, 42 | With her whole family, and with the Copelands |
| Amaya Knox, 63 | Alone. At the church in Providence since day 1 |
| Cole Atkins, 24 | Apart from his mother and brother since day 2 |
| Richard Billings, 22 | Out of the county with all of his family |
| Jean Hirsch, 52 | Lost her father on day 3, still with her partner and daughter |

![One family, two days](phase-4a/2-one-family-two-days.jpg)

**Stories found through "Find someone"** (East Navarro, Hard-won, seed 2):

- **Rosa Padron, 12, the last of six.** On day 5 her mother Yvonne is bitten and leaves her behind, too slow. A stranger takes her in. Yvonne phones at 21:30 to say that her sister Lorena is dead. By 00:45 the rest are dead too, one bitten by another, and she knows of two of the five. Film 72 follows her through it.
- **Randa Oreilly, 40, and her son Terry** lose each other on the road on day 3 and find each other at home 13 hours later.

![It can end well](phase-4a/3-it-can-end-well.jpg)

**A fever, a death and bites at home, across a save.** Estelle Keeley is ten (East Navarro, Hard-won, seed 2, day 1). At 13:20 she sits with her mother Tammy, who was bitten that morning and burns with fever. Tammy dies at 15:15, gets up, and bites Jason, the father, and Melissa, 16, who hides it. At 16:10 Estelle sits with her father. He dies at 16:35 and scratches her ten minutes later. Of the five, only Peggy is alive that night, and she knows of her father's death alone, from Estelle's call. Film 73 follows Estelle; just before Tammy gets up the run is saved, closed and opened again. Played straight through and with a save in the middle of the fever, the state, all 17,592 lines of the log and the stories are the same: [log and stories](phase-4a/keeleys.txt).

![Who sat with them](phase-4a/7-who-sat-with-them.jpg)

**The two acceptance scenarios.** The Dawsons' story exists only in the engine of 3E: with today's rules all five leave the county on the first morning. The Padrons stand in for them. **Pedro, Luis and Mary are not in the repository, its PRs or any run looked at**, so that scenario has not been checked.

## What changed in the simulation

Two repairs, apart from the presentation, each in its own part of commit 5417e74. `ENGINE_REV` is 8. A run begun with an older app goes on with today's rules.

- **An errand is not tried again at once with the undead at the door.** People turned back in the first minutes and set out again half an hour later, up to 21 times a day. Now they wait for them to move off, longer each time. In two test weeks (Little Tallis, Hard-won, seeds 1 and 2) one person did so twelve times a day or more on 95 occasions before, and on one now.
- **A group names a new leader when it learns of the death**, not before. It knows once one of them saw it, in the same building or within 80 m outdoors as for any other news, or was told. Engine 7 had 100 m here; that is all that differs in 8, and the table below, made with 7, was not made again.

Severity stays within what differs from seed to seed. Dead by day 7, medians:

| | Seeds | Engine 6 | Engine 7 |
|---|---|---|---|
| Little Tallis, Hard-won | 8 | 2,816 | 3,032 |
| Little Tallis, Severe | 8 | 3,435 | 3,514 |
| East Navarro, Hard-won | 4 | 859 | 1,226 |
| East Navarro, Severe | 4 | 1,293 | 1,600 |

All four are higher. Eight and four seeds cannot tell a small rise from chance, and nothing was tuned to undo it.

**In the playback only:** somebody who pulls one of the undead off another from far away now goes there first. One had done it from 47 m.

## What it costs

Asked on a desktop, mean and longest, in milliseconds. Asking happens beside the run and changes nothing in it.

| | Navarro, 57,000 people, day 7 | Little Tallis, day 30, longest |
|---|---|---|
| A story | 36, 248 | 81 to 279 for all three |
| A family's lines | 33, 191 | |
| Company | 36, 337 | |
| The way of an infection | 1, 18 | |
| A crowd | 48, 159 | |
| Whom to follow | 35 to 160 | |

The longest story in Navarro took 1,980 ms before more of the unpacked history was kept in memory. That memory is now up to 90 MB in Navarro, 45 before. The phone has been measured since, but for how long answers take ([4B](phase-4b.md#what-it-costs)). While a run plays, the sheet waits at least six times as long as the last answer took before it asks again.

## How it is tested

- `tests/story.rs`: every sentence about up to 200 people against the run's log. Nothing that is not in the record, nothing ahead of its moment, nothing twice, no wound told that nobody knows of. Asking leaves the run's digest as it was.
- `tests/living.rs`, `tests/social.rs`: the two repairs, in scenes built by hand.
- `tests/story.rs` also holds a card of an earlier moment against the card of a save made then, for people, undead and buildings.
- `godot/tools/check.sh`: 32 checks of the new sheet beside the old ones. A watched run and an unwatched one have the same digest. Three runs, each killed at another moment and opened again, end at the digest of one never stopped.
- `cargo run --release --example story DIR ID [TICK]` tells any story of a kept run as text.

## After Astra's first review

- **A death keeps its cause.** Somebody killed by the undead who had been bitten and got up later was told as dead of the bite once they were up. Now it stays "Killed by the undead. She gets back up at 01:15, of the bite at 00:40".
- **The page of lines keeps to the right person** when it is opened from one of the undead, who have a number of their own.
- **Nothing ahead of time, nothing unnoticed**, in finding by name and in the details of the undead and of buildings too.
- **A group knows of its leader's death** by the same 80 m as all other news, no longer by 100.
- **Found on the way:** a story now tells who sat with somebody through a fever. The record had it and nothing told it.

Each has a test that fails with the old way put back.

## After her second

- **Details say it as the story does.** Somebody who was killed and gets up half an hour later died once: the later line is only "gets back up".
- **A scratch and a later bite are two things**, each with its hour and its giver, also when the giver is not on the page. An infection is put down to the last wound of its step, because no wound is noted after the one that took. (The log marks some who turned with `scratch` though the bite after the scratch did it. The app does not go by that mark.)
- **Details opened in the middle of a step** are of the moment seen: fate, what happened, who is inside, whom the undead have killed. What only the running simulation has, such as what somebody does or how their body is, waits until the step has been seen if something happened to them in it.
- **Found on the way:** "Has killed" on the undead's details counted whom they got hold of. It counts whom they killed.

![Details and wounds](phase-4a/8-details-and-wounds.jpg)

The same people in the log and in the app: [wounds.txt](phase-4a/wounds.txt). In all of Navarro on day 7 such a card takes 21 ms for a person and 28 for a building in the mean, 12 and 2 otherwise, and up to a second for a town, half of that before. No rule of the simulation changed.

## After her third

- **Where an infection came from, also for those who were killed outright.** The page said "not known to carry an infection" of people who had got up again. The record does know: whoever is killed with a bite and no wound before has it from that bite, and the line of the death names the one who gave it. So the page now goes back through them, and counts them among those the giver reached. In Little Tallis (Severe, seed 1, day 6) that is 932 of the 2,311 who were killed and got up, in East Navarro (Hard-won, seed 2) 315 of 818. The story says it too: "He gets back up, of the bite he died of, from what had been Lian Chen".
- **Where the record of an older run does not say with what somebody was killed**, the page says that how it reached them is not in the record, and still shows whom they gave it to.
- **A crowd tells bites from scratches**, on the side of the one who gave it and of the one who got it.
- **Who is together** is said of the living alone. What a relative became is with nobody and parts nobody: two survivors in one place are "Two of three alive, together".
- **Found on the way:** the story of somebody who got up told whom they bit then, but not whom they killed. It tells both.

![Where it came from](phase-4a/9-where-it-came-from.jpg)

The same people in the log and in the app: [origins.txt](phase-4a/origins.txt). No rule of the simulation changed.

## Limits

- **Reasons are those the engine noted.** Where a choice was near even, the reason can look thin ("Staying looked the better choice").
- **Times are five-minute steps.** Things that share a step are told in a likely order.
- "Leaves her behind: too slow" is told as the record has it. What the one who left thought of it is not in the record.
- **After recovery**, ordinary comings and goings are not drawn on the page of lines, only before anybody knows that something is wrong.
- Films 05 to 71 are tied to moments of engine 6 or older, and need new moments if they are made again. Film 41 and the others from kept runs do too.
- Dragging the sheet has not been tried on a real phone. The app's checks cover opening and growing, not the feel of it.
