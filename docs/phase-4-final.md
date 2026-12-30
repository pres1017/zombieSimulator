# The last assignment of Phase 4: accuracy, Watch and discovery

29 December 2026. A playtest of [PR 48](https://github.com/pres1017/zombieSimulator/pull/48) found shared stories that put people where they never were, and a camera that missed what mattered. **Every arrival is now told of those who came, at its own time. The camera goes to who is bitten before it is too late, tells a wound before the death, and leaves when nothing more comes. The eye button opens "Unfolding now".**

The assignment itself changed nothing in the simulation. Its reviews then found two faults in the engine, both in how parents look for a child ([below](#the-review-three-faults)), so the engine is now at **version 17**. A run has the same outcome watched or not.

## The reported cases

All are severe outbreaks. The times come from the engine's own record. Runs: East Navarro (`navarro_east`) seed 19 with its default origin, Little Tallis (`small`) seed 1 with its default origin (emergency room).

### Brian and Christy: a party that comes apart (East Navarro 19)

| When | The record | Before | Now |
|---|---|---|---|
| Day 1, 12:25 | Alfonso leads Brian (5358) and Christy (5359) to a church | "They come to another house instead", told of all three | "Brian and Christy leave … with Alfonso" |
| 12:30 | 198: `left_behind` Christy; `kin_stayed` Brian | | "Brian stays behind with Christy" |
| 12:40 | Maria Luisa takes in Alfonso, alone | (the arrival above) | Told of Alfonso only |
| 14:45 | 225: Brian and Christy reach building 3137 | Missing | "Brian and Christy come back to a house in Kerens" |

**The cause:** where the leader came to was folded into the departure of everyone who had set out. Now every participant has an own arrival. It is folded into the departure only if all came to the same place and nothing lies between, and otherwise it is told at its own time.

**How often it was wrong:** in 4 outbreaks 56 of 1,961 arrivals were told of somebody who did not come there (500 people each). In the same runs none is now, nor among 2,759 in four other outbreaks. A test compares each such line with the paths in the record.

The report's third case (Larissa, Christie and David, a store told of all three) was in a run kept by an older engine. The same seed gives another outbreak today, so that check covers it.

### Makenzie: bitten, and watched too late (Little Tallis 1)

| When | The record | Watch before | Watch now |
|---|---|---|---|
| Day 1, 21:15 | 303: Makenzie (3486) is bitten by what had been her mother; 304: she knows | | |
| Day 2, 04:05 | 385: Watch begins with her sister Ronda (3482) | Stays with Ronda for 80 minutes | |
| 04:15 | | | Goes to Makenzie: "Bitten seven hours ago, and knows it" |
| 05:15 | 399: she dies, and is put down as she turns | Arrives ten minutes later | Is with her |

It goes there because she knows of a bite that is hours old, and says no more than that. How long somebody has left is unknown to the camera, as it is to them.

### Kenneth, and Andres (East Navarro 19)

Watch begins with Kenneth (6600) on day 2 at 12:30, tick 486, a little earlier than in the report, so that one sees where it all comes from. The camera says a thing up to five minutes after the record has it.

| When | The record | Watch before | Watch now |
|---|---|---|---|
| 12:30 | 486: Eric dies of a bite and gets up, in the house with his father Andres (5370) and Kenneth | Told | Told |
| 12:35 | 487: what had been Eric bites Kenneth; he and his six children run to another house | Told | Told |
| 12:40, 12:45 | 488: Andres, who stayed, is scratched by what had been his son; 489: killed | Goes to him | Goes to him: who he is, that he is scratched, that he dies, in that order |
| 13:05 | Kenneth waits behind barred doors with a bite that is half an hour old | With his daughter Shirley, and says nothing of it | Back with him: "Bitten 30 minutes ago, and knows it" |
| 13:15 | 495: he dies and turns | Not told by 13:20 | Told, with the bite it came of |
| 13:20 to 13:50 | 496 to 501: what had been Kenneth attacks the others in the house | | Stays with them |

In the report Watch began at 12:50, after Andres was dead, and told his death before the scratch. What is read now follows the order in which it happened. What was before the watching began is left to the sheet. Something small that has been overtaken by events is left out, and something grave that is told late says when it was: "Earlier, at 12:40".

### Luke and Joshua (East Navarro 19)

One of the undead stood near the store in which Joshua (1580) waited. Before, the camera went there and said nothing more for as long as one watched. Now it says why: "Joshua has been at a store in Kerens for 10 hours. Waiting it out. Luke and Meghan are somewhere else." Half a minute later it goes on to others who are in the midst of something, such as Eloisa, who is out to find three of her own. If the player has chosen Luke, it returns to Luke instead.

## How the camera decides

- **What is unfolding** is asked of the record up to the moment that is seen: one of the undead in the house, a door held shut, somebody bitten who knows it, somebody left behind on the way, a rescue, a reunion, a search, a child alone, an errand with hardly any food left, a wound that turned out clean, a way out of the county. A bite that nobody has noticed is not in it.
- **Not only the worst.** It begins as often with somebody who has come through as with somebody in danger. After danger comes something of another kind, and in the long run each has its share. A reunion weighs as much as a death.
- **Whoever the player has chosen** it stays with. It looks in on those close to them, and comes back.
- **What it found itself** it leaves when nothing more comes of it, after it has said once why somebody waits there.
- **Aftermath:** after a death it stays a while with those who are left there, minute by minute.
- **No hour races by** while somebody it follows is bitten or something is unfolding.

## "Unfolding now"

The eye button opens a short list, as Preston chose on 29 December: "Let the camera choose" on top, and below it up to five people in the midst of something. Touch one, and the camera stays with them. With somebody's sheet open there is also "Stay with" them. The list keeps its order while time goes on, and there is nothing new on the map.

![The list on a phone, with somebody's sheet open, and on a desktop](phase-4-final/unfolding.jpg)

## Outbreaks nobody had looked at

Twelve severe outbreaks that nobody had played before, six in each county, between day 1 and day 3. The camera chose for itself for 160 seconds in each: 27 stories. **14 began in danger** (one of the undead in the house 9, a door held 2, bitten 3) **and 13 did not** (found again 5, a search 3, left behind 2, saved, out for food, a child alone).

| Run | What it showed |
|---|---|
| Little Tallis 52, day 1, 23:30 | Yvette is alone with one of the undead, is bitten, runs, and Robert Davis takes her in. By phone she hears that Kevin and Zena are dead. In the night they leave for a farm together |
| East Navarro 82, day 1, 21:25 | Ivy goes out to find Gabriel, Diana and Jordan, and half an hour later has all three, after 14 hours apart |
| East Navarro 58, day 2, 05:20 | Grace, 95, looks for her partner Kristian, is turned away at a door, finds no food, and sets out for his farm. In between the camera is with him, who has waited for 26 hours |
| Little Tallis 84, day 2, 04:10 | Colin waits for William, who can't keep up. One door stays shut to them, and the next one opens |
| East Navarro 86, day 2, 09:30 | Christa holds a door with ten behind her until it no longer helps. Her family runs, one after another; her brother Mark hides, and she goes last |
| East Navarro 91, day 2, 18:40 | Juanita finds Chad, 4. He dies of a scratch that is an hour and a half old, gets up, and bites one of those with them |

This found three faults, which are corrected: small things were read after what came later, the clock slowed again each time the same undead passed the same house, and with somebody who was bitten the camera sat for five hours in which nothing happened. It now goes on after two minutes.

## The review: three faults

Astra reviewed `5d6f056` on 29 December and found three.

### One parent's reunion ended the other's search (engine 16)

**The cause:** when a child was with one parent, what every other parent knew was wiped as well, and the word that had been left for them. The other parent stopped searching without having heard anything.

**Now** each parent keeps the last lead until that parent learns otherwise: is with the child, is called, reads the note where the child was, or finds nobody there. While one parent has the child, the other is told by phone as anybody else would be, if the phones work and the call gets through. With phones down they go and look. What a parent has heard is kept in the save (`sim.reunited`). A run saved by an older engine opens and goes on with what it knew.

Two parents apart from the same child and from each other, eight families, Little Tallis: with phones down 7 of 8 went to look, and with phones 7 of 8 were called. Before, the search ended in the same tick ("480 no longer looks for 481 …, and nobody has told them"). A second test watches the whole county for this in every tick, with phones and without.

**What it changes:** 48 severe outbreaks of 1,500 ticks, seeds 101 to 124 in each county, engine 15 and 16. Nothing was tuned.

| Average | Little Tallis, 15 → 16 | East Navarro, 15 → 16 |
|---|---|---|
| Dead | 2,512 → 2,423 (95% of the difference between −641 and +434) | 1,308 → 1,177 (−291 to +16) |
| Left the county | 817 → 842 (−20 to +80) | 584 → 580 (−32 to +24) |
| Decisions to go for somebody of theirs, all runs | 19,079 → 19,307 | 11,082 → 10,289 |
| Parents who hear where their child is, all runs | 3,938 → 14,464 | 1,822 → 7,419 |

Deaths are within chance in both counties. The last line is the change itself: most of these calls go to a parent whose child the other parent has, and until now nobody told them. In a run looked at closely 98 of 116 heard it once.

### Arrivals up to a quarter of an hour apart were told as one

**The cause:** people who came to the same place within three ticks shared the time of the first of them. **Now** every tick is told at its own time. An arrival is folded into the line about setting out only if everybody who set out came to the same place within a quarter of an hour and nothing lies between: no wound, no fight, no other arrival. The same goes for "the whole family leaves", which was said of families of which one had stayed.

A stricter check, with exact times and against the paths in the record, over 8 outbreaks: **193 of 4,538 such lines were wrong before, 0 of 4,549 are now.** The party of East Navarro 19 stays as a test of its own, set up by hand because that seed gives another outbreak with engine 16: Alfonso alone at 200, Brian and Christy at 225.

### Food for water, "bitten" for a scratch

The list and the captions now read the errand and the wound from the record: "is out for water", "is out for medicine for …", "Scratched an hour ago, and knows what it means". Whoever was scratched "hides the wound" and dies "of the scratch". An unnoticed wound is still not said. Each has a test that fails on the code before.

### The camera chooses for itself

"Let the camera choose", nobody given to it. The first line is what it began with.

| Outbreak | What it chose |
|---|---|
| East Navarro 19 (engine 15 recording, continued by 16), day 2, 12:30, first start | Alexis, 81, pulls one of the undead off Arianna. She is bitten: both reach a house, she goes on alone, has a fever at 13:05 and dies at 13:25. Alexis does not know |
| The same, second start | One of the undead is in a house with Jennifer and three others. It is quiet there, and at 13:00 the camera goes to Kaya, 21, who has found the baby Cameron |
| East Navarro 58, day 2, 12:05 | One of the undead is in a house with Luis, Pat, Willy and Jesse. Jesse was bitten 20 minutes ago and hides it. One after another they hide |
| Little Tallis 1, day 2, 03:45 | Michael has found Marc, 69. Then Teresa and Kassandra run from a farm, and Alli looks for three of hers |

**Kenneth** did not win any of these. He can be chosen from tick 487 on, when he is bitten and knows it. At tick 490 the list of what is unfolding has him with "Kenneth was bitten 15 minutes ago, and knows it", weight 79, below two houses with one of the undead inside (89 and 87). A recording that ends at tick 490 and the same one advanced to 1,000 give the same list, word for word, at 486, 488 and 490. At 486 he is not in it.

### Seen on the way, not changed

- Two test scenarios of the engine hung on what one or two people happened to do. One now gives latecomers two more days to go home, the other plays another seed. A third allows for something it did not know of: the frightened stand still, but one about to be grabbed can still slip 40 m out of reach (`encounter::break_away`). Engine 15 does that too.
- People who catch up with a leader in the street can make a party 13, one more than the limit. Seen twice in 12 outbreaks with engine 16, not in 12 with engine 15. The rule for setting out holds; the one for catching up does not count.

## The second review: two faults

Astra reviewed `ce3c4da` on 29 December. The three corrections above hold. Two related faults were left.

### A parent looked for a 15-year-old at home (engine 17)

**The cause:** the engine calls a child missing, and a lead a lead, up to the age of 15. Where to go was asked only for children under 14. A parent at home whose only missing child was 14 or 15 decided to go for them, could even leave their group for it, and stayed where they were.

**Now** all of it follows one rule, under 16 (`apart.rs::is_missed`, `decide.rs::family_meeting_point`). A test has eight families for each age, one child at school and everybody else at home, phones down, one tick saved and resumed: with a child of 12 a parent set out in 7 and came to the school in 7, with 14 in 8 and 8, with 15 in 6 and 5. Before, the first parent of a 14-year-old stayed at home.

**What it changes:** the same 48 severe outbreaks with engine 16 and 17. Little Tallis 2,423 → 2,469 dead on average (95% of the difference −275 to +386), East Navarro 1,177 → 1,132 (−201 to +110). Within chance, nothing tuned.

### Who waits for supplies was invented

**The cause:** everybody of the household who was somewhere else was said to wait for whoever is out for food or water, wherever they were. **Now** those wait of whom the record says that the errand is for them, as far as they are, at the time one looks, in the building where it began. If nobody is, nothing is said. The same was true of "is out to find …": it named everybody of the household who was elsewhere, and names only relatives now, whom the engine looks for.

At 335 moments of five outbreaks, 107 of 478 such lines about supplies and 14 of 311 about a search named others than now. Often too few were named: people who shelter together send somebody out for all of them.

### Found by the tests on the way

- **A bite was told before the rescue that had come first.** Somebody is scratched, is got loose, and is then bitten, all in five minutes: that is one line, "is bitten", but it stood where the scratch had been. It now stands where the bite was. In 3 of 40 severe outbreaks the page of a family had such a moment, now in none.
- **A scratch and a bite of one attack** were two events in the story of the undead one, and are one bite now, as they are in the story of whoever was bitten.
- **With another outbreak for every seed** some tests did not find what they look for. One plays another seed. Of those who freeze, whoever is led out of the building in the same five minutes is not expected to stand still. A shot counts as fired in time from 1.4 m on, no longer 1.7 m: of 99 shots in the open 3 were nearer. A single grown-up may run with more than eleven small children who have nobody else, as the rule for parting has it (one ran with fifteen).

## Checked

- All suites of `sim-core` and `sim-host`, clippy without warnings, the whole app check without a window.
- New in the tests: every arrival is of those whose path in the record leads there; what is unfolding is of now and of nothing later; the camera stays with whom the player chose, leaves what it found itself when nothing comes, looks in on the bitten, tells a wound before the death, and lets no hours go by meanwhile; the list keeps its order, fits the screen, and closes the usual ways.
- Films 86 to 89 come from the `films` workflow. 86, 88 and 89 are of commit `56b5b92`, 87 of `e1f07f0`. **They are staged starts:** each names the person with whom Watch begins, as if it had found them itself. How it chooses without a name is in [the traces](#the-camera-chooses-for-itself).

## What stays as it is

- Fear in how people move, and how roofs open and close around the camera: Phase 5.
- Performance: Phase 7. The list takes 15 to 45 ms of the engine's time when it is asked for.
- Replay: in the backlog.
- Two hours of the outbreak can pass in half a minute after a reunion while the camera stays with the two and nothing is said. It explains only people who wait somewhere, not people who walk.
