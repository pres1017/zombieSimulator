# Phase 3D.1: ordinary life after an outbreak

23 December 2026. Small county, 10,000 people, seed 1, unless noted.

**In the contained outbreak people now go home, to work and to school, over about two weeks.** By day 21, 76% of those due at work are there and 75% of those due at school. A county with no outbreak at all manages 81% and 78%. Hunger falls from 1,112 people to none. The prolonged and catastrophic outbreaks never recover.

## How it works

The code is in `rust/sim-core/src/tick/recovery.rs`. It decides who is ready. What they then do is the ordinary week that already existed (`routine.rs`).

**A community** is a town with the country nearest to it. Every morning those in charge look at three things: hardly any undead in the open, nobody bitten since yesterday, shops supplied. After two such days in a row once the state has called the all-clear, or eight without it, people are told it is safe. A bite or the undead coming back shuts the town again within the hour.

**A person** hears of that by radio, by phone or from the people they are with. They then go through three steps:

| Step | How they live |
|---|---|
| Emergency | As before: hide, flee, scavenge, scout |
| Easing | Home if home is safe, shops instead of ruins, no more moving on |
| Ordinary | Their own week: work, school, nights at home |

Each quiet morning brings them closer, by about a third for someone the outbreak passed by. Fear, wounds, grief, being away from home, dead or missing family and earlier setbacks all slow it down. Children follow the grown-ups of their household.

**What stays:** deaths, wounds, grief, guilt, trust and what people know of the undead. Nobody goes home through a broken door. Someone whose home isn't safe takes up their week from the house they are staying at. Work and school wait until the place is clear, and a school until a quarter of its staff are back.

**Danger** near someone, or a bite, puts them and whoever of their household is there back to emergency at once. The days it takes to come back, longer each time, prevent flickering. So does hunger with nothing left to eat.

**In the history:** `place_opens`, `place_resumes`, `place_set_back`, `school_reopens`, `home_again`, `back_to_work`, `back_to_school`, `set_back`, `fetches_car`, `fetch_child`. Returns are told once per person, not every morning.

**Cost:** people are gone through once a day, towns and arrivals once an hour. Each tick only checks whether those who came back are in danger.

`recovery.ordinary_life: false` switches it off. The engine revision is 3. The state has seven new optional fields, and older saves still open.

## What else had to change

Bringing people back uncovered older faults that would have spoiled it:

- **Hunger never fell.** A meal only covered the day's growth. Hungry people with food in the house now eat up to one more.
- **Abandoned cars shut a lane for good.** Drivers held up behind an empty car now push it onto the shoulder.
- **Cars were all over the county.** Households walk to theirs, with a can of fuel if it is dry.
- **224 children stayed where the outbreak had left them.** Someone of the household goes for them.
- **Bereaved parents drove to school every afternoon** for a child they knew was dead. I found this by reading the Davalos family's history.

## Before and after

| Contained outbreak | Before | After |
|---|---|---|
| Dead by day 100 | 67 | 61 |
| Living in the county | 8,764 | 8,781 |
| At work, of those due, day 14 | 10 of 1,145 | 666 of 1,144 |
| At work, day 21 | 11 of 1,145 | 874 of 1,144 |
| At work, day 74 | 6 of 1,111 | 868 of 1,111 |
| At school, day 14 | 2 of 1,788 | 1,156 of 1,780 |
| At school, day 21 | 0 of 1,787 | 1,340 of 1,780 |
| At school, day 74 | 2 of 1,786 | 1,347 of 1,780 |
| Hungry, day 10 / 21 / 100 | 1,081 / 1,198 / 1,112 | 723 / 15 / 0 |
| Starving, day 100 | 157 | 0 |
| Thirsty, day 100 | 0 | 0 |
| At home at 20:00, day 8 / 21 / 100 | 5,872 / 7,540 / 7,579 | 5,976 / 8,169 / 8,363 |
| Away from home at 20:00, day 100 | 1,185 | 418 |
| Living ordinary days, day 10 / 12 / 14 / 21 / 100 | 0 | 3 / 3,691 / 7,461 / 8,742 / 8,777 |
| Scouting trips, day 25 / 99 | 34 / 32 | 0 / 0 |
| Nobody infected from day 8 | yes | yes |

Day 100 is a Sunday, so work and school are shown for weekdays. For scale, 500 to 900 people are out at 20:00 in a county with no outbreak.

The three smaller towns get the word on day 8 and Ashford, where most died, on day 9. Half of each town is back to its days by day 13 to 15.

### Other severities

| Day 100 | Before | After |
|---|---|---|
| Prolonged, alive | 14 | 1 |
| Catastrophic, alive | 0 | 0 |

