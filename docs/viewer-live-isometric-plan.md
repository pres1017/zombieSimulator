# Plan: a live viewer with an isometric close-up (and terrain)

This plan is written for an agent who has not seen the conversation that
produced it. It says what exists today, what to build, in what order, where in
the code, and how to tell each step is done.

## Goals

1. **Watch a run while it is still running.** Today the viewer only opens a run
   after it has finished. Full Navarro takes about 35 minutes for 100 days, so
   you wait that long before seeing anything. The viewer should open a run as
   soon as it starts and keep up as new data arrives.
2. **An isometric close-up.** Zoomed out, the map stays as it is: a flat,
   top-down activity view (dots, hordes, sound rings). Zoomed in past a
   threshold, the view tilts smoothly into an isometric (2.5D) view with
   buildings raised by floor count and people and the undead as small upright
   figures.
3. **Terrain.** Show elevation, as hill shading on the flat map and as raised
   ground in the isometric view, from free elevation data.

No change in this plan may change what a simulation run does. The event log of
a given seed must stay identical (see "Checking the simulation is unchanged").

## What exists today

### The run's output folder (`runs/<run>/` or wherever `-o` points)

| File | Written | Contents |
|---|---|---|
| `world.json`, `world.npz` | at the start | the map: buildings, roads, water grid, towns |
| `people.jsonl.gz` | at the start (`Sim._write_people`, `zombiesim/sim.py`) | everyone's name, age, job, stats, traits |
| `frames/day_NNN.npz` | once per sim day (`Snapshots.flush`, `zombiesim/events.py`) | positions and states every `snapshot_every_ticks` (5 sim minutes by default), with walking-path corners between frames |
| `events.jsonl.gz` | continuously, but buffered (`EventLog`, `zombiesim/events.py`): 4,096 events at a time, gzip level 1, one gzip stream for the whole run (a branched run appends a second gzip member) | every event, one JSON object a line |
| `summary.json` | only at the end (`Sim.finish`, `zombiesim/sim.py` ~line 2281) | seed, population, ticks, survival curve, counters, timing (`tick_minutes`, `start_hour`, `snapshot_every`, `ticks_per_day`), etc. |
| `lives.jsonl.gz` | only at the end (`Sim.finish`) | per-person life summaries |
| `checkpoints/day_NNN.pkl.gz` | optional | saved sim state for branching |

The sim's step loop is `Sim.run` / `Sim.step` (`zombiesim/sim.py` ~line 266).
`self.snap.maybe(self)` is called each tick (~line 319); `Snapshots.maybe`
writes a frame every `every` ticks and flushes the day's file when the day
changes. `EventLog.flush()` exists and is already called when a checkpoint is
saved.

### The viewer (`zombiesim/viewer/`)

- `server.py`: a small local HTTP server, started by
  `python -m zombiesim view <run_dir>` (`cmd_view` in `zombiesim/cli.py`).
  Class `Run` loads `world.json`, `summary.json` (it fails without it) and
  `world.npz`. The first time a run is opened, `build_db()` reads the whole
  `events.jsonl.gz` into a SQLite index (`viewer.db`) with tables `ev`, `evp`
  (event-person), `people`, `lives`, `zmap` (zombie to former person).
  `_db_ok()` rebuilds the index if the log is newer than the database.
  `frame_days` is read once, at open. Endpoints (see the docstring at the top of
  `server.py`): `/api/meta`, `/api/roads.bin`, `/api/buildings.bin`,
  `/api/water.bin`, `/api/polys.bin`, `/api/day/<d>`, `/api/events?t0=&t1=`,
  `/api/person/<id>`, `/api/building/<b>`, `/api/zombie/<z>`, `/api/search`,
  `/api/top` (runs the story miner, `mine_run`, over the finished run).
  `meta_json()` builds `/api/meta`, mostly from `summary.json`.
