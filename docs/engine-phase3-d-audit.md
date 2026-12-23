# Phase D audit: 100 days in the small county

22 December 2026. Small county, 10,000 people, seed 1, in three severities. Navarro for its first days.

**The small county runs a stable 100 days. It doesn't leak memory or slow down, and it survives being killed.** Full Navarro's memory was still climbing on day 12, at 715 MiB. The stories hold together well enough to follow one family for weeks and explain every turn.

The audit found 14 behavior defects, including your three. All are fixed or much reduced, and 13 of the 14 have a test that guards them. Three larger gaps are still open.

**Phase E can start from here technically.** Before it does, I'd settle one thing: after an outbreak is contained, nobody goes back to living. More on that below.

## One evening, three outbreaks

This is the same county with the same people on day 11 at 21:00. Only the strain differs. The lights are lit windows.

![Night map of the county in the contained outbreak, towns and farms brightly lit](engine-phase3/audit/c_contained.jpg)

*Contained. 8,814 alive, no undead. The all-clear came on day 8.*

![Night map of the county in the prolonged outbreak, Ashford dim](engine-phase3/audit/c_prolonged.jpg)

*Prolonged. 4,386 alive, about 2,250 undead.*

![Night map of the county in the catastrophic outbreak, almost completely dark](engine-phase3/audit/c_catastrophic.jpg)

*Catastrophic. 704 alive, about 5,850 undead.*

## Population and recovery

![Line charts of living, dead, undead and departed people over 100 days in three outbreaks](engine-phase3/audit/pop.png)

- **Contained:** 30 dead, 27 of them bitten people who turned. About 1,160 leave on day 1, and the state calls it over on day 8.
- **Prolonged:** half the county is gone by day 10. At day 100, 38 people are left in six groups, some of them in the county's food depot. The old engine left 8.
- **Catastrophic:** the last survivor dies on day 25. The county runs on empty after that.

Outcomes are all or nothing. The mild strain dies out in under four days. The other two empty the county. No small-county run is badly hurt and then recovers. Navarro may turn out to be one: by day 12 it had 3,488 dead, 48,149 living and only two of them infected.

## Memory, storage and speed

![Line charts of process memory and history size over 100 days](engine-phase3/audit/mem.png)

*Memory is practically flat from about day 25 on. History grows fastest while things are happening.*

| Small county, 100 days            | Contained    | Prolonged    | Catastrophic |
|-----------------------------------|--------------|--------------|--------------|
| Engine memory at day 100          | 93 MiB       | 61 MiB       | 69 MiB       |
| Time per tick, day 5              | 18 ms        | 27 ms        | 28 ms        |
| Time per tick, day 50             | 18 ms        | 15 ms        | 11 ms        |
| Time per tick, day 99             | 17 ms        | 13 ms        | not measured |
| One save                          | 4.7 MB       | 3.8 MB       | 3.1 MB       |
| Making a save (average)           | 0.25 s       | 0.22 s       | 0.22 s       |
| Opening a save                    | 0.1 to 0.2 s | 0.1 to 0.2 s | 0.1 s        |
| History, all 100 days             | 12.5 MB      | 41 MB        | 49 MB        |
| All 402 saves, if none is deleted | 408 MB       | 346 MB       | 293 MB       |

Speed was measured on its own, with everything else on the machine paused. It follows how many people are alive and what is happening to them, not how old the run is. Recording history costs about 2%.

Looking things up at day 100 takes 0.1 to 9 ms for one person and 50 to 175 ms for a whole town. Playback takes under 1 ms per tick and 2 to 18 ms for a jump anywhere. The slowest view is the population curve for the whole run, at 0.2 to 2 seconds, so an app should keep that one ready.

### Full Navarro (57,000 people)

With the same strain as the prolonged run it had reached day 12 when I wrote this. A tick takes 340 ms on its own on day 1, about 15 times the small county's. History grows by about 6 MB a day.

**Memory is the concern.** It was 527 MiB on day 6 and 715 MiB on day 12, and a save grew from 12 to 28 MB. The contained small county climbed the same way until day 23 and then stopped, so I expect Navarro to level off too, but I haven't seen it. I also haven't traced what is growing.

## Following a household: the Kisers

