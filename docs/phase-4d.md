# Phase 4D: stories and a camera that hold together

Last of the four parts of Phase 4, after [4A](phase-4a.md) (people and families), [4B](phase-4b.md) (watching) and [4C](phase-4c.md) (beginnings and endings). It is one bounded pass over what was noticed in playing: **an event several people share is told once, whoever leads, follows or stays does so for a reason one can find, and the camera shows both sides of what happens and what comes of it.** Nothing about the pace choices or today's town in the past view has changed. A look back on the whole phase is in [its own report](phase-4-retrospective.md).

## Shared histories

- **One event, once.** On a page of people side by side, a departure, a meeting or a death that several of them share is one row with a mark on each of their lines.
- **Where they meant to go, and where they came.** "The whole family leaves a house in Ashford for a farm 2 km north. Out into the country, away from people. They come to another farm instead." The first is what they knew on leaving. The second is added when it is so.
- **How news came.** Who told or phoned whom, and who had set out to find the others when two meet again. If the record does not say how somebody learned something, nor does the story.
- **Rescues are told.** The fight knew who got one of the undead off whom, the log did not, so no story had it. "Aiden strikes one of the undead off Susan" is now in the story of both, and a green mark on the family page, joined by a dashed line to whoever did it. A line goes on until what ended it, so that one sees somebody save two others and then die. In a crowd of strangers it is one line, however many were freed. A schoolboy in one outbreak freed 21 others before he died of it.
- **Two people of one name** are told apart: by their full names if only the first is shared, and by age for a father and son ("Charles Stinson (43) strikes one of the undead off Charles Stinson (5)").
- **Staying is told as well as leaving**: "James leaves Judith behind: too slow. Virginia stays behind with Judith."

![The Clarks and the Quinns, side by side as the app shows them](phase-4d/1-family-pages.jpg)

## Children and danger

Traced through whole outbreaks, person by person, before anything was changed.

| What it looked like | What it was | Now |
|---|---|---|
| Children lead capable adults | It was so: in about 20 families at any moment of a severe outbreak. Whoever led first went on leading, also when a parent came back | A grown-up who can walk leads before a teenager, a teenager before a child. **No child leads a fit parent.** Children who are alone still flee on their own, and older ones still look after younger ones |
| A child is left behind, and the parents beside them walk on | It was so in about 85 of 100 cases. The leader chose to leave the child, and nobody asked the parents | Each parent chooses, by what they would give for the child. **94 of 96 stayed** in 24 outbreaks. Who goes on is on record as having done so |
| People stand beside the undead and do nothing | Most had lost their nerve. They saw the danger and could not move | Their story says so, and in the town they cower. Their behavior is the same |
| People stand in a field for hours | A family is turned away from a full shelter one by one. The leader set out at once, and the others still counted as sitting in the car, so they "followed" from where they stood, for twelve hours. Half of all who stood outdoors for more than an hour | They go along. If they lose sight of whoever leads and do not know where to look, they decide for themselves within the hour |
| Somebody "fights" for hours with none of the undead near | Pinned down in the street, a follower could choose between following and fighting, not hiding | They hide |
| Somebody finds a new love while their partner lies dead elsewhere | The engine freed them at the moment of the death | Not before they know of it |

One can still leave somebody, wait for them, or live by chance.

**What that does to an outbreak** (Severe, five days; median of the dead, mean in brackets):

| | Seeds | Before 4D (engine 12) | Now (engine 13) |
|---|---|---|---|
| Little Tallis, behind closed doors | 25 | 2,781 (2,465) | 2,738 (2,739) |
| East Navarro, emergency room | 24 | 1,454 (1,289) | 1,212 (1,135) |

In Little Tallis more people died in 13 of the 25 outbreaks and fewer in 12. Its mean was lower before because two outbreaks never took hold (19 and 82 dead), which is chance. **How bad an outbreak is has not measurably changed**, and nothing was tuned.

## The camera

- **Both sides of a fight** are in the picture: whoever is followed, whoever is upon them, whoever comes to help. The undead who are upon somebody come first, and the picture widens only as far as people stay readable.
- **A family that parts** is held in one picture for as long as that is possible, and then the camera stays with whom one follows.
- **It stays for what comes of it**: through a fight, and six seconds after. Only a death or a bite nearby takes it away earlier.
- **What happens in one moment is told in its order**: "Aiden strikes one of the undead off Susan", and then that he dies. It does not leave before a death has been told.
- **It goes to whoever stays behind.** "Virginia stays behind with Judith" is said over a picture of Virginia, no longer over one of James running.
- **It moves on from a danger that does not change**, and no longer leaps ahead at five minutes a second in the moment between two dangers.
- **Indoors** the same rules hold, with the walls of the room. A person who goes in or comes out is followed through the door.

![The same moments with the camera before and now](phase-4d/2-camera.jpg)

**The two clips** show the same run twice, with the camera of commit `9c1384a` (that of 4C) and with that of this pull request, side by side. Speed is Watch, as in the app. Both are Little Tallis, Severe, behind closed doors.

| | Where | What the record has |
|---|---|---|
| **The Quinns** (film 83) | Seed 4, from tick 508, following Virginia (5162) | Day 2, 14:15: the family leaves home for Ashford Middle School, James decides it. **14:30**: James leaves Judith behind, too slow; Virginia stays with her, and Lisa with both. **14:35**: James runs, three of the undead right there. All four are alive five hours later, and still apart |
| **The Clarks** (film 84) | Seed 3, from tick 516, following Aiden (4420) | Day 2, **15:05**: two of the undead reach the five of them at a farm 2 km north of Ashford. Aiden strikes one off Susan and one off Jennifer, and dies there. **15:10**: Dale, Susan and Jennifer run, Rebecca is not with them. **15:45**: they find each other |

The incidents that were named in the assignment were looked up first. Kristine, Leslie and Grady belong to engine 9 and no longer happen on that seed, so these two stand in for them.

## Watching changes nothing

Little Tallis, Severe, seed 3, behind closed doors, to tick 1121 on day 4, three ways: in one go; put away at ticks 516, 1116 and 1120 and gone on with each time; filmed by the app with the camera on the Clarks from tick 516 and then gone on with. **The state is the same to the last byte**, and so is the log.

## How it is tested

- `tests/coherence.rs`, `tests/walk.rs`: who leads when a parent comes back; a parent and a child left behind, one with a heart for others and one without.
- `tests/traffic.rs`: 40 families come by car to a place that is full. Nobody stands in the road while the one they follow walks away.
- `tests/living.rs`: nobody loves again before they know.
- `sim-host/tests/story.rs`: every shared row of several hundred people is there once and rests on the record; every rescue is in the story of both; nobody hears the news from somebody they told it to.
- `sim-host/tests/fights.rs`, `grabs.rs`: whoever helps stands beside those they help, also around a wall, and is on record as the helper.
- Nobody turns to a shot before the gun is seen to flash: with the outbreaks of this engine one of 151 did, by a tenth of a second, because the fight was reckoned without its walls as long as nobody looked at it. Now it is reckoned with some time to spare.
- In the app, `--check=watch`: what comes of one moment is told in its order; both sides of a fight are in the picture, and nobody who belongs there is at the edge.

## Open

- A family that is turned away walks on although their car stands at the door. That is a change in behavior and was left alone.
- A caption about a rescue or a bite comes a moment after the act, because the story is told by whole steps of five minutes.
- One sitting to end the phase: he follows a family not chosen in advance, with the totals hidden.
