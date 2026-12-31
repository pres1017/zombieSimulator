# zomSim

A zombie outbreak in one Texas county, played by everybody who lives there. Each of them has a name, a family, a job and only what they have seen or been told to go by. Nobody scripts what happens. You watch, follow somebody, and find out what became of them.

![A resident's file, the map, the log and the view of the county](docs/phase-5a/views.jpg)

*The app on a phone. On the left the look of Phase 4, then the four views of Phase 5.*

The engine is written in Rust, the app in Godot, for Android and the desktop. **The same version, county, settings and seed always give the same run**, whether anybody watches, and whether it was saved and opened again in between.

## Install it on a phone

GitHub builds the app on every push to a working branch. Open a finished [godot run](https://github.com/pres1017/zombieSimulator/actions/workflows/godot.yml?query=event%3Apush) and download one of these at its bottom (kept for 14 days, Android 7 or later):

| File | What it is |
|---|---|
| `zomsim-look-0.3.N.apk` | The county as a place, with streets, rooms, people and sound. **This is the one being worked on** |
| `zomsim-0.2.N.apk` | The first app, which shows the county as a map |

Both can be installed side by side. They ask for no permissions and never use the internet. Uninstalling one deletes its runs.

## Build it

You need [Rust](https://rustup.rs) (stable) and [Godot 4.6.3](https://github.com/godotengine/godot/releases/tag/4.6.3-stable). The scripts are for Linux.

```bash
export GODOT=/path/to/godot
godot/tools/build.sh lib                     # the engine, as a library for Godot
$GODOT --headless --path godot --import      # once, and after pictures change
$GODOT --path godot res://proto/town.tscn    # the county as a place
$GODOT --path godot                          # the map app
```

`godot/tools/build.sh desktop` makes a Linux program of the map app, and `look` or `android` an APK. These also need Godot's export templates, and the APKs the Android SDK, an NDK, a JDK 17 and Python 3 ([details](docs/engine-phase3-e.md#building-it)).

## Run the engine without the app

`zsim` plays a run in a folder of its own and saves as it goes. A tick is five minutes, so a day is 288.

```bash
(cd rust && cargo build --locked --release)
zsim=rust/target/release/zsim

$zsim run runs/a --new --config configs/small.yaml --set run.seed=3 --severity severe --ticks 288
$zsim run runs/a --ticks 288                 # a day more
$zsim saves runs/a
$zsim history runs/a person 12               # somebody's life so far, by number or "First Last"
$zsim history runs/a household 12            # when the family was apart, and what became of them
$zsim export runs/a runs/a-export            # for the old desktop viewer, see below
```

**Counties** (`configs/`)

| File | County | People |
|---|---|---|
| `small.yaml` | Little Tallis, made up. The quickest to try something on | 10,000 |
| `navarro_east.yaml` | East Navarro, a real corner of Navarro County around Kerens | 8,922 |
| `navarro.yaml` | All of Navarro County with Corsicana. Slow on a phone | 57,200 |

**How bad it is** (`--severity`): `contained`, `hard_won`, `severe` or `catastrophic`. [What each one means](docs/outbreak-severity.md).

**How it begins** (`--set run.origin=...`): `emergency_room`, `closed_doors`, `one_shift`, `county_line`, `patient_zero`, or `surprise` for one of them that you are not told. [About the beginnings](docs/phase-4c.md).

Any other setting can be changed the same way, with `--set section.key=value`. They are all in [`defaults.yaml`](rust/sim-core/assets/defaults.yaml), except for the few that Rust sets differently at the top of [`config.rs`](rust/sim-core/src/init/config.rs).

## How it works

Every five minutes of the county's life:

1. **The world**: weather, power, water, broadcasts, the authorities.
2. **Sound and light** spread from engines, shots, voices and lit windows.
3. **The undead** go after what they see, hear and remember.
4. **The living** notice, talk, decide and move. They act on what they know, which may be wrong or out of date.
5. **Encounters** are fought out, and then come wounds, hunger, trust and grief.

Everything of note goes into a history. The app's stories, a person's file and the closing report are all told from it, so what you read did happen in the run.

| Folder | What is in it |
|---|---|
| `rust/sim-core` | The engine: people, the undead, the tick, saves and history |
| `rust/sim-cli` | `zsim`, the command line |
| `rust/sim-host` | A run in play for an app: its thread, what is in view, the words for what happens |
| `rust/sim-godot` | The bridge to Godot |
| `godot/` | The map app, and in `godot/proto/` the county as a place, with the scripts that make its art and sounds |
| `configs/`, `maps/` | The counties |
| `docs/` | Reports of each phase, and the plans |
| `tools/mapbuild/` | The map builder, in Python |
| `tests/`, `tools/phase3/` | The map builder's test, recorded answers that the engine is checked against, and the scripts that make them |

## Tests

```bash
cd rust && cargo test --locked --profile quick    # the engine and the host
godot/tools/check.sh                              # the app, without a screen (after build.sh lib)
```

The map builder has a test of its own. It plays the maps it makes with the release build of `zsim` from above:

```bash
pip install numpy scipy matplotlib pillow pytest
ZSIM_REQUIRED=1 python -m pytest -q tests
```

GitHub runs all of these on every pull request to `simulation-mobile`.

## Build a map of another county

Maps are made once, from OpenStreetMap, by a program in Python. It downloads what it needs.

```bash
pip install numpy scipy matplotlib pillow
python tools/mapbuild build --county "Navarro County" --state Texas --seat Corsicana --population 57200 --out maps/navarro
python tools/mapbuild crop --map maps/navarro --box 48000,16000,76000,44000 --name "East Navarro" --seat Kerens --out maps/navarro_east
```

A county also needs a file in `configs/` that names its map. Copy `navarro.yaml`. The report in the map's folder says what the builder had to guess.

## The Python prototype

The simulation began in Python. That version is no longer here. The branch [`simulation`](https://github.com/pres1017/zombieSimulator/tree/simulation) keeps it, with its desktop viewer and story miner, which can also read a run from `zsim export`. **[Its guide](docs/python-simulation.md)** explains many of the ideas behind the simulation at length.

## Read on

- [Roadmap](docs/product-roadmap.md): what is being worked on, and what comes next
- [Engineering priorities](docs/rust-migration-priorities.md): what matters most when something in the engine changes
- [How we work together](AGENTS.md): pull requests, checks and reviews
- Looking back on [Phase 3](docs/phase-3-retrospective.md) (the engine and the app) and [Phase 4](docs/phase-4-retrospective.md) (stories), and the latest report, [Phase 5A](docs/phase-5a.md) (look and sound)
- [Sources and licenses](docs/credits.md) of pictures, letters and sounds

Map data © OpenStreetMap contributors, under the [Open Database License](https://www.openstreetmap.org/copyright).