- `static/app.js` (about 1,400 lines, no libraries): draws with the plain HTML
  canvas 2D API. Key pieces:
  - state object `S` (line ~6): `tick`, `maxTick`, `playing`, `speed`, view.
  - world-to-screen transforms `sx`, `sy`, and inverses `wx`, `wy` (~line 265),
    `zoomAt`, `fitView`.
  - `drawBase()` (~line 388): roads, water, fields, building shapes, drawn once
    to an offscreen canvas `S.base` and reused until the view changes.
  - `render()` (~line 574): draws the base, then live building states, lights,
    hordes, people, the undead, sounds, selection, the followed person.
  - `loop()` (~line 871): advances `S.tick` by `S.speed` sim-hours per real
    second (`S.tick + S.speed * (60 / dtMin()) * dt`), clamped to `S.maxTick`.
  - `loadDay(d)` fetches `/api/day/<d>`; `applyFrame` rolls frames forward.
  - `bShape(g, i)` draws a building from its real outline (`polys.bin`, maps
    built from OpenStreetMap) or a rectangle along its road (`layout.py`, the
    synthetic county).
- `static/index.html`: the page; playback speeds are `<option>`s with values in
  sim-hours per real second: 5 min/s (0.0833), 15 min/s (0.25, default),
  1 h/s, 4 h/s, 12 h/s, 1 day/s.
- `layout.py`: footprints for the synthetic county (which has no real
  outlines).

Buildings already carry a floor count (`b_floors` in `world.npz`, sent in
`/api/buildings.bin` as column 3). Building types are in `B_NAMES`
(`zombiesim/constants.py`).

### Maps

- `maps/navarro/`: Navarro County, Texas, about 57,200 people, built from
  OpenStreetMap by `python -m zombiesim build-map ...` (`zombiesim/osm_build.py`,
  downloads via `zombiesim/osm_fetch.py` with a local cache).
- `maps/navarro_east/` with `configs/navarro_east.yaml`: "East Navarro", a
  28 x 28 km corner of Navarro around Kerens, about 8,900 people, cut by
  `python -m zombiesim crop-map` (`zombiesim/crop.py`). Use it for quick tests:
  100 days take about 5 minutes.
- `osm_build.Projector`: equirectangular projection, metres from the county's
  south-west corner plus an 800 m margin. The projection's parameters are not
  saved in `world.json` today.
- The water grid is 50 m cells (`water_cell` in `world.json`, `water` in
  `world.npz`); `crop.py` cuts it with whole cells so grids line up.

### How fast data arrives (measured in a Linux cloud container; your machine will differ)

| | Real seconds per sim day | Sim minutes per real second |
|---|---|---|
| Full Navarro, average over 100 days | ~21 | ~70 |
| Full Navarro, busiest days (around days 20-23) | ~47 | ~30 |
| East Navarro, average | ~3 | ~480 |
| Playback at 15 min/s | 96 | 15 |
| Playback at 5 min/s | 288 | 5 |

So at 5 and 15 min/s the run produces data faster than you can watch it,
even on Navarro's busiest days. The faster settings (1 h/s and up) can
outrun it. Measure on the real machine in step 1.

## Order of work

1. Live data from the sim (small, no change to results).
2. Live viewer: open a running run, grow the timeline, a "live" mode and a speed cap.
3. Terrain data in the map builder, and hill shading on the flat map.
4. Isometric close-up: the tilt.
5. Isometric: buildings with height.
6. Isometric: people and the undead as figures.
7. Isometric: clicking, following, labels, speed checks; terrain under the isometric view.
8. Decide whether the drawing should move to WebGL (deck.gl or three.js).

Steps 1-2 are useful on their own and should be done first. Step 3 needs the
map rebuilt from OpenStreetMap (on this machine; the downloads are cached
here). Steps 4-7 are the largest part. Commit after each step with tests passing.

---

## Step 1. Live data from the sim

**Goal:** everything the viewer needs exists on disk, readable, within about a
sim hour of it happening, while the run continues.

