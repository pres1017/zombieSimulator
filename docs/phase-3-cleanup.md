# The clean-up before the last look back on Phase 3

26 December 2026, pull request #42. A list from watching 3G on a desktop (Ryzen 7 7800X3D, RX 9070): a hitch in fights, people who run too fast, rescues and escapes one can't read, shots nobody seems to hear, a slow opening of buildings, and small flaws of the picture. **Nearly all of it is in how the app shows a run. Until the first all-clear the engine's outcomes are the same as before**: two days played by both ends with the same dead, undead, escaped and 31,415 events, and the escape of a household still has the digest `517f6a6c…`.

"Before" is `385d3e5`, unless `61e0e93` is named. The film before and now show the same run, the same second and the same place.

## What was wrong, and what happens now

| Seen | Cause | Now | Before | After |
|---|---|---|---|---|
| **Fights stood still for half a second** (448 and 477 ms) | The first close look compiled the shader of every material at once. It happens once, never again after that | Each material is drawn once as a speck after a run is opened, one in each picture | worst picture 1,147 ms, 99th percentile 11.1 ms | worst 13 ms (15 in a second run), 99th percentile 9.9 ms (11.4) |
| **A building took 634 ms to open** | It was no frozen picture. The roof before it closes in 200 ms, the new one opens in 400 | Left as it is; now measured | one number for all of it | see below |
| **65 m/s when somebody comes back into view** | Whoever reached a fight out of view was forgotten there and begun anew. Mended in `385d3e5`. Following people all the way showed two more: a late sprint at 35 m/s, and a way of 1,200 m around for 138 m | One pace from start to end; straight on if the roads are over three times as far | at `61e0e93` up to 34.8 m/s, and thrown back by up to 14.5 m | at most 24.1 m/s, never thrown back |
| **One can't tell who frees whom** | The helper stood behind the car or the zombie, and the pull was over too soon | The helper comes from the side from which all three are seen, takes hold, and pulls for longer. The zombie stumbles back | the helper hidden in both rescues by the red car | six rescues tested: hands on the zombie, which ends 1.8 to 2.8 m farther from the victim |
| **A household was gone at once** | All left in the same second, at full speed | They file out of the door and gather speed | all out within 1.2 s | 1.05 s from one to the next (the middle of 53 houses); less than a tenth of full speed in the first tenth of a second |
| **The undead seemed deaf to shots** | They looked to where the gunman stood before or after, not to where the shot was fired. With several shots at once the picture guessed which one it was. And whoever had already walked in those five minutes was left out | They turn to the shot, for up to 2.5 s, also at a wall and after only 2.2 m | the undead of film 59 went on staring | each turns to the one noise that the engine has it go after: all 203 that are free to turn do, 124 of them with another shot elsewhere in the same tick. 101 were seen in a fight or on their way all the time and keep to it |
| **Figures stood in each other indoors** | Rooms were filled without looking at who stands there | They keep 0.8 m from each other and 1 m from the dead, if there is room | 180 of 6,023 closer than 0.7 m | 15 |
| **Marks of the outbreak popped while zooming** | All appeared at one height | They fade in and out over a stretch | 48 of 52 dots of the undead gone from one picture to the next | at most about 2 |

The speeds are those of the picture. Five minutes of the county's life pass in 25 seconds, so people cover the way they really went in less time.

## How it was measured

**Fights and openings**: `godot/proto/scripts/tools/bench.gd` with `--only=fights` and `--only=openings`, East Navarro, Severe, seed 1, from tick 230, 640 by 360, drawn by software and with an empty shader cache each time. It lists the worst pictures with what each part cost. In the worst ones the app's own work is under 4 ms; the rest is drawing. The computer has no graphics card, so **the 448 ms are explained and gone here, but not yet measured again on the desktop with the RX 9070**.

At first all materials were drawn in one single picture. The Android check caught that: on its slow emulator the first picture then took 67 seconds. One at a time, the first picture is as quick as before.

**Openings**, from the press to the first picture with the floor in it, and the longest single picture on the way (measured on 26 December with an older build; again on 27 December with the last: 16 to 24 ms, hospital 34, the longest picture 30 ms, hospital 37, fully open 424 to 449 ms):

