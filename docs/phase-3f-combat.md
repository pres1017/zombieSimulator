# Combat one can watch (3F.5)

Part of Phase 3F, in [PR #41](https://github.com/pres1017/zombieSimulator/pull/41). The question of the
[roadmap](product-roadmap.md): can one tell with the cards hidden who fired, who swung and how it ended?

**Preston judges the footage below before part 4 (mobile performance) starts.** Nothing here was measured on the
phone.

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
| The place and the floor | The path of a round (from the muzzle to whoever it was meant for) |
| Which people were there and did nothing | That these cower, or hold their weapon ready |

- **Shooting.** They face whoever it is meant for, raise the weapon, a flash at the muzzle, recoil. Someone
  missed goes on unhurt. By night the flash lights the ground, walls and people around it. The flashes are
  limited to about three brightenings a second, so that a volley does not flicker.
- **Melee.** Step up, wind up, swing, recover. The undead lunge; whoever is bitten or scratched reels; whoever is
  killed falls. They walk up to one another first.
- **Speeds.** 4× and 12×: each blow by itself. 60×: the same in brief. 300×: blows run into one another; who
  falls and who fires at them is kept. Faster than that, what is left behind.
- **Order.** The dead, wounds, blood on the ground, counts and cards wait until the fight on screen is over.
  Pausing, another speed, turning the camera, another look and following somebody else keep it where it was.

24 new poses were drawn for it. All of it is original.

## The films

All from **one real run**, East Navarro, severe, seed 1, with the cards hidden. Nothing is staged. "Recorded" is
what the engine wrote down (`cargo run --release -p sim-host --example fights -- severe 1 520`).

| Film | Speed | What is seen | Recorded |
| --- | --- | --- | --- |
| 41 shot at night | 12× | A handgun by night | Tick 318: two shots, one staggered, one down |
| 42 shotgun, three ticks | 12× | One person, one of the undead, fifteen minutes | Ticks 462 to 464: staggered; crippled; crippled, then down |
| 51, 52 the same | 60×, 300× | | |
| 43 rifle and machete | 12× | Two people, day | Tick 435: the machete puts down two, the rifle one |
| 44 axe indoors | 12× | A kitchen; one with an axe, one with bare hands | Tick 271: staggered, nothing, nothing, down; a lunge at the other fails |
| 48 the same | 4× | | |
| 45 crowd at night | 12× | 27 people, three undead | Tick 304: the rifle cripples one; three bitten, two scratched |
| 46 a fight lost | 12× | A family overrun by a dozen | Tick 393: two killed, a child bitten |
| 47 from a window | 12× | Those outside are shot from within; one of the undead is followed | Tick 406: three down, one crippled |
| 49, 50 siege | 60×, 300× | A store besieged for an hour and more | Ticks 402 on |

`godot/proto/tools/film.sh DIR 41-fight-shot-at-night` makes one of them.

## Checked

- `rust/sim-core/tests/blows.rs`: every blow is dealt by and at somebody of that fight, in order, and the sums
  agree with the run's own log.
- `rust/sim-host/tests/fights.rs`, on two real runs: in 82 fights (50 outdoors, 32 indoors) each of 102 shots and
  30 blows on screen was the engine's own, at the right target and with its outcome (29 of the 30 blows from within arm's reach); nobody fell whom the
  engine had not put down; the watched run ended with the same digest as the one nobody looked at.
- Saves are untouched: the digest at 400 ticks is the same as before 3F.5 (`8800dbdf…`), and a run killed and
  resumed goes on as one that never was.

## Cost, on a desktop without a graphics card

| | Before | With fights |
| --- | --- | --- |
| Working out a frame, 120 undead in view, median | 0.23 ms | 0.29 ms |
| The same, the slowest of a hundred | 0.40 ms | 0.45 ms |
| Peak memory, siege at 60× (film 49) | 564 MiB | 535 MiB |
| Peak memory, crowd at night (film 45) | 555 MiB | 533 MiB |

The new poses alone cost about 40 MiB. The colors of the figures are now kept at half the size and one copy of
them is gone, which more than pays for it. On the Pixel 7a: part 4.

## Limits

- Those of the undead who crawl have no motion of their own for an attack. How they rise and crawl is settled in
  3G (Preston, 25 December 2026).
- Fights between people (raids, gunfights) are settled elsewhere in the engine and are not played yet.
- The engine names a building and a floor, not a room or a line of sight. Where a fight stands in it is chosen so
  that nobody shoots through a wall, not known.
- There are no reloads, grabs or rescues, for the engine knows none.
- After a run is opened again, bodies of earlier fights lie where the engine has them, not where they fell on
  screen.
- From high above, a fight is only a flash and the dead.