I picked four households by a fixed rule before the outbreaks. The Kisers live on a farm 9 km east of Ashford: Archie, 47, Lauren, 39, Ella, 13, Aaliyah, 9, and Mark, 2.

**Contained.** They stay on the farm and all live.

**Catastrophic.** Lauren decides to leave at 06:05 on day 1. All five are over the county line ten minutes later.

**Prolonged.** They sit it out for eleven days. On day 10 at 23:35 Lauren opens the door to a stranger, Emily Smith.

1.  The next evening one of the undead gets in. It used to be Tracy Thomas. Within half an hour it has bitten Mark, Aaliyah and Lauren.
2.  They run to a neighbor, who takes them in. Mark turns at 20:05, and Emily is the one who puts him down.

![Viewer caption: Mark Kiser dies in the living room and gets back up; Emily Smith puts him down](engine-phase3/audit/d_mark.jpg)

*Day 11, 20:05, in the neighbor’s farmhouse.*

3.  Aaliyah turns five minutes later, and nobody stops her. She drives the family out of the house.
4.  Lauren hides her own bite. She turns at dawn, and Emily puts her down too.

![Viewer caption: Lauren Kiser dies in the living room and gets back up; Emily Smith puts her down](engine-phase3/audit/d_lauren.jpg)

*Day 12, 06:10.*

5.  Archie takes Ella toward the hospital. They are separated on day 13, and he is bitten that evening. Her record still says “last seen day 13, 14:25”. She never learns what happened to him.
6.  Ella lives another week on her own and with strangers. On day 20 Amy Arnold leaves her behind because she is too slow. She is bitten within the hour, hides it, and kills four of the undead before she turns. Amy feels guilty about her from then on.

![Viewer caption: Ella Kiser is bitten by what had been Jacquelin Winslow in the living room](engine-phase3/audit/d_end.jpg)

*Day 20, 11:00, Pruitt.*

All of this comes from the recorded history, including who knew what and when.

### A nurse who got out

Andrew Moen, 54, leaves Ashford's hospital on day 1 of the prolonged outbreak and is stopped at the sealed county line. Douglas Trimble takes him in at a house nearby. He becomes close to Dexter Waltz over “long talks”. The soldiers leave the line on day 22. On day 35, with under a week of food left, twelve of them cross it together. His four housemates in Ashford are dead by then, and he has no way of knowing. In the catastrophic outbreak he is bitten and has turned by late morning on day 1.

## Defects fixed

These are all from seed 1. I haven't repeated the finished engine on other seeds, so treat single numbers with care. The figures compare the prolonged outbreak before and after, over the full 100 days, unless noted. The two runs unfold differently, so read them as sizes, not exact measures.

| Your three                                                                                        | Before | After |
|---------------------------------------------------------------------------------------------------|--------|-------|
| **Relatives never told of a death.** Times the news reached a relative who wasn’t there           | 506    | 1,091 |
| **Swinging between clinics.** Most switches by one person in a day                                | 79     | 9     |
| Returned four or more times in a day to a clinic they’d given up on                               | 91     | 13    |
| **Reunited families in separate groups.** Relatives under one roof but in different groups, day 1 | 1,969  | 0     |
| The same, day 10                                                                                  | 1,100  | 16    |

| Found on the way                                                        | Before     | After     |
|-------------------------------------------------------------------------|------------|-----------|
| A family let in one at a time, the rest left outside                    | 744        | 127       |
| The same, with a child under 16 leading them                            | 130        | 10        |
| Set out five or more times running for a door the undead kept them from | 78         | 4         |
| At home, but first heard of the outbreak by phone from a housemate                       | 2,982      | 177       |
| Families who left the county without waking or telling someone          | 220 of 466 | 97 of 511 |
| On foot for 24 hours or more without a break                            | 59         | 15        |

The rest. The last one is the fix without a test of its own.

- People led each other in circles until they died of thirst.
- Deputies paced between roadblocks and never stood at one.
- A whole family was stuck because one of them couldn't walk.
- People left behind stood in the street for days.
- A whole shelter waited on one stranger's food run.
- Runners set out with full packs and had no room for food.
- People with a safe place and food left it for the country again and again.

