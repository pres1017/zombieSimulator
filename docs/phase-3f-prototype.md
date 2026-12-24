# Phase 3F: the county as a place (experimental prototype)

An experiment between Phase 3E and Phase 4: the same Rust runs, watched as detailed pixel art from the whole county down to one street. It comes in four pull requests, each with an APK.

| | |
|---|---|
| **1 · The look and the zoom** (this one) | One convincing town and neighborhood tied to the county view, day and night, touching and following a survivor |
| 2 · Interiors | Rooms for a small and a larger home, a store and a hospital, and seven scenes indoors |
| 3 · Outbreak progression | One place from ordinary life through collapse to recovery |
| 4 · Performance | Benchmark mode, population limits, engine experiments, final report |

Work stops after the first until the look has been judged. Nothing here replaces the 3E app: the prototype is an app of its own (`zomSim look`, version 0.3.N) and installs beside it.

## What it looks like

All pictures are the prototype at work: East Navarro, hard-won, seed 1, at the hour on the clock. Nothing in them is staged. They were taken on Linux with a software renderer, in the size of a Pixel 7a or a desktop window (`godot/proto/tools/shoot.sh DIR` takes them again).

**Day 4, the pharmacy in Kerens.** The undead at the doors, the bodies, the broken front of the sheriff's office and the boarded windows are all what the run holds at that moment.