1. **A progress file.** Write `progress.json` in the run folder at the start of
   the run and update it every sim hour (or every frame flush, see 3). Contents:
   everything `meta_json()` reads from `summary.json` that is known mid-run:
   `seed`, `population`, `tick_minutes`, `start_hour`, `snapshot_every`,
   `ticks_per_day`, `frame_format`, `sound_kinds`, `patient_zero`,
   `power_fail_day` / `water_fail_day` if already known, `utilities` if
   available, plus `tick` (how far the run has got), `ticks` (the planned end),
   `curve` so far, `counters` so far, `running: true`, and a wall-clock
   timestamp. At the end, write it once more with `running: false` (and
   `summary.json` as today). Look at `Sim.finish` for how each field is
   computed; factor that into a function both can use.
   - Write it atomically: write `progress.json.tmp`, then `os.replace`. On
     Windows `os.replace` fails if another process has the target open; the
     server must read it and close it at once, and the writer should retry a
     few times on `PermissionError`.
2. **The event log in readable pieces.** A reader cannot safely read the end of
   a gzip stream that is still being written. Change `EventLog` so that each sim
   hour (or each frame flush) it writes out its buffer, closes the gzip member,
   and starts a new member in the same file (gzip files may hold any number of
   members, read back as one stream; branched runs already append members).
   Simplest: `self._f.close()` then reopen with `gzip.open(path, "at", ...)`.
   Record each completed member in `events.idx` (one line per member:
   compressed byte offset where it starts, its length, first and last tick,
   number of events), appended and flushed after the member is closed.
   - The decompressed content must not change. Only the compressed bytes do.
   - Keep the cost low: one close and reopen per sim hour is cheap; per tick is
     not.
3. **Frames every sim hour.** Today a day's frames are only written when the
   day ends, so the newest data can be up to a day behind (about 20-50 s on
   Navarro). Make `Snapshots` also write the current day's file every sim hour:
   write `day_NNN.npz.tmp` with everything buffered so far for that day, then
   `os.replace` to `day_NNN.npz` (keep the buffer; the day's file is rewritten,
   larger, each hour, and written finally when the day ends as now). Cost:
   rewriting up to 24 times a day; measure it, and if it is more than a few
   percent of run time, write each hour as its own part file
   (`day_NNN_hHH.npz`) and have the server merge parts instead.
   - Windows: the server must load the whole file and close it before the next
     rewrite (`np.load` returns a lazy `NpzFile`; copy the arrays out and close
     it, or read the bytes into memory first).
4. **Hourly hook.** Call the three writers from one place in `Sim.step`, once
   per sim hour, after `self.snap.maybe(self)`. Optional: a config switch
   `run.live_every_ticks` (default 12 = one hour at 5-minute ticks; 0 turns it
   off).

**Done when:**
- A full run's decompressed event log is identical to before (see "Checking
  the simulation is unchanged") and `summary.json` is unchanged.
- While a run is going, `progress.json` updates every sim hour, every member
  listed in `events.idx` decompresses on its own, and the current day's
  `frames/day_NNN.npz` loads.
- Run time goes up by no more than a few percent (time East Navarro, 100 days,
  before and after).
- A test in `tests/test_core.py`: run the small test county for a day with
  output, then check `progress.json`, `events.idx` (offsets valid, members
  decompress, ticks increasing) and frames.

## Step 2. Live viewer

**Goal:** `python -m zombiesim view <run_dir>` works on a run that is still
going, and keeps up.

Server (`zombiesim/viewer/server.py`):

1. `Run.__init__`: if `summary.json` is missing but `progress.json` exists,
   open the run in live mode, using `progress.json` for what `summary.json`
   gave. `meta_json()` adds `live: true/false`, `tick` (the newest tick with
   data on disk: the lower of the progress tick and the newest frame) and
   `running`.