## Saving, resuming and history

- I resumed the catastrophic run from its day 5 save, killed it without warning twice, and let it run on to day 100. I did the same to the prolonged run from day 30 with one kill. Both ended in exactly the same state as the runs that were never interrupted.
- All saves and all history parts of the finished runs pass the full integrity check.
- Test suites on the final engine: the Rust suite passes, and so do all 286 Python-side tests for the port.

## Still open

### 1. Recovery isn't lived

*Fixed since, in [Phase 3D.1](engine-phase3-d1-recovery.md).*

After the all-clear on day 8 of the contained outbreak, 8,812 people are safe. On day 100 nobody has gone back to work or school. They stay in, send out scouts, look for shelter, and 2,165 are hungry. The Kisers haven't left the farm in 100 days. The all-clear sends people home and brings the Guard, relief and restocked shops, but nothing in the engine gives anyone their ordinary days back. So the calm ending has no story.

### 2. Outcomes are all or nothing

*Since found: at strain virulence -1 the small county loses about 1,120 people and recovers ([Phase 3D.1](engine-phase3-d1-recovery.md)).*

In the small county the strain decides everything. A county that nearly falls and comes back would be the best story of all. Navarro looks closer to that, which suggests size matters as much as the strain.

### 3. Food runners under siege

In a town full of undead, 15% of food runs still duck into shelter twelve times or more (17% before). I tried making runners wait longer each time. More of them were bitten or killed, so I took it out.

### Smaller things

- In the prolonged outbreak, 251 people still chose the same country place three or more times (280 before). In the contained one it fell from 808 to 51.
- 97 families still left the county without telling someone at home. Most are unrelated housemates.
- Families exist only within a household. Nobody has a brother across town.
- When a family crosses the county line, the log names a new leader for each one who leaves, down to the 13-year-old. The stories should skip those lines.

## Before Phase E

1.  **Needs your decision:** whether to build the return to normal life first. I recommend it. It touches daily routines, work and school, and it is easier to change now than under an app.
2.  **Can happen during E:** tuning severity for a middle outcome, and the food runners.
3.  **First thing to measure in E:** Navarro on a real phone. 340 ms per tick and 715 MiB and rising were measured on a server, and no phone has been tested. Its memory should be brought down before anyone relies on it on Android. The small county looks comfortable.

## After the review

The review of the pull request found that a family's answer at a door reached too far: a relative who happened to walk past on an errand of their own was taken in, or turned away, with the rest. Now only people on the same trip count: those being led, those out of the same car, and those close behind on the way to the same door.

That changes every run, so I ran the three outbreaks to day 100 again. The picture is the same, but three gains are smaller: more families are still split at a door, more people return to a clinic that couldn't help them, and long walks without a break fell only from 59 to 42. The maps, charts, speeds and stories above are from the runs before this change. The figures below are for the prolonged outbreak unless noted, with the old engine's in brackets.

| | Before the review | After |
|---|---|---|
| Alive at day 100, contained / prolonged / catastrophic | 8,812 / 38 / 0 | 8,764 / 14 / 0 |
| Most switches between clinics by one person in a day (79 on the old engine) | 9 | 10 |
| Returned four or more times in a day to a clinic they'd given up on (91) | 13 | 30 |
| Relatives under one roof but in different groups, day 1 (1,969) | 0 | 4 |
| The same, day 10 (1,100) | 16 | 8 |
| Rest of the family left outside at a door (744) | 127 | 171 |
| The same, with a child under 16 leading them (130) | 10 | 9 |
| Set out five or more times running for a door the undead kept them from (78) | 4 | 0 |
| At home, but first heard of the outbreak by phone from a housemate (2,982) | 177 | 177 |
| Families who left the county without waking or telling someone (220 of 466) | 97 of 511 | 89 of 495 |
| On foot for 24 hours or more without a break (59) | 15 | 42 |

## Repeating the measurements

In `rust/`, `cargo run --release -p sim-core --example audit -- RUN_FOLDER` reads a finished run and prints how many relatives never heard of a death, who is in which group under one roof, and who walked for days. `zsim run --daily FILE` writes population, memory and sizes once a day. The regression tests are in `rust/sim-core/tests/coherence.rs`.