![Undead and bodies outside the pharmacy and the sheriff's office](phase-3f/pharmacy-day-4.jpg)

**One zoom, county to street.** From above with north up, the camera leans over and turns as it comes nearer.

![Six pictures from the whole county to the storefronts](phase-3f/zoom.jpg)

**Dusk and night.** Windows and street lamps are lit where the run has power and somebody at home.

![The county, the neighborhood and the storefronts at dusk and at night](phase-3f/dusk-night.jpg)

![The neighborhood at dusk on a wide screen](phase-3f/neighborhood-dusk.jpg)

![The neighborhood by day on a wide screen](phase-3f/neighborhood-day.jpg)

**Following Alvaro Moreno, 33**, walking into Kerens with his parents, at 12 times real time.

![Three moments of a man walking with his family beside a road](phase-3f/follow.jpg)

## After the first look on the phone

The first build (0.3.48) was judged on a Pixel 7a on 2026-12-24. What was wrong, and what was done (left before, right after; the same run, place and minute):

**Buildings stood in the road and in each other.** They were drawn where the map has them, and the map's outlines (made into rectangles) overlap. In East Navarro 308 pairs overlapped and 270 buildings reached into a road or its sidewalk. Now a building gives way by losing a strip or by moving a little, and none overlaps or stands in a road any more; a test holds that. About 490 of 6,316 lost more than a twentieth of their size, and about 50 moved by more than 8 m. That is only in the picture: the run still has them where the map does. In all of Navarro, about 3 pairs among 31,873 buildings still overlap.

![Church, store and hospital before and after](phase-3f/before-after-buildings.jpg)

**The undead went through walls and all stood alike.** They keep clear of walls now and walk around buildings. They had 8 pictures; then 34, in 11 manners: three gaits, four ways to stand about, four at a wall. Each keeps its own.

![A crowd around a house before and after](phase-3f/before-after-undead.jpg)

**Everyone stood still and then shot to the next place, like a swarm.** A tick is five minutes, in which someone can walk 400 m, and all of them set out at the tick and arrived with it. The first answer was a walking pace with the middle of long ways left out, fading out and in. The fading was worse than speed, so the refinement below replaced it.

## The refinement (2026-12-24, evening)

After the look was approved in principle, with a list of what to mend before the next step.

**Movement without fading.** Everyone who is out of doors goes all of their way in sight, as fast as the pace demands: at 60× an ordinary walk looks like a run, at Fastest they streak past. Each sets out in their own time and slows for nothing until the next tick has them go on. People keep to roads and go around every wall, through yards if they must; the undead head more or less straight for what they are after, around walls but over streets, yards and fields. They fade only at a door, at a car, or when they come from more than 700 m away (2,100 m at Fastest). People walk to the car they board and get out of it where it stands. Whoever falls gets there first, and whoever gets up does so where they fell. A test follows everybody in the middle of Kerens over 60 ticks at six paces: nobody in a wall, no jump, nobody gone from open ground.

**Speed one can see.** Steps go with the ground covered, so nobody slides. There are pictures for running, for the undead lurching after somebody, for reeling, fighting and cowering: 74 in all. Cars speed up, brake and lean into corners. One faint picture trails close behind whoever crosses the screen faster than 900 pixels a second; it goes by what is seen, so nobody has one beside a camera that keeps up with them, and whoever is followed never does. (There were three, from a third of that speed on. They read as more people.) The camera keeps up with whoever it follows, and with a car all the way.

![The same crowd at one minute a second, with three trails each and without](phase-3f/fastest.jpg)

**No more four-armed corpses.** The lying and crawling pictures had reaching arms drawn on top of hanging ones. All of them were drawn again with two, and the program that draws them now stops if a limb would be cut off by the frame. Checked at full size: man, woman and child, eight sides each.

**Parking lots.** One piece of code (`parking.rs`) now says what is paved before a building, where the marked places are, and where vehicles stand. It goes out from the front wall only as far as the ground is this building's own, and ends before the sidewalk, at whatever angle the road runs. Only whole places with room to turn in are marked. In East Navarro that makes 10,874 places and 1,788 drives. Tested for all of them: no paving in a road or under another building (a drive's end lies up to 1.5 m under the road's own surface, where nobody sees it), no car in a wall. Of 4,152 vehicles 6 still overlap another.

![A store's lot between two streets, and houses with their drives](phase-3f/lots.jpg)

**Things in things.** Bodies and people keep off marked places, drives and lanes. Poles, lamps and hydrants keep out of crossing roads, drives and walls, and wires run only between poles that are there. Fences leave drives and walks open. Trees keep off everything paved. School buses, ambulances, fire engines and playgrounds stand only where all of them fits.

**Behind buildings.** A soft window opens in roofs, walls and treetops before whoever is followed, and moves with them. Everyone else behind something shows through it faintly, only from close by. The mark over whoever is chosen sits just above their head, child or adult, upright or crawling. Rooms are still for the second pull request.

![One of the undead followed behind a house, seen through a window in its roof](phase-3f/behind-walls.jpg)

**People and undead.** The undead are paler and grayer, in dull, torn and dirty clothes, and lean, drag and lurch. The living stand upright in clearer colors, run when they flee and cower when they hide.

**Night and captions.** The moon lights roofs, heads and shoulders a little; streets without power stay much darker than lit ones. The news stands on dark glass that is as wide as the words.

**Lights tell the truth.** Windows, signs and porch lights are lit only where there is power (or a generator) and somebody up who does not hide. They are dark where people hide, where a group keeps its home dark, and where all are asleep, as the engine reckons what the undead can see. A street lamp goes with the power of the nearest building; those more than 60 m from any used to burn on through a power cut. Shops with power leave a light on, which the engine does not count.

What the undead see in the engine: people out of doors within 35 m by day and 12 m by night (less for the careful), and by night lit homes within 250 m and floodlights within 900 m. Buildings do not block their view of people, and street lamps do not help it.

**Roads out of the county.** The map is a rectangle about the county, and I-45 and the other ways out ended at the county's line, in a field. They are now drawn on to the edge of the map (`beyond.rs`). Only drawn: the run does not know of them, and who drives out is gone at the line.

### Films

`godot/proto/tools/film.sh DIR` makes thirteen MP4s from the running app and a manifest with seed, ticks, pace and commit. On GitHub the workflow `films` makes them when `godot/proto/films-wanted.txt` changes, or by hand once the workflow is on the default branch. Every frame is 1/30 s of play after the last, however long it took to draw, and no frame is made up between two. So they show the app's true timing at 30 frames a second, and say nothing about how fast the app is. "Fastest" in them is 45 ticks a second, which is what the phone reached. The five films of speeds show one crowd of the undead from the same moment, 3 s before it sets out. In the film of vehicles a line says where the camera changes cars.

### For the third pull request: the outbreak in the environment

Written down now, not built. Each should follow from what the run holds about the place, grow by steps, and stay where it happened:

| What one sees | What it would follow from |
|---|---|
| Cars left askew, doors open, some run into each other | Cars left behind and crashes (there already as vehicles, upright and whole) |
| Blood where somebody was bitten or fell, trails to where they went | Bites, deaths and those who turned, by place and age |
| Dropped bags, shoes, suitcases | Flights, departures of households, deaths on the way |
| Broken storefronts, doors off their hinges | Breached buildings (windows are drawn broken already) |
| Damaged fences, trampled yards | Crowds at a building for hours |
| Barricades, boards, blocked streets | Boarded homes, shelters and roadblocks |
| Litter and debris | Days since services stopped, looted stores |
| Smoke and fire | Fires, if the engine has them by then; else none |
| Overgrown lawns and lots | Weeks without anybody living there |
| Signs, painted messages, empty drives | Evacuations and shelters |
| Casings, piles of bodies, burnt patches | Fights with many dead in one place |

## Trying it

**Phone.** Install `zomsim-look-0.3.N.apk` from the newest `godot` run on this branch. New simulation, East Navarro.

**Desktop.** With Godot 4.6.3 and Rust: `godot/tools/build.sh lib`, then `godot --path godot res://proto/town.tscn`.

| | |
|---|---|
| Drag, pinch or wheel | Move and zoom |
| Tap | Open whoever or whatever is there. Follow is on their card |
| The day and hour | The counts, and Save |
| Below, left | Find someone, news |
| Below, middle | Slower, play or pause, faster: 4×, 12×, 1 min/s, 5 min/s, 30 min/s, fastest |
| Below, right | A quarter turn, to see what a house hides; back to the whole county |
| ··· then Developer | Frame times, Measure drawing, the size of the pixels |

## What is real and what is made up for the eye

| From the run | From the map, always the same | Only for looks |
|---|---|---|
| Everyone out of doors, what they do, bodies where they fell, who turned into whom | Where each building stands, its size and what it is (OpenStreetMap), roads, lake | Faces, hair and clothes: drawn from age, sex and job, and kept after turning |
| Cars, who drives them and whether they were left | | Walls, roofs, porches, fences, trees, fields, water towers, school buses, ambulances by the hospital |
| Power, homes with people in them, breached and boarded buildings, undead at doors | | Steps between one tick and the next, when somebody sets out, and small movements of those who stay |
| | | A building's exact outline, where the map's would stand in a road or in another building |

Nothing of it goes back to the engine. A run watched from the street, touched and followed ends with the same digest as one nobody looked at (`rust/sim-host/tests/proto.rs`, and the app's own checks, which also pass for the prototype).

## How it works

- **Low, flat geometry and hard pixels.** Buildings, streets and cars are a few boxes each, seen by a camera without perspective and drawn into a small picture (a third of the phone's pixels each way) that is shown enlarged. People and trees are flat pictures facing the camera. That gives pixel art that can be zoomed and turned without drawing each building by hand.
- **Squares.** Rust builds the county in squares off the main thread: 256 m ones with everything, 1 km ones with less for the town view.
- **Light.** One small picture from above holds every lamp and lit window; each surface looks its light up there. So a hundred lamps cost what one does. Shadows are the same shapes laid flat on the ground.
- **Original art.** `godot/proto/art/*.py` draws every surface, window, sign, plant and person. The reference boards are not in the repository or the app. The font is Barlow Condensed (OFL).

`rust/sim-host/src/proto` is the engine's side, `rust/sim-godot/src/proto.rs` the binding, `godot/proto` the rest. Of the 3E app only the seams changed: `main.gd` makes its parts through functions the prototype overrides.

## Measured

**On a desktop: 4 cores, no graphics card.** The frame times say nothing about a phone, since the processor does the drawing. What carries over is the work beside it. Window 1080 × 2400, medium pixels.

| | 3E app, East Navarro | Prototype, East Navarro | Prototype, all of Navarro |
|---|---|---|---|
| Preparing a frame, mean at the worst zoom | 0.6 ms | 4.4 ms | 7.6 ms |
| Draw calls at most | 150 | 299 | 290 |
| Memory at most | 394 MiB | 702 MiB | **1,049 MiB** |
| Ticks a second at Fastest | 51 to 62 | 60 to 64 | 4 to 12 |
| A square of town, built off the main thread | | 3 to 6 ms, 13 to 34 ms at worst | |

East Navarro was measured on day 4, all of Navarro from its first evening. The simulation runs as fast under the prototype as under the 3E app.

**On a phone: Pixel 7a, build 0.3.48**, East Navarro, catastrophic, seed 7587, by "Measure drawing" (2026-12-24):

| | |
|---|---|
| Frames a second, all 12 stages from street to county | 60 (mean 16.7 ms; 99 of 100 frames under 24.5 ms in the worst stage; longest single frame 144 ms) |
| Preparing a frame | 1.3 to 5.3 ms |
| Draw calls at most | 118 |
| Memory at most | 597 MiB, of it 112 MiB graphics |
| Ready to play | 0.6 s |
| Ticks a second at Fastest | 42 to 52 |
| Heat | no throttling |

The changes since then have been measured on a desktop only (a street in Kerens, the engine's part of a frame, before and after the refinement):

| | Before | After |
|---|---|---|
| Moving all in view, 4× to 5 min/s | 0.16 to 0.20 ms | 0.10 to 0.13 ms |
| The same at 30 min/s and at Fastest | 0.23 and 0.25 ms | 0.19 and 0.40 ms |
| Longest single frame of it | 1.9 ms | 2.2 ms (4.8 ms at 30 min/s) |
| Taking in a tick | 0.21 to 0.27 ms | 0.03 to 0.06 ms |
| A square of town, built off the main thread | 1.5 ms | 3.5 to 5 ms |

The faint figures behind walls are one more draw call from close by. 
**All of Navarro on the same phone, build 0.3.60**, catastrophic, seed 4298, day 2 to 3 (2026-12-24):

| | |
|---|---|
| Frames a second, all 12 stages | 60 (99 of 100 frames under 30.5 ms in the worst stage; longest single frame 150 ms) |
| Preparing a frame | 3.2 to 7.7 ms, 18.5 ms for 1 in 100 at worst |
| Memory at most | 942 MiB |
| Ready to play | 3.6 s |
| Ticks a second at Fastest | about 2 (440 to 700 ms each), 10 minutes a second |
| Heat | light, no throttling seen |

**Against the goals**

| | |
|---|---|
| 30 frames a second, better 60 | **Met on the phone: 60** in East Navarro and in all of Navarro |
| Under 1 GB | **Met on the phone** for East Navarro (597 MiB). **Met there for all of Navarro too** (942 MiB), with little to spare; a desktop with a software renderer took 1,049 MiB |
| Ready in under 15 s | **Met on the phone** (0.6 s, all of Navarro 3.6 s) |
| At least 10× real time | Met: every pace but the new 4×, which is there for watching a street |

## What I would judge it by, and what is missing

- **Works:** the storefronts at dusk, the town from above, the water tower and the pharmacy as landmarks from every distance, a crowd at a door.
- **A tick is five minutes.** Between two ticks people walk a route that is made up. At 12× that takes up to 25 seconds; at Fastest it is far quicker than anyone runs, and many ticks pass within one way. Street-level watching would gain most from finer movement in the engine.
- **Large roofs hide a lot.** Real footprints are big, and most of the story is indoors. Opening roofs is the second pull request.
- **Streets are emptier than on the boards.** The map's lots are far apart, and few people are out.
- **People are small** at neighborhood zoom, about 20 pixels. Undead differ by stance, step, pallor and blood, best seen from the street.
- **Houses are too large and too plain.** Half of them cover more than 260 m² on the map, sheds and barns included, so they look like halls, with long blank walls and roofs. Extra wings, porches and roof shapes would help; so would guessing which outlines are really two buildings.
- **Crowds in the open are spread evenly.** They have no knots, no front and no stragglers, since a tick only says that they are about there.
- **In the woods, trees cover whoever is under them.** Those who are followed are seen, the others only faintly from close by.
- **Where a building has more vehicles than places,** they stand in the lanes of the road before it, also on both sides.
- **A car at rest in a lane** can have somebody walk through it, since ways go around walls and not around cars.
- **Shops can face away from the main road,** and some have no room for a lot at all.
- **Field edges are stepped,** and single plowed squares lie among houses.
- **No smoke, fire, wrecks, blood on the ground or overgrowth.** That is the third.
- **No ordinary day to watch before the outbreak.** The run begins on its first evening, as in 3E.

## If this look is the one

Keep the squares, the light picture, the camera and the way art is made. Before Phase 4: smaller corners in the meshes and fewer kept squares for memory, lit windows and lamps worked out once a tick rather than each frame, and larger pixels or fewer lights only if later pull requests cost the phone its 60 frames.