2. **Indexing as it comes in.** Instead of `build_db()` reading the whole log
   once, keep the number of `events.idx` members already indexed (store it in
   the `info` table). A background thread (or each `/api/meta` request, at most
   every couple of seconds) reads new lines of `events.idx`, seeks to each new
   member's offset, decompresses just that member (`zlib.decompressobj(31)`
   over the member's bytes), and inserts its events into `ev`, `evp`, `zmap`
   the same way `build_db()` does. Reuse that code: split `build_db()` into
   "create tables" and "index these lines". Keep `_db_ok()` working for
   finished runs; for live runs, the database is never "stale", only behind.
   - `events?t0=&t1=` and `person/<id>` then return what has been indexed so
     far.
   - SQLite: one writer thread, readers on other threads; use WAL mode
     (`PRAGMA journal_mode=WAL`) for the live database.
3. **Frames.** Re-scan `frames/` on each `/api/meta` (cheap). The day cache
   (`_day_cache`) must not keep the current day forever: if the file's
   modification time changed, reload it.
4. **People.** `people.jsonl.gz` exists from the start; load it as today.
   `lives` comes only at the end: in live mode, `/api/person/<id>` should work
   without a `lives` row (show what the events give), and the `lives` table is
   filled once `lives.jsonl.gz` appears.
5. **Story panels.** `/api/top` runs the story miner over the whole run. In
   live mode, run it over what exists so far, at most every few minutes, in
   the background, and mark the result "so far". If the miner cannot run on a
   partial run (check `mine_run` in `zombiesim/miner.py`: it reads
   `summary.json` and `lives.jsonl.gz`), return an empty list with a message
   until the run ends, rather than crash.
6. When the run finishes (`progress.json` says `running: false` and
   `summary.json` exists), switch to normal mode: index the last members, load
   `lives`, and rebuild nothing else.

Page (`zombiesim/viewer/static/app.js`, `index.html`):

1. Poll `/api/meta` every 2 seconds while `live` is true. Update `S.maxTick`
   from `tick`, and the timeline's end. Stop polling when `live` becomes false.
2. **Measure the arrival rate:** sim minutes of new data per real second,
   smoothed over the last minute of polls.
3. **A "live" button** that jumps to the newest data and keeps playback there.
   When playing in live mode, the playhead stays a small margin (for example 30
   sim minutes) behind the newest tick, so there is always a frame to move
   towards.
4. **Speed cap near the edge.** When the playhead is within one sim day of the
   newest data, cap the effective speed at 80% of the measured arrival rate (but
   never below 5 min/s), so it never runs into the end and stalls. Show the cap
   ("live: 15 min/s") next to the speed menu. Far behind the edge, any speed
   works as now. If the playhead catches up anyway, pause and resume
   automatically when the next data comes in, rather than stopping.
5. Show a small "LIVE" badge while following the newest data, and "the run is
   at day N" while further back.

**Done when:**
- Starting `run` in one terminal and `view` in another a few seconds later
  shows day 1 within a sim hour of the run reaching it, and the timeline grows.
- At 15 min/s, live mode follows full Navarro for a whole run without stalling.
- Clicking a person mid-run shows their life so far; after the run ends it
  shows the full life as today.
- A finished run opens and behaves exactly as before.
- Tests: the server's incremental indexing gives the same `ev` rows as a full
  `build_db()` on the same finished run (index a finished run member by member
  and compare).

## Step 3. Terrain

**Goal:** an elevation grid for every map, shown as hill shading.

1. **Data.** Two free sources; either works:
   - AWS Terrain Tiles (open data): PNG tiles in the "terrarium" encoding at
     `https://s3.amazonaws.com/elevation-tiles-prod/terrarium/{z}/{x}/{y}.png`,
     elevation in metres = `R * 256 + G + B / 256 - 32768`. Zoom 13 is about
     19 m a pixel at this latitude, plenty for a 50 m grid. Needs a PNG decoder
     (Pillow); add it as an optional dependency, used only by `build-map`.
   - USGS 3DEP (US only, 10-30 m): more accurate, but comes as GeoTIFF, which
     needs heavier libraries. Use it only if the tiles look wrong.
