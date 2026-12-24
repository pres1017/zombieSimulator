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

**Following Isabel Levy, 17**, on foot with her family through Kerens at 12 times real time.

![Three moments of a family walking along a street](phase-3f/follow.jpg)

## Trying it

**Phone.** Install `zomsim-look-0.3.N.apk` from the newest `godot` run on this branch. New simulation, East Navarro.

**Desktop.** With Godot 4.6.3 and Rust: `godot/tools/build.sh lib`, then `godot --path godot res://proto/town.tscn`.

| | |
|---|---|
| Drag, pinch or wheel | Move and zoom |
| Tap | Open whoever or whatever is there. Follow is on their card |
| The day and hour | The counts, and Save |
| Below, left | Find someone, news |
| Below, middle | Slower, play or pause, faster: 12×, 1 min/s, 5 min/s, 30 min/s, fastest |
| Below, right | A quarter turn, to see what a house hides; back to the whole county |
| ··· then Developer | Frame times, Measure drawing, the size of the pixels |

## What is real and what is made up for the eye

| From the run | From the map, always the same | Only for looks |
|---|---|---|
| Everyone out of doors, what they do, bodies where they fell, who turned into whom | Where each building stands, its size and what it is (OpenStreetMap), roads, lake | Faces, hair and clothes: drawn from age, sex and job, and kept after turning |
| Cars, who drives them and whether they were left | | Walls, roofs, porches, fences, trees, fields, water towers, school buses, ambulances by the hospital |
| Power, homes with people in them, breached and boarded buildings, undead at doors | | Steps between one tick and the next, and small movements of those who stand still |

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

**On a phone: not measured yet.** An emulator runs it on GitHub: it starts, plays and draws at all six closenesses without errors. That emulator has no graphics card and translates the phone's code, so its frame times mean nothing (about 1 to 6 frames a second). Its memory is a warning, though: 960 MiB when measuring began and 1,083 MiB at the end, against 300 MiB for the 3E app, which ran there without translation. On the Pixel 7a, *Measure drawing* gives frame times at six closenesses and copies them.

**Against the goals**

| | |
|---|---|
| 30 frames a second, better 60 | Open until the phone has been measured |
| Under 1 GB | Met on a desktop for East Navarro, **missed for all of Navarro** (1,049 MiB) **and on the emulator** (1,083 MiB). All three include a software renderer. Open on the phone |
| Ready in under 15 s | Met on a desktop. Open on the phone |
| At least 10× real time | Met: the slowest pace is 12× |

## What I would judge it by, and what is missing

- **Works:** the storefronts at dusk, the town from above, the water tower and the pharmacy as landmarks from every distance, a crowd at a door.
- **A tick is five minutes.** Between two ticks people walk a route that is made up. At 12× that takes 25 seconds, and whoever arrived by car is out of sight until they step out. Street-level watching would gain most from finer movement in the engine.
- **Large roofs hide a lot.** Real footprints are big, and most of the story is indoors. Opening roofs is the second pull request.
- **Streets are emptier than on the boards.** The map's lots are far apart, and few people are out. Buildings that touch on the map cut into each other.
- **People are small** at neighborhood zoom, about 20 pixels. Undead differ by stance, step, pallor and blood, best seen from the street.
- **No smoke, fire, wrecks, blood on the ground or overgrowth.** That is the third.
- **No ordinary day to watch before the outbreak.** The run begins on its first evening, as in 3E.

## If this look is the one

Keep the squares, the light picture, the camera and the way art is made. Before Phase 4: smaller corners in the meshes and fewer kept squares for memory, lit windows and lamps worked out once a tick rather than each frame, and measurements from the phone to set the size of the pixels.
