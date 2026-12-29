# The last assignment of Phase 4: accuracy, Watch and discovery

29 December 2026. A playtest of [PR 48](https://github.com/pres1017/zombieSimulator/pull/48) found shared stories that put people where they never were, and a camera that missed what mattered. **Every arrival is now told of those who came, at its own time. The camera goes to who is bitten before it is too late, tells a wound before the death, and leaves when nothing more comes. The eye button opens "Unfolding now".**

Nothing in the simulation has changed: the engine stays at version 15, no rule and no number is different, and a run has the same outcome watched or not.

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

## Checked

- All suites of `sim-host`, clippy without warnings, the whole app check without a window. No code of `sim-core` has changed.
- New in the tests: every arrival is of those whose path in the record leads there; what is unfolding is of now and of nothing later; the camera stays with whom the player chose, leaves what it found itself when nothing comes, looks in on the bitten, tells a wound before the death, and lets no hours go by meanwhile; the list keeps its order, fits the screen, and closes the usual ways.
- Films 86 to 89 come from the `films` workflow. 86, 88 and 89 are of commit `56b5b92`, 87 of `e1f07f0`.

## What stays as it is

- Fear in how people move, and how roofs open and close around the camera: Phase 5.
- Performance: Phase 7. The list takes 15 to 45 ms of the engine's time when it is asked for.
- Replay: in the backlog.
- Two hours of the outbreak can pass in half a minute after a reunion while the camera stays with the two and nothing is said. It explains only people who wait somewhere, not people who walk.