2. **Builder.** In `osm_build.py`, after the water grid is made (~line 239,
   `cell = 50.0`), fetch the tiles covering the county's box (cache them next
   to the OpenStreetMap cache, as `osm_fetch.py` does), convert each grid
   cell's centre to latitude and longitude with the `Projector` (invert
   `xy()`), sample the elevation, and save it as `elev` (float32, metres, same
   shape as `water`) in `world.npz`. Also save the projection's parameters
   (`minlat`, `minlon`, `lat0`, `kx`, `ky`, `margin`) in `world.json` so later
   tools can place things.
3. **Cropping.** In `crop.py`, cut `elev` exactly as `water` is cut (~line
   136), and shift the saved projection margin to match the new origin.
4. **Rebuild the maps** (this machine has the OpenStreetMap cache):
   ```
   python -m zombiesim build-map --county "Navarro County" --state Texas --seat Corsicana --population 57200 --out maps/navarro
   python -m zombiesim crop-map --map maps/navarro --box 48000,16000,76000,44000 --name "East Navarro" --seat Kerens --out maps/navarro_east
   ```
   Then set `county.population` in `configs/navarro_east.yaml` from the new
   `maps/navarro_east/build_report.md`. The rebuild also picks up an earlier
   map-builder fix (rivers one cell wide and never under mapped buildings), so
   runs on the rebuilt maps will not match older runs exactly. That is expected;
   note it in the commit.
5. **Viewer.** Serve `elev` as `/api/elev.bin` (float32 grid, like
   `water.bin`); `meta_json()` adds `has_elev`. In `drawBase()`, draw a hill
   shade under everything: light from the north-west, shade = dot product of
   the light direction with the surface normal from neighbouring cells, with
   vertical exaggeration (Navarro is mostly flat prairie, about 100 m between
   its highest and lowest ground, so start at 4x and make it a setting).
   Draw it once into an offscreen canvas at grid resolution and scale it up
   with smoothing. A toggle in the layers menu.
6. The simulation does not use elevation in this plan. (Later ideas: sight
   lines and sound blocked by ridges, low ground flooding, slower walking
   uphill. Separate work.)

**Done when:** both maps have `elev`; the Richland-Chambers reservoir basin
and the creek valleys show in the shading; `tests/test_osm_build.py` checks
that a built and a cropped map carry `elev` of the right shape (use the fake
county the tests already build, with a fake elevation source, so tests need no
network).

## Step 4. Isometric: the tilt

**Goal:** zooming in past a threshold tilts the view smoothly from top-down to
isometric; zooming out tilts back.

1. **One projection for everything.** Today `sx(x)`, `sy(y)` map world metres
   to screen pixels. Replace them with a projection that takes `(x, y, z)`
   (z = height in metres, 0 for the ground) and a tilt parameter `k` from 0
   (top-down, exactly as today) to 1 (isometric):
   - rotate the world by `45 * k` degrees about the view centre,
   - squash the vertical axis by `1 - 0.5 * k` (isometric is a 2:1 ratio),
   - lift by `z * k * scale * zScale` on screen.
   Keep `wx`, `wy` as the exact inverse for the ground plane (z = 0), so
   panning and zooming still work at any tilt.
2. **When to tilt.** Map the zoom scale `S.view.s` (pixels per metre) to `k`:
   0 below a threshold (start with 1.5 px/m, about where single houses become
   readable), rising to 1 over the next 2x of zoom. Animate `k` toward its
   target over about 300 ms so it does not jump. A setting or key to force
   top-down or isometric.
3. **Ground layers.** Roads, water, fields and hill shading are on the ground;
   with the projection above they draw correctly at any tilt. `drawBase()`
   caches to an offscreen canvas keyed on the view; include `k` (rounded) in
   the key, and only rebuild when the view settles, not every animation frame,
   if it is slow.
