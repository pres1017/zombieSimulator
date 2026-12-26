# Combat one can watch (3F.5)

Part of Phase 3F, in [PR #41](https://github.com/pres1017/zombieSimulator/pull/41). The question of the
[roadmap](product-roadmap.md): can one tell with the cards hidden who fired, who swung and how it ended?

**Preston accepted the footage on 26 December 2026.** What still looks wrong to him is how the undead behave, and that is
3G's. What fights cost is measured in [part 4](phase-3f-prototype.md#part-4-performance).

## After Preston's review of the footage (26 December 2026)

| He saw | What it was | What was done |
| --- | --- | --- |
| Guns fired while held | **Playback.** The engine knows no holding: a lunge fails, or it bites, scratches or kills at once. The picture let them clinch | The one that comes for a gunman is fired at from 2.5 to 4 m, rushes in for its lunge, and is shoved or fended off with the gun held across. Nobody fires while one is upon them. The hands are on somebody only where the engine has a bite, a scratch or a death |
| Zombies ignore the shooter | **The engine.** Of 22 around film 41, 19 had just been set after somebody by a fight of their own, and hear nothing then; one was too used to noise; two came, 33 and 47 m. [The trace](phase-3f/undead-41.txt) | Those that stand about turn their heads to a shot, each after its own delay. Those the engine keeps deaf do not. Film 54 follows one that comes |
| They should go for the nearest | **The engine does look for the nearest**, anew each tick, and changes over (steps 320 and 321 of the trace). The bitten and the last fight mislead it. No stale picture | Nothing in 3F |

What the engine would need for more is in [four proposals for 3G](phase-3g-proposals.md). None of it is built.

Also new, all of it in the picture only: a finishing blow has more blood and a fall of 0.75 s and a moment after it; a miss
kicks up dust at the target; whoever is bitten or scratched snatches the arm away and then holds the wound; a gun is lowered
and they look about when the last one is down; others in the room back away with their eyes on it, some with their
hands up, and no longer stand in front of the one that is fired at. **Not done:** a lasting limp (the engine keeps how
badly somebody is hurt, not a leg) and shielding the family (it knows nobody who does that).

### Nobody goes through a wall in a fight

Astra saw the shooter of film 41 step back through a wall into the church they had just left. The playback had taken their place from
the building, a moment before they were outside. A new test follows everybody in a fight as they are drawn, against the walls of
every house and those within the open one. It found two more ways through, rarer: between houses that nearly touch, and
through the dividing walls of large rooms, some of which did not block the way on foot (that also changed where furniture and people
stand in some halls). All three are fixed. Whoever is moved by a fight now goes around walls and through doors, or stays where they are. All 1,418
fights of the test run were followed once; the test keeps about 100 of them.

## What the engine now tells

Fights were always settled in rounds, by building and floor. Only their sum was written down. The engine now
keeps, for the tick just made, what it had been deciding all along (`rust/sim-core/src/tick/blows.rs`):

- each fight: where, on which floor, who was in it, in the order they were taken;
- each blow: the round, who dealt it, at whom, with what (handgun, shotgun, rifle, blade, axe, blunt, bare
  hands), and what came of it: nothing, staggered, crippled, down; for a lunge nothing, scratched or bitten,
  where on the body, or killed;
- fire from a window or at an approach, told apart from a fight at arm's length.

It draws no random number, changes no outcome and is in no save. The book is emptied at every tick; the largest
fights of a tick in the busiest hours looked at took 7 KiB.

## What is played, and what is made up

| The engine's | Made up for the eye |
| --- | --- |
| Who fires, strikes or lunges at whom, in which round | Exactly where each stands, within the room or yard the engine names |
| With what, and what came of it | The seconds between blows: a tick is five minutes, a fight takes some of them |
| Who falls, who is hurt, who dies | The walk of the last few meters, and around the furniture |
| The place and the floor | The path of a round (from the muzzle to whoever it was meant for). It is left out where a wall stands between |
| Which people were there and did nothing | That these cower, or hold their weapon ready |
| That a lunge failed | That they shove it off, or fend it off with the gun, and give a step |
| Who is in the room and has no part in it | That these back away, up to 3 m and in the same room, and look |

- **Shooting.** They face whoever it is meant for, raise the weapon, a flash at the muzzle, recoil. Someone
  missed goes on unhurt. By night the flash lights the ground, walls and people around it. The flashes are
  limited to about three brightenings a second, so that a volley does not flicker.
- **Melee.** Step up, wind up, swing, recover. The undead lunge; whoever is bitten or scratched pulls away and holds the wound; whoever is
  killed falls. They walk up to one another first.
- **Speeds.** 4× and 12×: each blow by itself. 60×: the same in brief. 300×: blows run into one another; who
  falls and who fires at them is kept. Faster than that, what is left behind.
- **From a house.** With the house open one sees them go to a window from which the target can be seen.
- **Order.** What is done to somebody is seen in the order in which the engine settled it, also when several
  fire from different houses. Whoever is crippled stays on the ground. The dead, wounds, blood on the ground, counts and cards wait until the fight on screen is over.
  Pausing, another speed, turning the camera, another look and following somebody else keep it where it was.

32 new poses were drawn for it. All of it is original.

## The films

All from **one real run**, East Navarro, severe, seed 1, with the cards hidden. Nothing is staged. "Recorded" is
what the engine wrote down; [every action in order](phase-3f/combat-actions.txt).

At 60× and 300× a tick has 5 s or 1 s for all of its blows. Those that hit are all shown; many misses are not.
In the siege 16 of 16 hits are on screen at 60× and 27 of 27 at 300×, but only 3 of the 40 and 53 misses.

| Film | Speed | What is seen | Recorded |
| --- | --- | --- | --- |
| 41 shot at night | 12× | A handgun by night | Tick 318: four shots, two of them misses, then staggered, then down |
| 42 shotgun, three ticks | 12× | One person, one of the undead, fifteen minutes | Ticks 462 to 464: staggered; crippled; crippled, then down |
| 51, 52 the same | 60×, 300× | | |
| 53 the same | 60×, then 300× | The pace changes at 60% of tick 463 | As 42; at 300× the first shot of tick 464, a miss, is left out |
| 43 rifle and machete | 12× | Two people, day | Tick 435: the rifle staggers one of the undead (84) and puts down another; the machete puts down 84 and a third |
| 44 axe indoors | 12× | A kitchen; one with an axe, one with bare hands | Tick 271: staggered, nothing, nothing, down; a lunge at the other fails |
| 48 the same | 4× | | |
| 45 crowd at night | 12× | 27 people, three undead | Tick 304: the rifle cripples one; three bitten, two scratched |
| 46 a fight lost | 12× | A family overrun by a dozen | Tick 393: two killed, a child bitten |
| 47 from a window | 12× | Those outside are shot from within; one of the undead is followed | Tick 406: three down, one crippled |
| 54 who heard the shots | 12× | Film 41's shots from the other side: one of the undead, 52 m away | It goes there in the next tick (47 m), sees people, and is in two fights |
| 55, 56 finer pixels | 12× | 41 and the start of 42, the pixels an eighth smaller ([why](phase-3f-close-look.md#pixels-an-eighth-smaller)) | |
| 49, 50 siege | 60×, 300× | A store besieged for an hour and more | Ticks 403 to 410, and 403 to 426: [shot by shot](phase-3f/combat-siege.txt) |

`godot/proto/tools/film.sh DIR 41-fight-shot-at-night` makes one of them.

## Checked

- `rust/sim-core/tests/blows.rs`: every blow is dealt by and at somebody of that fight, in order, and the sums
  agree with the run's own log.
- `rust/sim-host/tests/fights.rs`, frame by frame on real runs:
  - In 82 fights (50 outdoors, 32 indoors) each of 102 shots on screen was the engine's own, at the right target,
    and nobody fell whom the engine had not put down.
  - Fights that share somebody, and fire from windows and at an approach (177 shots, 9 strokes, 809 lunges):
    what is done to each of them comes in the engine's order with the engine's outcome, whoever acts is seen
    acting, whoever is crippled stays down, no round crosses a house.
  - Rounds from, into and within open houses in 564 frames, followed every 2 cm: none is drawn through an inner wall or
    an outer one, only through doors and windows. In 142 of the frames a wall is in the way, and
    the round is not drawn.
  - Another pace at 60% of a tick (60× to 300×, back, and 12× to 300×, 45 fights): the tick is as far as it was,
    every blow that counts is seen once, marks come no sooner.
  - Paused, and in another look: everybody goes on with what they did, and nobody has moved by a millimeter.
  - Fired at from where: outdoors half of the shots at one that comes for them are from 2.5 m or farther, 9 in 10 from more than
    1.7 m; nobody fires in the moment of keeping one off.
  - The watched run ended with the same digest as the one nobody looked at.
- Two tests in `proto/clash.rs`: people in the line of fire or before the target back out of it, and no farther than
  the room; and two houses and a crowd fire at the same two of the undead, and nobody falls before
  the last shot that the engine gives them.
  - Nobody in a fight goes through a wall, in or out of doors, at 100 pictures a second, also with the house open that they
    have just left.
- Saves are untouched: the digest at 400 ticks is the same as before 3F.5 (`8800dbdf…`), and a run killed and
  resumed goes on as one that never was.

## Cost, on a desktop without a graphics card

| | Before | With fights |
| --- | --- | --- |
| Working out a frame, 120 undead in view, median (before the third pass) | 0.23 ms | 0.29 ms |
| The same, the slowest of a hundred | 0.40 ms | 0.45 ms |
| Peak memory, siege at 60× (film 49) | 564 MiB | 538 MiB |
| Peak memory, crowd at night (film 45) | 555 MiB | 533 MiB |

The first 24 new poses alone cost about 40 MiB. The colors of the figures are now kept at half the size and one copy of
them is gone, which more than pays for it. The eight of the third pass add 2 MiB.

## Limits

- Those of the undead who crawl have no motion of their own for an attack. How they rise and crawl is settled in
  3G (Preston, 25 December 2026).
- Fights between people (raids, gunfights) are settled elsewhere in the engine and are not played yet.
- The engine names a building and a floor, not a room or a line of sight. Where a fight stands in it is made up. Where a wall
  is between them, the flash and the hit are seen and the round is not.
- Nobody is held for longer than a moment, struck with the butt of a gun or freed after a struggle, for the engine knows
  none of that. A pull by somebody beside them is shown where it is recorded.
- Whom the undead go for, what they hear and when is the engine's; a turned head is all that was added.
- Small rooms and crowds leave no space: then one is fired at from nearer, and somebody may still stand in front.
- After a run is opened again, bodies of earlier fights lie where the engine has them, not where they fell on
  screen.
- From high above, a fight is only a flash and the dead.
