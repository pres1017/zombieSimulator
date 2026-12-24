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

**Following Justin Fisher, 76**, on the way to a store in Kerens with his partner, at 12 times real time.

![Three moments of an old man walking along a street](phase-3f/follow.jpg)

## After the first look on the phone

The first build (0.3.48) was judged on a Pixel 7a on 2026-12-24. What was wrong, and what was done (left before, right after; the same run, place and minute):

**Buildings stood in the road and in each other.** They were drawn where the map has them, and the map's outlines (made into rectangles) overlap. In East Navarro 308 pairs overlapped and 270 buildings reached into a road or its sidewalk. Now a building gives way by losing a strip or by moving a little, and none overlaps or stands in a road any more; a test holds that. About 490 of 6,316 lost more than a twentieth of their size, and about 50 moved by more than 8 m. That is only in the picture: the run still has them where the map does. In all of Navarro, about 3 pairs among 31,873 buildings still overlap.

![Church, store and hospital before and after](phase-3f/before-after-buildings.jpg)

**The undead went through walls and all stood alike.** They keep clear of walls now and walk around buildings. They had 8 pictures; now there are 34, in 11 manners: three gaits, four ways to stand about, four at a wall. Each keeps its own.

![A crowd around a house before and after](phase-3f/before-after-undead.jpg)

**Everyone stood still and then shot to the next place, like a swarm.** A tick is five minutes, in which someone can walk 400 m, and all of them set out at the tick and arrived with it. Now each sets out in their own time and goes no faster than legs do. A way that is too long for that is walked at both ends and the middle left out: they fade away and in. At the fast paces some ticks are passed over. On the street, the fastest hundredth of the undead went 17 to 85 m/s before, depending on the pace, and goes at most 2.7 m/s now. There is a slower pace, 4×.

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

The changes since then have been measured on a desktop only: moving everyone in view costs the same as before (0.1 to 0.4 ms). All of Navarro has not been measured on a phone.

**Against the goals**

| | |
|---|---|
| 30 frames a second, better 60 | **Met on the phone: 60** in East Navarro |
| Under 1 GB | **Met on the phone** for East Navarro (597 MiB). **Missed for all of Navarro** on a desktop (1,049 MiB, with a software renderer) |
| Ready in under 15 s | **Met on the phone** (0.6 s) |
| At least 10× real time | Met: every pace but the new 4×, which is there for watching a street |

## What I would judge it by, and what is missing

- **Works:** the storefronts at dusk, the town from above, the water tower and the pharmacy as landmarks from every distance, a crowd at a door.
- **A tick is five minutes.** Between two ticks people walk a route that is made up. At 12× that takes up to 25 seconds, at the fast paces the middle of it is left out, and whoever arrived by car is out of sight until they step out. Street-level watching would gain most from finer movement in the engine.
- **Large roofs hide a lot.** Real footprints are big, and most of the story is indoors. Opening roofs is the second pull request.
- **Streets are emptier than on the boards.** The map's lots are far apart, and few people are out.
- **People are small** at neighborhood zoom, about 20 pixels. Undead differ by stance, step, pallor and blood, best seen from the street.
- **Houses are too large and too plain.** Half of them cover more than 260 m² on the map, sheds and barns included, so they look like halls, with long blank walls and roofs. Extra wings, porches and roof shapes would help; so would guessing which outlines are really two buildings.
- **Crowds in the open are spread evenly.** They have no knots, no front and no stragglers, since a tick only says that they are about there.
- **In the woods, trees cover whoever is under them.** They could thin out over a crowd or over whoever is followed.
- **Shops can face away from the main road,** and where a front is not parallel to its street a wedge of paving is left.
- **Field edges are stepped,** and single plowed squares lie among houses.
- **No smoke, fire, wrecks, blood on the ground or overgrowth.** That is the third.
- **No ordinary day to watch before the outbreak.** The run begins on its first evening, as in 3E.

## If this look is the one

Keep the squares, the light picture, the camera and the way art is made. Before Phase 4: smaller corners in the meshes and fewer kept squares for memory, lit windows and lamps worked out once a tick rather than each frame, and larger pixels or fewer lights only if later pull requests cost the phone its 60 frames.