4. Everything else (dots, hordes, sounds) keeps drawing on the ground, through
   the same projection.

**Done when:** the zoomed-out view is pixel-for-pixel what it is today
(compare screenshots); zooming in on Kerens tilts smoothly and back; panning
and zoom-to-cursor feel the same at any tilt.

## Step 5. Isometric: buildings with height

1. **Walls and roofs.** For each building on screen (cull to the view first),
   when `k > 0`: height = floors x 3.5 m (sheds and bunkers low or flat). Draw
   the outline (real polygon or the layout rectangle) as the roof at that
   height, and walls as quads between ground and roof for the edges facing the
   viewer (edges whose outward normal points toward the screen bottom after
   rotation). Shade walls by facing (two tones) and colour roofs by building
   type, as the flat map does.
2. **Drawing order.** Painter's algorithm: sort visible buildings by depth
   (the projected y of their footprint's nearest point to the viewer), far to
   near, and draw people and the undead in the same sorted pass so a figure
   behind a building is hidden by it. Overlapping or very irregular outlines
   (L-shapes, big warehouses) can sort wrongly; accept small errors, or split
   long buildings into pieces for sorting.
3. **Building states.** Carry over what the flat view shows: barricade level,
   breached, the undead inside, lit windows at night (draw window dots on walls
   when lit), occupancy.
4. **Seeing inside.** When a building is selected or a followed person is in
   it, draw it with the roof cut away (walls only, at partial height) and its
   occupants by floor. The sim knows only the building and floor, not where in
   the room, so lay the figures out in a small grid on that floor.
5. **Speed.** Close in, a few hundred buildings are visible. Cache each
   building's projected shape and only recompute when the view changes.

**Done when:** a close-up of Corsicana's centre looks like a town; sorting
errors are rare and small; frame rate stays smooth (aim for 60 fps, accept 30)
while panning on Navarro.

## Step 6. Isometric: people and the undead

1. Draw each person and zombie outdoors as a small upright figure (a capsule
   or simple pictogram, about 1.7 m tall), standing at its ground position:
   people in one colour, the undead in another, special infected (brutes,
   howlers, lurkers, runners) marked, the selected or followed person
   highlighted.
2. **Walking.** Positions move every 5 sim minutes, with corners between
   (`bendsAt`, `alongPath` in `app.js`). Close up, sliding figures look stiff:
   alternate two poses while a figure is moving (by distance walked, not by
   time), and face them in the direction of travel.
3. **Hordes.** The flat view draws hordes as heat patches (`drawHordes`). Keep
   that up to mid-zoom; past it, draw the individual undead.
4. **Vehicles.** People driving are drawn as a car shape on the road.

**Done when:** following one person close up at 5 min/s reads as watching
them walk, take cover and fight.

## Step 7. Isometric: usability, terrain, checks

1. **Clicking.** Hit-testing for people, zombies and buildings must use the
   projection: test figures and buildings in front-to-back order against their
   projected shapes; the ground point under the cursor comes from `wx`, `wy`.
2. **Following.** The follow camera keeps the person centred at any tilt.
3. **Labels and rings.** Town and place labels, sound rings and selection
   rings stay readable and on the ground under the tilt.
4. **Terrain in isometric.** Raise the ground by elevation (same exaggeration
   setting): sample `elev` under every building, figure and road vertex and add
   it to z. Draw the ground itself as the hill-shaded grid, lifted per cell
   (or leave the ground flat and only lift the shading, if lifting looks
   messy on flat counties).
5. **Speed.** Check full Navarro at its busiest (around day 20) in both views,
   live and replay. Profile `render()` if the frame rate drops.
6. **Live plus isometric.** Live mode and the speed cap from step 2 work the
   same at any tilt.

## Step 8. Decide on WebGL

If the canvas cannot keep a smooth frame rate close in, or when a phone viewer
is needed, move the drawing to WebGL. Options: deck.gl (made for map data with
extruded polygons and many moving points; smooth camera tilt built in) or
three.js (more control over the look). The projection, layers and state from
steps 4-7 carry over; only the drawing code changes. Not needed for a game
engine: Unity or Godot exports would bring a separate toolchain, large
downloads, and a poor fit with the Python server.

### Decision (December 2026): stay on the canvas

Steps 1-7 are built (commits e06052f, 04a7296, 9066eba). Measured on full
Navarro at day 20 (57,200 people, 31,873 buildings), in the browser pane, the
median time to draw a frame:

| view                                     | still   | panning |
|------------------------------------------|---------|---------|
| county, flat                             | 8.6 ms  | 13.8 ms |
| town (0.3 px/m), flat                    | 6.1 ms  | 27.7 ms |
| Corsicana close in (3 px/m), flat        | 2.2 ms  | 8.3 ms  |
| Corsicana close in, tilted (151 items)   | 2.6 ms  | 8.7 ms  |
| town scale tilted, "3D+" (~2,900 items)  | 11-13 ms| 25 ms   |

The tilt costs almost nothing over the flat view, and every view stays inside
a 30 fps frame (most inside 60). The slow cases are the same in both views:
redrawing the ground canvas every frame while panning. So WebGL is not needed
now. The cheaper fixes come first if panning ever needs to be smoother: draw
the ground canvas with a margin and only redraw it when a pan leaves the
margin; draw it in a worker (OffscreenCanvas).

Revisit WebGL (deck.gl first) for: a phone viewer; lifting the ground and
everything on it by the terrain (meshes, not a flat shaded image); counties
several times Navarro's size; or drawing tens of thousands of figures at once.

What differs from the plan above:
- A storey is 3.2 m (as sight.py counts it) plus 1 m of roof, not 3.5 m.
- The tilt eases over about 120 ms, not 300; the ground canvas is redrawn
  while it does (fast enough, see above).
- The ground stays flat with the hill shading on it (step 7.4's fallback):
  Navarro's ground varies by about 100 m over 30 km, so lifting would show
  almost nothing at street level.
- Picking uses what the last frame drew (figures, cars, building walls and
  roofs, the people inside a cut-away building), nearest first.
- Up close, labels and captions are drawn upright on the screen at their
  projected points; the followed person and their name are drawn over the
  buildings, the person as a faint figure.

---

## Checking the simulation is unchanged

Steps 1 and 3 touch the sim's output code. The sim's results must not change.

1. Before any change, on the current code:
   ```
   python -m zombiesim run -c configs/navarro_east.yaml --seed 2 --days 12 --no-mine -o runs/check_before
   ```
2. After the change, the same with `-o runs/check_after`.
3. Compare the decompressed event logs (they must be identical; the
   compressed bytes will differ once the log is written in pieces):
   ```
   python -c "import gzip,hashlib,sys; [print(p, hashlib.md5(gzip.open(p,'rb').read()).hexdigest()) for p in sys.argv[1:]]" runs/check_before/events.jsonl.gz runs/check_after/events.jsonl.gz
   ```
   Compare `summary.json` too (ignoring `elapsed_s`).

Step 3 (map rebuild) changes the maps, so runs on the new maps differ from
before by design. Do the check above for step 3's code change on the *old*
maps before rebuilding them.

## Testing and conventions

- Tests: `python -m pytest -q tests` (about a minute). Add tests with each step
  as described.
- Quick runs and sweeps: use East Navarro (`-c configs/navarro_east.yaml`).
  Confirm anything performance-related on full Navarro.
- The viewer can be checked headless with Playwright (screenshots, frame rate):
  load the page, play, zoom in, take screenshots at each step.
- Python, YAML and docs files in this repo use Windows (CRLF) line endings;
  keep them that way when editing. `configs/navarro_east.yaml` is LF.
- Keep each step behind its own switch where it touches the sim
  (`run.live_every_ticks: 0` turns live writing off).