No town opens in either. The prolonged run loses people faster than before: 575 alive on day 30 against 784. The recovery code never runs there. The difference comes from the changes to eating and to cars in the road, which shift every later chance event. Two more seeds, compared on day 11, went one each way (7,601 before and 6,682 after; 5,768 before and 6,243 after). I read that as chance, but three seeds don't prove it.

**A middle outcome exists.** With strain virulence -1, about 1,120 people die and the all-clear comes on day 18. Dalby Mill opens that morning, Kemper and Pruitt the next, Ashford on day 22. On the evening of day 24 two people are bitten in Ashford and the town shuts again. It reopens on day 27 and half its people are back to their days by day 32. By day 74, 763 of 1,008 are at work.

### Speed and memory

| Contained, same day, nothing else running | Before | After |
|---|---|---|
| Day 5 | 20 to 21 ms a tick | 19 to 22 ms |
| Day 12 | 21 to 23 ms | 21 to 32 ms |
| Day 20 | 20 ms | 18 to 21 ms |
| Day 60 | 16 to 17 ms | 17 ms |
| Day 98 | 14 to 17 ms | 14 to 16 ms |
| Navarro, first two days (both ran at once) | 253 ms | 256 ms |
| Peak memory, day 98 | 61 MiB | 64 MiB |
| One save, day 100 | 3.3 MB | 3.8 MB |
| History, 100 days | 10.7 MB | 16.7 MB |
| Log lines, 100 days | 153,882 | 122,377 |

Each range is two runs. One of the two on day 12 took 32 ms and the other 21. The small-county and Navarro speeds were measured before the last few small fixes to routines, which add no regular work. History grows because people move every day again.

### Determinism

- A run killed without warning on day 11 and again on day 14, in the middle of recovery, ends in the same state and the same history as one never interrupted.
- 418 Rust tests and 331 Python-side tests pass, and clippy is clean.
- New tests are in `tests/recovery.rs` (12) and `tests/traffic.rs` (1): gradual return, unsafe homes, children and cars brought home, grief carried along, the undead coming back, a town shutting, save and resume half way, and no recovery while an outbreak goes on.

## Two families

Both come from `zsim history k_cont person WHO`.

**The Cookes, Ashford.** Jacob, 46, Carly, 43, and five children. On day 2 Jacob is out looking for food when three-year-old Shirley, bitten that morning, turns in the house they are hiding in. George, 9, turns two hours later, then Judah, 7. Carly gets away with Alfred, 4, but he is bitten, and at 02:30 on day 3 she puts him down herself. She phones Jacob with each death. Kathryn, 10, has run to another house.

The town opens on day 9. Jacob is already back in their flat, alone. He goes for Kathryn on day 21, and on day 24 he drives her to school. Carly, grieving and with wounds that keep getting infected, stays in the house where Alfred died until day 50. Then she walks home, and the next morning someone treats her.

**The Klassens, Ashford.** David, 54, his daughter Michelle, 31, and her children Brenda, 5, and Jamie. They turn back at the middle school's door, and Jamie is bitten on day 3 in the house they found instead. Twice they turn back at the hospital's door too, until a farm north of town lets the three of them in on day 7. They stay a week. On day 14 David sets off for home with Brenda, and by the next morning all three are back. Michelle takes Brenda to school on day 20 and goes on to her office. David goes back to the glassworks on day 24. From then on he collects Brenda in the afternoon.

## Still open

1. **Hurt grown-ups wait too long.** Carly spent 47 days in a stranger's house with infected wounds, and the town had been open for six weeks of them. Households go for children, but nobody goes for an injured adult. I'd fix this first.
2. **Large families walk home at night.** With more people than seats they go on foot, up to several kilometres, and someone fetches the car later. That is one source of the 5 or so car trips a day that remain.
3. **A few never settle.** In the middling run about 70 people are still easing on day 100. In an earlier run of the same outbreak, 31 of 85 were children with no grown-up of theirs left, and most of the rest were away from home. Nobody takes such children in for good.
4. **Ordinary weeks have a gap of their own.** With no outbreak at all, 237 children are still at school or with a sitter at 20:00 because nobody was planned to collect them.
5. **Not measured:** recovery on Navarro. It was only run for its first two days here. Its memory growth, open since the audit, is still untraced.

## Ready for mobile?

**Yes, I recommend starting Phase E.** The calm ending has a story now, a middle outcome exists, and a run survives being killed in the middle of recovery. None of the points above changes the shape of a save or needs the app to wait. Measuring Navarro's memory on a real phone should be the first task there.