| | first time | again |
|---|---|---|
| Floor to be seen | 16 to 22 ms, hospital 46 ms | 17 to 22 ms, hospital 25 ms |
| Longest picture | 27 ms, hospital 46 ms | 27 ms, hospital 34 ms |
| Fully open | 410 to 450 ms, of which 400 are the animation | the same |

**One person across the edge of the view**: `cargo run --profile try --example crossing -- DIR TICKS SECONDS [PERSON]`. Two cameras play the same ticks, one that has everybody in view and one that leaves and comes back. Over 60 ticks from tick 317 both have everybody at the same place in every picture. Person 4003, tick 321, second 12: before, the camera that comes back had them with 20.7 m to go, and then at 34.7 m/s. Now both have them with 4.4 m to go.

**Which shot**: `cargo run --profile try --example listening -- DIR TICKS SECONDS` tells for each of the undead who fired the shot that it goes after, where the others were fired, and where it looks. The engine now hands the picture the place, the kind and the maker of that very noise; before, the picture took the first fight near by and the first who took part in it, who may not have fired at all. Over 60 ticks from the moment of film 41, 50 of 201 looked elsewhere before. Film 69 shows one: undead 104, tick 355, shots 120 m and 234 m away, 1.9 rad apart.

**After the shot**: the turn was timed from when the fight begins, not from when the gun flashes in it. At one minute a second 30 of 171 in the same 60 ticks turned before the flash, up to 0.6 s, and some set out before it; at 12 times life none of 210. Now nobody turns or sets out before the flash of whoever fired: as it is seen, or, where nobody looks, as it would be. Whoever already turned later than that does so when they did. `listening` prints the flash, the turn and the leaving of each. Films 70 and 71 show undead 61 and the shot that it hears, 166 m away: flash at 3.61 s of the tick, turn at 3.05 before and 3.75 now, leaving at 3.45 before and 4.15 now. Undead who leave later have less time to a fight in the next tick; two of them came out over the limit of speed, by a double step in the moment when they left their way for their place in the fight. That step is gone. A camera that is with the one who hears the shot and goes over to the shooter in the middle of the fight, just before the flash, just after it or just after the turn, finds the same order: 372 times in a played run.

**Boats**: whoever is fetched off the island after the all-clear leaves with the boat that came for them. The version before took none from the island's empty dock and still put one at the marina, so each one fetched made a boat. Who is fetched, and when, stays as it was. Of 16 runs (Contained for 14 days and Hard-won for 36, both counties, seeds 1 to 4), 12 are the same to the last count. Four part after their all-clear, by one to seven dead, because there are fewer boats: Contained in Little Tallis seed 2 (68 and 69 dead), Hard-won in East Navarro seeds 2 (2,336 and 2,333), 3 (1,952 and 1,950) and 4 (2,540 and 2,547). All 16 end as before.

**Rooms and flights**: opening buildings again and again, six rounds, ends at 315 MiB in every round (before 310 rising to 322). Flying over the county and the towns twice ends at 278 MiB (before 276).

## Checked

- 540 tests in Rust, eleven of them new. `cargo fmt` and `clippy` are clean.
- The checks of both apps. A run killed three times has the digest of one never stopped, `e89446bb…` at tick 400.
- The escape of a household, seen by nobody, slowly, fast, and closed and opened again: four times `517f6a6c…` and 21,589 lines.
- **The round without a match** of film 41 was no fault of the picture: sentry 5217 took neighbor 4005 for one of the undead and shot at them. The trace names it now.

## Still open

- The desktop with the RX 9070, for the hitch, and "Measure drawing" on the Pixel.
- The time to make the materials ready is spent in the first pictures after a run is opened: 3.3 s over 16 pictures here, drawn by software, the longest 0.6 s. Once per start of the app: a run opened after that has its first picture in 130 ms and compiles nothing. On a graphics card and on the Pixel it is not measured.
- 15 people still stand closer than 0.7 m. They are left where there is no room to move them.
