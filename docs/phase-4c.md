# Phase 4C: beginnings and endings

Third of the three parts of Phase 4 ([plan](https://claude.ai/artifact/LQCUPaKDjWQEPod3KNbXTj)), after [4A](phase-4a.md) (people and families) and [4B](phase-4b.md) (watching). **4C is about how a run comes to be and what is left of it: a page on which an outbreak is made, five ways for it to begin, an ordinary day before it, and a closing report with the county played back.**

## What there is

**A page to make a run on** (`setup_page.gd`, `init/rules.rs`): where, how bad, how it begins, and whether there is an ordinary day first.

- Under "Change the outbreak" are the chances of a bite and a scratch, how hard the undead are to put down, and the share of each special kind, with one switch for all of them. **Every slider has a number beside it that can be typed.** What is left over is the ordinary undead. More than 100% or less than nothing is refused and said, by the page and by the engine.
- A named outbreak sets every number on the page. Whoever moves one has "Custom, from Severe", with a way back. What no slider shows is said in words: how many carry it at first, how fast the undead are, when the Guard comes.
- **Every run gets a new seed.** It is under "Advanced options" for whoever wants the same run again, and in "About this simulation" to be copied.

![The first screen, the page, and the numbers behind an outbreak](phase-4c/1-setup.jpg)

**Five beginnings and a riddle** (`tick/origin.rs`), chosen by Preston, apart from how bad it is: the severity is the threat, the beginning its opportunity.

| | |
|---|---|
| Emergency room | An ambulance brings in a man with a bite. Others went home with theirs |
| Behind closed doors | People in several homes carry a bite and tell nobody |
| One work shift | People who work side by side, and then go home |
| Over the county line | They come on foot from one side, group after group |
| Patient Zero | One person, however bad the outbreak is |
| **Surprise me** | One of the five. Neither the page, the first lines nor the camera give it away; the closing report tells |

**An ordinary day** from six in the morning. "Skip to the outbreak" lets the hours go by as fast as they can; they are played like all others, only without waiting.

**It is over** when the state calls it contained, when the last of the undead is gone, or when nobody is left. The player can go on, and can close the book at any time.

**The closing report** (`sim-host/src/story/report.rs`): the county, those one followed, what will be remembered, town by town, households, children who lost every grown-up of theirs and who took them in, how it went, and how it spread, from the first cases along the longest way it went. Every line is counted from the run's record.

![The report of a county that came through](phase-4c/4-report.jpg)

**The county played back** (`story/playback.rs`, `playback.gd`), from the first hour to the last. Each square is a darker red the longer the undead have been in it. It is counted tick by tick from where each of them was. In a riddle it is locked until the book is closed, for it would show where it began.

![A catastrophic run played back](phase-4c/3-played-back.jpg)

**The same crossing.** Before a run one looks at a crossroads of the county that evening, when nobody knows. The report lies over the same crossroads in the same light, as the outbreak left it. The first is a picture; the second is the town itself. *(Preston chose it from three directions, 2026-12-28.)*

![Before; after a contained outbreak; after a catastrophic one](phase-4c/2-the-same-crossing.jpg)

**In the engine** (`ENGINE_REV` 12): the beginnings, the day before, children with nobody left who are taken in for good (`tick/foster.rs`), the radio station that is not left before anybody knows, nobody who goes a third time to a door they were driven off from twice, and guilt that waits for word of the death, as grief does: whoever shut somebody out or left them behind and never hears what became of them goes on as they were. A bite on the road out of the county carries it as often as the run says a bite does.

## Does each beginning do something else?

800 runs: five beginnings, four severities, two counties, 20 seeds each, seven days (`examples/beginnings.rs`, workflow `beginnings`). **Median dead after seven days, East Navarro / Little Tallis**, of 8,900 and 10,000 people:

| | Contained | Hard-won | Severe | Catastrophic |
|---|---|---|---|---|
| Emergency room | 42 / 51 | 1,535 / 2,853 | 1,774 / 3,298 | 3,611 / 5,716 |
| Behind closed doors | 24 / 38 | 1,123 / 2,858 | 1,032 / 3,355 | 3,256 / 5,831 |
| One work shift | 126 / 64 | 1,617 / 3,121 | 1,749 / 3,291 | 2,566 / 5,426 |
| Over the county line | 10 / 28 | 76 / 113 | 120 / 192 | 1,121 / 3,578 |
| Patient Zero | 3 / 3 | 4 / 6 | 4 / 8 | 59 / 1,338 |

| | Second infection after | Alert after | Undead all gone by day 7, of 20 |
|---|---|---|---|
| Emergency room | 20 minutes | 9 to 11 hours | 0 or 1 |
| Behind closed doors | about an hour | 11 to 14 hours | 0 or 1 |
| One work shift | about an hour | 10 to 12 hours | 0, and 2 in Little Tallis when contained |
| Over the county line | 9 to 46 hours | 2 to 3½ days | 3 when contained, 0 to 2 otherwise |
| Patient Zero | 11 to 13 hours | 1 to 3½ days, and in many runs none | 10 when contained, 5 to 7, 2 when catastrophic |

- **No ending is forced.** Patient Zero can kill 6,422 of 10,000 or nobody else; a contained outbreak behind closed doors once killed 1,336.
- **Hard-won and Severe are alike in the first week on purpose**: they differ in the help that comes from day 10.
- **The hospital still works** after seven days in 18 to 20 of 20 contained runs, in 5 to 20 of the hard-won and severe, and in 0 to 3 of the catastrophic (7 to 18 when it comes over the line or from one person).
- **All of Navarro** (57,200 people) begins with 16 cases when Severe or Catastrophic. Eight left between 127 and 17,505 dead after a week; 16 leave 12,289 to 20,406, and 32 no more than that (12 seeds each).

The table was made just before two small changes (the door one is driven off from, and more first cases in all of Navarro); neither touches how an outbreak begins in these two counties. Guilt that waits for word came later still. Those who feel guilty went from 739 to 37 in ten runs: the others had not heard.

**Is the disaster milder for it?** At most a little. 25 severe outbreaks in Little Tallis (behind closed doors, five days, seeds 1 to 25), before and after: the median of the dead goes from 2,746 to 2,781, the mean from 2,590 to 2,465. Fewer died in 14, more in 9, as many in 2. Two fifths of the difference in the mean is one outbreak, seed 3 (2,771 dead before, 1,506 after); without it the mean is 3 percent lower. A small effect in that direction would make sense, since fewer people wait for others. No number was changed for it.

What happened in that one: everything is the same for 41 hours, but for who feels guilty. On day 2 at 07:20 Constantine Collins turns Daniel Hernandez away from his door. Three hours later Daniel Hernandez turns in another house in Ashford, and nobody tells Constantine. Before, he felt guilty at that very moment, and so was readier to give something up for others; at 13:15, on the road, he waited for Emma, his partner, who could not keep up. Now he knows nothing of it, and goes on without her. In the same five minutes other fights in the county fall out differently (they draw from the same dice), and one who died in Ashford lives. From there on it is another outbreak: he and both daughters are alive on day 6, and before, he was dead on day 4.

## Eight people nobody picked

Every thousandth from number 900, East Navarro, Hard-won, behind closed doors, seed 11, from an ordinary morning to the evening of day 7 (1,549 dead).

| | The ordinary day | What came of them |
|---|---|---|
| Brantley Nixon, 29 | At the factory until 15:00 | Alone at a farm since day 2, but for one hour out. **Alive** |
| Jeff Gentry, 52 | At home with Kathleen and two sons | The family changes houses six times in two days, always with more of them close by. At the last one he freezes. **His son William lives and does not know** |
| Barbara Purcell, 18 | At school in Mildred, then fetches her sister and brother | **All five are turned back at the county line, and die in the street in Kerens that night** |
| Karl Vargas, 9 | At school until 15:15 | **All four alive**, at their farm all week |
| Joshua Holder, 23 | At the store until 14:00 | Goes to work on day 1 as the alert comes, and has been in another store since. **Apart from his parents and brother, who live** |
| Aaron Snyder, 58, orderly | At work until 17:00 | He hears it at 20:55 and all five stay in. On day 2 two of the undead come in: Richard dies, then Sarah and Aaron by what had been Richard. **Maureen and Adam ran, and do not know** |
| Rosa Harris, 27 | At work at the church until 18:30 | **All seven alive**, at home for six days |
| Susan Aparicio, 47 | Takes Maria to school and fetches her | **All six alive**, in the church the broadcast named. Skylar goes out for food |

**What reading strangers found in 4C**, all of it changed: somebody "stayed in" before there was a reason to; the last of a family was "with the whole family"; a person went four times for a call for help to a door the undead held; a small child was taken for a lurker.

## How it is tested

- `tests/rules.rs`: a named outbreak as it comes adds nothing; a changed one is Custom; what is set by hand no strain moves; impossible numbers are refused.
- `tests/living.rs`: guilt never comes to whoever is not told, comes two days later if that is when word does, and at once to whoever is there; the same when the run is put away in between, and when it is written down as it goes.
- `tests/needs.rs`: with bites that carry nothing nobody catches it on the road out, with bites that always do the whole car does.
- `tests/origin.rs`: **the same seed and choices are the same run to the byte, another seed is another run, and one that was put away in between goes on by the same numbers.** An ordinary day has nobody infected until the evening. A riddle does not say which it is.
- `tests/report.rs`: **a run that goes on, one that recovered and one with nobody left each have a report that agrees with the record**; a report of an earlier moment knows nothing of later; in a riddle nothing tells before the end. The first patient counts from the moment he is brought in; of a shift only those went home who did; the worst six hours, the most undead and whoever put down the last of them stand at the tick by which it had happened. Twelve who leave together and turn on the road are in the hours they died in, on the map as it is played back, and in the chain from the one who carried it out; each story says when they turned, and nobody is called a first case whose beginning is not in the record. A town that opened, shut and opened again is told as it was last. The playback has the undead and the dead where the record has them, step by step, and no square is lighter than the time they were there.
- `--check=ends` in the app, on GitHub with every push too: the page, a new number for each new run, typed numbers, an ordinary day and its skip, the riddle, the report over the crossing, the playback, and the way back to where one was.
- The comparisons with the Python engine know what is Rust's own now.

## What it costs

The report of a run takes 0.3 to 0.4 s here for a contained one, 1.7 s for 14 days with 6,600 undead and 3.3 s for 55 days in which nobody survived. The playback takes 0.04, 0.4 and 1.9 s for the same. On this computer the app holds 780 MiB with the report open and 820 with the playback, against 550 to 790 in the views before them (Little Tallis, played from day 3 to day 10 as it was measured). **Neither has been measured on the phone**: "Measure drawing" has them now, both how long they take and how they draw. The three pictures of crossings add 1.2 MB to the app.

## Open

- **The phone**: how long report and playback take there, and how the page feels under a thumb.
- **One sitting to end the phase**: he follows a family not chosen in advance, with the totals hidden.
- For later, as he said: a fuller replay of the past. For Phase 6: a care home, several beginnings at once, a place chosen on the map.
