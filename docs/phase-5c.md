# Phase 5C · Combat motion

Start from [the mobile baseline](https://github.com/pres1017/zombieSimulator/commit/a939fe48eb3b61bb73da073fb5943d7b7dfd4019) and the [roadmap checkpoint](product-roadmap.md#5c--combat-animation-checkpoint). Record both revisions, seed, camera and playback speed for each comparison. Use 10 simulated seconds per second and repeat with the status card hidden.

| Film | Window | What should be visible |
| --- | --- | --- |
| 99 · Joan | 00:20–00:28 | Resistance, contact through turns and the release or steps behind separation |
| 97 · Dorothy | 00:16–00:24 | The victim and the attackers actually in reach |
| 98 · Laurie | 00:24–00:28 | Individual reactions to the fall |
| 92 · Bernie | 00:28–00:32 | A broken grip, a brace and a return to standing |

[Joan’s earlier reproduction notes](https://github.com/pres1017/zombieSimulator/blob/6f607a2207f3cc3bb1abf8116163e4bae4b54f31/docs/5c-joan-motion-baseline.md) cover the prior render. Verify the current baseline before comparing motion.

Keep simulation traces, outcomes and save compatibility intact. Record offline renders separately from Pixel 7a results for the crowded interior and outdoor struggle.

## First pass · 31 December 2026

Only the picture of a fight changed: `rust/sim-host/src/proto/clash.rs` (who stands where and does what, when) and the poses that `live.rs` picks for it. No pose, model or texture is new. The engine (`sim-core`) is untouched.

| Film | It was | It is |
| --- | --- | --- |
| Joan | Still until the first blow, and then a hold that ended before the fight did. She slid 1.5 m in 0.4 s while drawn as held | She braces from the start. Held, she pushes and gives in turns, and whoever has her goes along with her weight. Each recorded struggle is a heave. At the end she shoves, they reel, and she walks backwards out of reach |
| Dorothy | Everyone at the same 0.48 m, inside each other | They keep apart, further ones reach in between, those who crawl have room for their length. They leave the side open from which one looks, where there is another |
| Laurie | All four went to their knees 0.3 s after she fell | The one that felled her goes down first. The others lose their hold and follow one after another over about a second |
| Bernie | The attacker went on feeding on nothing. He was on his knees, then up, then in his chair | The blow knocks it off and away from him. He gets onto his arms, his knees and his feet, and stays up until the next tick |

Two things apply to every fight: nobody holds a wound that they do not have yet, and a hold lasts until the fight itself lets go.

**The release at the end was made up**, as it was before. It is gone since [the second pass](#every-grip-is-settled-in-its-fight).

### Films

`godot/proto/tools/film.sh DIR 21-joan-motion 22-dorothy-motion 23-laurie-motion 24-bernie-motion 28-bernie-rescue` makes the windows above with the card hidden: East Navarro, severe, seed 1, 1080×1920, 10 simulated seconds per second. The blow that frees Bernie comes at about 00:26.7, before his window, so film 28 shows 00:26–00:32.

The baseline films are of `331de2b` and `827ac5e` (28). Those commits differ from `403cf20` only in the film tool.

### Checked offline

- The blow-by-blow trace of this run, ticks 1 to 304, is the same line for line before and after.
- Working out a frame (`Live::frame`, 30 s ticks, five passes, no graphics) in the busiest fights of ticks 222 to 303. This is not the phone, and it leaves out drawing.

| | Before, median / 99% / slowest | After |
| --- | --- | --- |
| Indoors, tick 270, building 3937: 7 people, 13 undead | 0.32 / 0.46 / 6.1–6.4 ms | 0.33 / 0.46 / 6.1–6.2 ms |
| Outdoors, tick 296, at 15640, 21986: 15 people, 18 undead | 0.32 / 0.39 / 2.7 ms | 0.33 / 0.40 / 2.7 ms |

### Correction after Astra's first review

If the blow that frees somebody came in the round right after they went down, with nothing fed on in between, the picture had already forgotten who had hold of them. The attacker reeled, went back to feeding, and they got up beside it. Now whoever goes down stays held until the recorded blow. That ends the feeding for good and knocks the attacker aside, and they get up only once the last grip is broken. Those who only knelt beside it stop then, too.

Film `29-knife-rescue` shows one from the same run (tick 435, person 253, 00:19–00:33, not staged). The film before is of `1fc4212`, which differs from the reviewed `07d1b15` only in the film tool.

## Every grip is settled in its fight

Preston's decision after the hold and release audit: [option A and all four animation fixes](https://github.com/pres1017/zombieSimulator/pull/59#issuecomment-8267780401).

### The engine

A fight has four rounds, as before. Whoever is still held then goes on: they struggle, whoever is free helps them, the undead bite, and nothing else happens. That ends when every grip is broken or they are dead. So nobody is held when a fight is over, nobody walks away from a grip, and nobody takes aim in the next fight with one unsettled. A pistol against the body of the one that holds them is still possible. Nothing new is saved.

**The limit:** at most twelve such rounds (`encounter.held_rounds`). In the last of them they can still struggle and be helped. Whoever is held after that is overpowered: felled and killed, or crushed by a brute, and it is on record like any other death. Nobody is let go of without a word.

### What it does to the outbreak

East Navarro, up to tick 304 (about a day), the same seeds before and after:

| | Seeds | Dead | Undead | Killed in fights | Held when it was over | Came to the limit |
| --- | --- | --- | --- | --- | --- | --- |
| Contained | 8 | 312 → 336 | 95 → 147 | 140 → 237 | 192 → 0 | 1 of 883 fights |
| Hard-won | 8 | 955 → 950 | 557 → 608 | 577 → 763 | 673 → 0 | 6 of 2,236 |
| Severe | 40 | 5,358 → 6,255 (**+17%**) | 3,361 → 4,614 (+37%) | 3,350 → 5,202 (**+55%**) | 3,458 → 0 | 22 of 12,472 (21 people died in that round) |
| Catastrophic | 8 | 3,089 → 3,623 (+17%) | 2,630 → 3,236 (+23%) | 2,451 → 3,300 (+35%) | 1,616 → 0 | 13 of 5,044 |

- Severe: more dead in 27 of 40 seeds, fewer in 12. On average 22 more in each, give or take 12 (standard error).
- Severe up to tick 720 (two and a half days, 8 seeds): 4,131 → 4,118 dead. Single seeds differ by far more than that.
- **Whoever cannot struggle and has no help dies of a grip.** That is small children, and those who cannot move. Of those killed in severe seeds 1 to 8 by tick 304, 205 of 917 never struggled; it was 141 of 627.
- Nothing was tuned to make up for it. That is for Preston to decide.

#### A trial: less harm in those rounds

Preston accepted the higher toll for severe runs and asked for one modest reduction as an experiment. `encounter.held_hurt=0.5` halves what each further wound adds in the rounds after the fourth, and nothing else. **It is not the default** (1: as before). [What exactly changes, and every seed](phase-5c/held-hurt.md).

East Navarro, severe, the same seeds, now → trial. ± is the standard error of the mean difference per seed.

| | To tick 304, 40 seeds | Per seed | To tick 720, 8 seeds | Per seed |
| --- | --- | --- | --- | --- |
| Dead | 6,255 → 5,467 (-13%) | -20 ± 13 | 4,118 → 4,571 (+11%) | +57 ± 132 |
| Killed in fights | 5,202 → 4,364 (-16%) | -21 ± 12 | 3,636 → 3,943 (+8%) | +38 ± 123 |
| Undead | 4,614 → 3,828 (-17%) | -20 ± 11 | 3,034 → 3,503 (+15%) | +59 ± 111 |
| Rescued by others, and lived through that fight | 997 → 882 | -3 ± 3 | 972 → 860 | -14 ± 56 |
| **Fights that came to the limit** | 22 → 51 | +0.7 ± 0.2 | 20 → 34 | +1.8 ± 1.1 |
| Killed in the last round | 21 → 51 | +0.8 ± 0.2 | 20 → 34 | +1.8 ± 1.1 |
| Of those held after the fourth round, died in that fight | 67.4% → 63.3% | | 65.7% → 63.4% | |

- On the first day fewer die in 27 of 40 seeds and more in 12. By tick 720 it is more in 5 of 8. Single seeds go either way by hundreds, so eight of them show no lasting effect.
- What it does to a grip itself is small: about 4 in 100 more get out of it alive on the first day. It does not lead to more rescues.
- More than twice as many fights last until the limit, where whoever is held is overpowered whatever the dice say.
- **Recommendation: keep the full harm.**

### The picture

| It was | It is |
| --- | --- |
| Somebody still held in the last round shoved, and backed away | Only a struggle, help or a blow that is on record breaks a grip. Whoever is hurt and has got loose for good steps back then |
| A whole room waited for one of the undead that was still in another fight, and took aim meanwhile | The others begin. That one joins when it is done and has come over. Who has to do with it waits for it, nobody else. Nobody takes aim before their own fight |
| One of the undead at 0.8 m went back to 2.5 m to be shot at | It is shot where it is |
| In brief, most attempts to get loose were left out | All are there. So is the first shot of whoever fires, as there are undead that turn to it |

The rounds after the fourth take two thirds of the time of the others. Where one of the undead comes late, what it did in vain before it was there is left out. In 534's scene the aim before the first shot takes 1.5 s of film instead of 9.1 s.

[The same moments blow by blow](phase-5c/traces.md). Films `74-grips-269-shooter`, `75-grips-270-joan` and `76-grips-221-dorothy` go on from the same saves, before and after.

**Two gaps closed after Astra's review.** The record of a fight left out what came to nothing once it had 160 blows, attempts to get loose among them: now each of those is kept, and the first shot of whoever fires. And a first shot that missed one of the undead that was still in another fight was not seen: now it is, once that one is there, as if it had hit. Only whoever fired waits for it. In the 40 severe seeds the traces are the same line for line but for 96 more failed struggles, and so is every number of the table above.

Working out a frame offline (not the phone, nothing drawn, 900 frames of a 30 s tick, three runs each) costs about the same: in Joan's house 0.33–0.56 ms on average before and 0.30–0.32 ms after, slowest 10.0–10.4 and 6.8–8.3 ms; by Dorothy 0.26–0.28 and 0.26–0.46 ms, slowest 1.5–2.2 and 1.5–2.3 ms.

**A crowd is heavy, before and after.** In the new run of seed 1 there are 36 people and 70 undead in one fight in building 3744 at tick 304; until now the largest of that day had 15 and 18. From the same moment a frame takes 15–28 ms offline with the old picture and with the new one (slowest 60–116 ms, and as much apart from one run to the next). So it is not this change that makes it slow, but it has to be looked at on the phone.

### The two cues on film

Both are of real runs, East Navarro, severe, 10 simulated seconds per second, the card hidden. The times are those of the MP4. In both it is the marked person.

| Film | Run | What to look for |
| --- | --- | --- |
| `77-crowd-struggle` | Seed 1, tick 304, building 3744, person 7160 (light blue), 36 people and 70 undead in the fight | 00:04.2 caught. **00:05.5 struggles in vain**, 00:06.0 bitten. 00:07.1 struggles in vain again, and somebody else pulls the attacker off |
| `78-late-first-miss` | Seed 22, tick 405, building 1192, person 4496 | The small one of the undead at the lower left comes from a fight outside and is there at 00:04.2. **00:04.4 the first shot misses it**: a flash, and nothing happens to it. 00:05.3 the second hits it |

Before the last correction neither struggle in 77 and not the first flash in 78 would have been seen. That was checked with a copy of the app that writes down what it plays and what was left out before. The camera is as close as in the other films and only turned by quarters.

### How the undead come at somebody indoors

Preston saw the undead in film 78 veer to the edges of the room and then close in all at once. Nothing in the engine does that: it was the picture, and it had five causes.

| Cause | Now |
| --- | --- |
| **Where each stood was chosen by what the camera sees.** Around somebody with a gun there were twelve sides at up to five distances, and the one with the clearest view won, also if it was at a right angle to their way. The nth to come was also turned by the nth angle | Straight on the way that it comes. Where others stand already it goes beside them or behind them, whichever is the shorter. What the camera sees only decides between places less than 0.1 m apart in length of way |
| They waited there for the next round, and then all lunged within a few tenths of a second | They come on slowly until it is their turn, and the turns are spread over the round |
| In a house each first went to somebody picked at random (in the church often at the other end of it), or to a door, and turned round when the fight began | It goes for whom the engine has it go for, or to where that person is about to help somebody, and is there when the fight begins |
| One that came in at the door just as it began had its whole way through the house put into 0.05 s | It is late, at a walk, as one from another fight is. Nobody waits for it but whoever has to do with it. What it did in vain before it was there is left out |
| Whoever keeps one off with a gun stepped back at the first lunge, and the others ran past where they still stood | They step back after the last lunge of the round |

Engine, saves, damage, framing and the record of each fight are untouched. Only `clash.rs`, `indoors.rs`, `walls.rs` and a few lines of `live.rs` changed.

![The ways of the six late ones in film 78](phase-5c/approach-78.png)

Measured with `sim-host/examples/approach.rs`, which writes down every step, on the same runs:

| | Before | After |
| --- | --- | --- |
| All fights in buildings of 8 ticks (seeds 1, 3 and 22): the fastest half second of each on the way to its first contact with whom it is after, half of them / 90% | 22.5 / 35.0 m/s | 4.1 / 13.2 m/s |
| The same: metres gone beyond the straight line, on average | 17.5 | 8.3 |
| Film 77, tenths of a second at over 10 m/s, all 70 undead | 424 | 57 |
| Film 77 and 78, pairs of undead less than 0.3 m apart, each tenth of a second | 595 and 172 | 569 and 91 |
| A frame of film 77 worked out offline (not the phone): average / 99%, several runs | 11.0–12.4 / 21–34 ms | 8.1–8.4 / 16–31 ms |
| The same for film 78 | 0.18 / 0.22 ms | 0.19 / 0.23 ms |

87 of the undead reached whom they were after in the first two rows before, and 73 do now: those that are late and did nothing that counted are not there in time.

In a test run of another county single steps at over 24 m/s went from 153 to none in 703 pursuits.

| Film | What to look for (time in the MP4; for the clips before this, take off 8 s) |
| --- | --- |
| `78-late-first-miss` | 00:11.3–00:13.3 the six come in at the lower right. Before: along the crates to both sides, then all at once. After: around the crate to him. First shot, a miss: 00:12.4 before, 00:12.5 after. The second hits: 00:13.3, 00:13.5 |
| `77-crowd-struggle` | 00:04–00:05 they cross the church (before: in a dash). Caught 00:12.2, 00:12.0; struggles in vain 00:13.5, **00:13.0**; bitten 00:14.0, 00:13.5; again in vain 00:15.2 in both |
| `79-clear-approach` | Seed 1, tick 180, building 2426, person 7197, nothing between: two come for her across some 11 m, before in a dash from 00:05.6 on, after at a walk from the start |

**Still so:** in the densest crowd they still overlap at times, most of all outside of the fight itself. In film 78 the eight lunges of a round are spread over 0.5 s and not 0.4: each has its turn, but it is still a press. People who go to help somebody still run far in large rooms.

### What comes after a miss

Astra's review of the above: in film 78 the pack still bunched up and sprang apart, one went around the shooter in a few pictures, in film 79 two walked as one, and somebody with a gun no longer stepped back from a single attacker. All of it was the picture again.

| Cause | Now |
| --- | --- |
| Whoever was kept off got a newly chosen place 1.9 m or more away, on any side with room, and was there in 0.32 s whatever the distance. Undead 60 in film 78 went through the shooter to the other side of him | It lunges along its own line and is shoved back along it: 0.7 m farther than arm's length from a gun held across, 0.35 m from bare hands, at 2 m/s of the fight's own time. If others stand there, beside or a little behind them on the same side |
| All lunged within half a second, and then all waited | They are spread over 0.7 of the round, and press on slowly in between |
| In film 78 three stood before the shooter for 5.5 s, because his first shot is at one that is still in another fight | Their lunges, which are on record for that round, are spread over that time |
| Two whose ways come together walked in one another (films 77 and 79) | In the open building they make room for each other by up to 0.7 m, at 0.8 m/s, whoever is behind the most; where there is no room beside, that one stays behind. Only where they are seen changes, not when they get anywhere, and the camera has no part in it |
| The count of lunges, by which somebody with a gun waits for the last one before they step back, left out a single one | Every lunge counts. They do not step back to within 1.25 m of another of the undead |

![Film 78 and 79, before and after](phase-5c/recovery-78-79.png)

The same runs, before (`fc0bdbd`) and after, at 30 pictures a second:

| | Before | After |
| --- | --- | --- |
| A test county, some 380 misses in houses and in the open: the fastest step in the 0.6 s after each, half of them / 95% / all | 3.8 / 9.9 / 17.3 m/s | 2.8 / 4.3 / 4.5 m/s |
| The same: how far around whom they are after that took them, 95% / all | 84° / 179° | 25° / 49° |
| The same: pairs of undead less than 0.3 m apart, in houses / in the open | 1.9% / 0.29% | 0.8% / 0.28% |
| Film 78: dashes at over 6 m/s | 46 | 7, all on the way from one fight to the next |
| Film 79: the two at the partition, nearest | 0.10 m | 0.55 m |

Shots in film 78 come within 0.2 s of where they were. `sim-core` is untouched. `approach.rs` now also takes a fight in the open (`pN`) and every picture (`--fine`).

Film `30-shoved-off-outdoors` (seed 1, tick 206, person 1590) is a fight in the open, as the two share all but the making of room.

**Still so:** in film 77 some cross the church from one person to the next at up to 10 m/s, as the record has them go for somebody else each round. Those who crawl still overlap at times in the open.

### Still to do on the Pixel 7a

**Pending: no device was available.** Two builds of the `zomsim-look` APK: 0.3.348 (`403cf20`, before) and the one of this branch's head (after). In each a new run: East Navarro, severe, seed 1.

Android does not take an older build over a newer one. So measure 0.3.348 first. If a newer one is installed already it has to be removed for that, **and its saved runs go with it**.

| | Before | After |
| --- | --- | --- |
| Indoors | Stop while the clock says Day 1, 18:21 to 18:24. Find Joan Metcalf: her house opens | Stop at Day 1, 21:01 to 21:04. Find Ana Mejia: the church (building 3744) opens |
| Outdoors | Stop at Day 1, 20:31 to 20:34, no building open | Stop at Day 1, 19:06 to 19:09, no building open |

Then Menu, Developer, Measure drawing. The report is on the clipboard afterwards, and the run is back where it was. Needed of it, under `fights`: `most_in_one`, `played.frame_ms.p95` and `.max`, and `worst`. Its `played` is every other one of ten ticks.

Measure drawing goes to the busiest fight of each tick by itself, wherever that is. The same steps, tried out on a computer, lead to these (people and undead together):

| | Before | After |
| --- | --- | --- |
| Indoors, each tick | 20, 10, 17 in Joan's house (270 to 272); then 3, 15, 9, 12, 11, 2, 3 elsewhere | 69, 97, 106, 119, 130, 133, 134, 135, 135, 135, all in building 3744 (302 to 311) |
| Outdoors, each tick | 33, 27, 17, 6, 6, 5, 5, 4, 3, 3 (296 to 305; whether those after 298 are in closed buildings was not looked up) | 40, 13, 26, 26, 2, 2, 33, 3, 2, 2 (279 to 288; 283 and 286 to 288 are in closed buildings) |

- **Indoors it is not the same load**: a slower frame there is a finding about crowds, not about this change. Only outdoors are the largest fights of a like size (33 and 40).
- `worst` names the tick of each slow frame, so it can be looked up above how many were there.

### Known limits

- Joan and the person held beside her have similar hair and clothing and stand close together. The marker is still the surest way to tell them apart.
- Bernie is partly hidden by somebody in front of him, before and after.
- Feet do not step when somebody who is held shifts their weight. That needs new poses.
