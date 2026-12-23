# Phase 3E: the county in Godot, and on a phone

23 December 2026. Rust engine revision 3, Godot 4.6.3.

**The Rust engine runs inside a Godot app, on the desktop and in an Android APK.** You can begin a run, watch it on a map, look into any person or building, leave the app, and go on later. The run is the same whether anyone watches or not, and a run killed in the middle goes on as if it had not been.

**It runs on a Pixel 7a**, at 60 frames a second in a county of 10,000 ([measured](#measured)). The rest was measured on a cloud computer without a graphics card. After some nine minutes at full speed it still drew 60, though the run went half as fast by day 53, as it does on a computer.

| Question | Answer |
|---|---|
| Is Godot still recommended? | Yes. It cost little to connect, and the engine knows nothing of it. |
| What should a phone play today? | Counties of about 10,000 (Little Tallis, East Navarro). |
| All of Navarro (57,200)? | It runs, in about 460 MiB, at 0.35 to 0.7 s a tick on a desktop core. Too slow to enjoy on a phone until ticks are cheaper. |
| Why did Navarro's memory climb? | The engine kept up to 2,500 worked-out routes. With 150 the same things happen in 200 MiB less, no slower. |

## How it is built

```
rust/sim-core    the engine. Knows no app, no clock on the wall
rust/sim-cli     zsim, as before
rust/sim-host    a run in play: its thread, snapshots, what is in view, cards, sentences
rust/sim-godot   sim-host as a Godot class (GDExtension, godot-rust). The only crate that knows Godot
godot/           the app: map, camera, panels, menu, the app's comings and goings
```

`sim-host` has no Godot in it, so a test, a server or another frontend can use the same thing. `cargo build` and `cargo test` leave `sim-godot` out unless it is named, so the engine builds without it.

**The run has a thread of its own.** The screen sends it messages (play, pause, save, a question) and reads what is ready. Neither waits for the other. The one exception is leaving the app, which waits up to four seconds for the save.

- Of snapshots only the newest is kept, and old ones are written over. A slow screen misses snapshots; the run never misses a tick. If ticks take longer than asked, the run is slower than asked.
- News (256) and answers (64) wait in lines that have an end.
- A panic or an engine error is caught and shown. The last save stays as it was.

**What crosses to Godot** is one call a frame for all that moves, as one packed buffer. Roads, buildings and water cross once. Cards cross as JSON when someone opens one. Nothing crosses for each person.

**The map** is drawn by four small shaders and no node for a person, a car or a building. How much is drawn goes by how close one looks:

| Closeness | Drawn |
|---|---|
| County | where people are many, where the undead are, towns with a mark for how they fare |
| Town | everyone outdoors, cars on the move |
| Block | parked cars too |
| Street | and everyone indoors |

At most 8,000 figures are drawn of a crowd. Between ticks people walk and cars drive by road. That way is worked out for the picture alone and never goes back to the engine.

**What the player may know.** Cards tell what has happened up to now. Someone bitten without knowing it looks healthy, on the map and on their card. The developer view shows it. Cards tell what each person believes of their family, which may be wrong.

**Saves.** Every 60 seconds, every six hours of the story, on leaving the app, and by hand. These are the engine's own saves (phase 3D), written beside the old one and swapped in whole. A damaged save is passed over for the one before it, with a word about it.

## Building it

Needs Rust stable, and [Godot 4.6.3](https://github.com/godotengine/godot/releases/tag/4.6.3-stable) with its export templates. For Android also the SDK (platform-tools, build-tools), an NDK (GitHub uses r30) and a JDK 17.

```
export GODOT=/path/to/godot
godot/tools/build.sh lib           # the engine for the editor. Then open godot/ in Godot
godot/tools/build.sh desktop       # godot/build/linux/

export ANDROID_HOME=... ANDROID_NDK_HOME=...
godot/tools/build.sh android       # godot/build/android/zomsim-debug.apk (arm64)
```

GitHub builds it on every push (`.github/workflows/godot.yml`). Every run has its own version, 0.2.N with N the number of the run: in the APK's name, at the bottom of the app's menu, in Copy report and in Android's App info. A higher one installs over a lower one and keeps the runs. The artifacts are `zomsim-0.2.N.apk` (from the runs of a push, not zipped), `zomsim-linux`, `tour` (pictures) and `emulator` (pictures and log). The APK needs Android 7, asks for no permissions and never uses the internet. It is signed with a throwaway key kept in the build cache. If GitHub drops that cache, the next APK will not install over the last one, and uninstalling deletes the runs on the phone.

## Checks

| Command | What must hold |
|---|---|
| `cargo test -p sim-host` | same digest watched, asked, saved, sped up and stopped; no unknown bite told; a save answered only when it is made or has failed; nothing kept of a trial; damaged and missing saves |
| `godot/tools/check.sh` | the same through the app, at 12, 30, 60 and unlimited frames a second; leaving and coming back; 12 openings with no thread, node or memory left behind; three runs killed with SIGKILL while playing and saving, against one that was not; "Saved" only when that save is on the disk, also after another save or a failed one; measuring leaves the run as it was |
| `godot/tools/shoot.sh --tour=DIR` | nothing; it takes pictures of the same places at the same moments, by day and night |
| `godot/tools/shoot.sh --bench=FILE` | nothing; it measures drawing at four closenesses, paused and playing |
| `godot/tools/phone-apk.sh APK` | the phone's own APK is signed and aligned, and installs and starts on an emulator that translates arm64 |
| `godot/tools/emulator.sh APK DIR` | a session by touch on an Android emulator: begin, play, a change of the phone's theme, home, back, lock, force-stop, continue, save, measure |

| Tested on | What |
|---|---|
| Linux, no screen | all checks above |
| Linux, software drawing | tour, bench |
| Android emulator on GitHub (x86_64, Android 14, 1080 x 2400) | the whole session above, with 300 MiB resident at the end |
| Pixel 7a, by Preston | installing, playing, Measure drawing. **Not yet reported:** swiping the app away and going on |

## Measured

Cloud computer, 4 cores, no graphics card. Severity is `strain.virulence`; seed 1.

**The engine alone**

| County | Outbreak | Days | ms a tick, mean | p95 | Memory | Save |
|---|---|---|---|---|---|---|
| Little Tallis (10,000) | contained (-2) | 50 | 19 to 26 | 39 to 67 | 69 MiB | 3.2 MB |
| Little Tallis | severe (0) | 5 | 8 to 34 | up to 60 | 60 MiB | 2.3 MB |
| Little Tallis | catastrophic (2) | 50 | 13 to 36 | 17 to 50 | 73 MiB | 3.0 MB |
| Navarro (57,200) | contained (-2) | 30 | 230 to 450 | up to 600 | 641 MiB, 2,500 routes | 16 MB |
| Navarro | severe (0) | 14 | 460 to 680 | up to 990 | 373 MiB, 150 routes | 17 MB |

The Navarro runs shared the computer with other work, except the 680. One tick is five minutes, so a day is 288 ticks. The history on disk grows by about 0.2 to 1 MB a day in the small county and 2 to 7 MB in Navarro.

**The whole app, without a screen** (includes 113 MiB for Godot's editor build)

| County | Just opened | Later |
|---|---|---|
| Little Tallis | 154 MiB | 171 MiB after a day |
| East Navarro | 156 MiB | 178 MiB after two days |
| Navarro | 323 MiB | 460 MiB after a day; 488 MiB on day 14 |

**Drawing**

| | Little Tallis | Navarro |
|---|---|---|
| Finding what is in view and handing it over, mean / p99 | 0.1 to 0.4 / 0.9 ms | 0.4 to 1.2 / 3.4 ms |
| Draw calls | 41 to 93 | 31 to 296 |
| Copying a snapshot | 0.03 ms | 0.2 ms |
| Noting how everyone stands after a tick | 0.5 ms | 3.4 ms |
| Frame, all pixels drawn by the processor, mean | 15 to 38 ms | 21 to 74 ms |

The last line says nothing about a graphics card. The phone does:

**On a Pixel 7a** (Preston, 2026-12-23, Measure drawing in East Navarro, Severe, seed 6096, on day 11, 8 stages of 4 s)

| | Paused | Playing at Fastest |
|---|---|---|
| Frames a second, at all four closenesses | 60 | 60 |
| Finding what is in view and handing it over, mean / p99 | 0.7 to 1.2 / 2.2 ms | 0.6 to 0.9 / 1.9 ms |
| Ticks a second | | 39 to 46, so a day in about 7 s |
| Current from the battery | 0.5 to 0.7 A | 1.2 to 1.6 A |

Over the 28 samples of ten seconds before and during it, no sample had a p95 above 19.3 ms, and the longest single frame took 134 ms. Memory was about 400 MiB, 428 at most. `thermal` stayed 0 and `headroom` reached 0.77. A save took 0.2 to 0.45 s, on the run's own thread. **The target of 30 frames a second on a phone is met with room to spare.** All of Navarro and a desktop with a graphics card have not been measured. Frame times are Godot's own, which it evens out to the screen's rhythm; the 60 comes from counting 240 frames in 4 s.

**The same phone about nine minutes of play later** (day 53, same process, first APK)

| | Day 11 | Day 53 |
|---|---|---|
| Frames a second, all eight stages | 60 | 60 |
| Ticks a second at Fastest | 39 to 46 (a day in about 7 s) | 17 to 21 (a day in about 15 s) |
| Current while playing | 1.2 to 1.6 A | 1.0 to 1.3 A |
| `thermal` / highest `headroom` | 0 / 0.77 | 1 (light) / 0.87 |
| Memory | about 400 MiB | 262 to 277 MiB, 98 swapped out |
| Battery | 41% | 22% |

Drawing never suffered: the worst ten seconds of the whole session had a p95 of 19.3 ms. The run became half as fast, and that is the county, not the phone: the same run on the cloud computer goes from 34 to 91 ms a tick over the same two stretches (2.6 times), the phone from 23 to 53 (2.3 times). Light heat and a worn battery at 22% left no mark that can be seen. A second Severe seed doubles too (38 to 80 ms); Hard-won runs stay between 26 and 48. **Why a Severe county cost more the longer it lasted, with fewer people alive:** everyone remembers which places had no food, water or medicine, and every stage that decides anything copied all of these notes, about three times a tick. There were 3,000 on day 5 and 96,000 on day 53 (Hard-won stops at 6,400, when the scavenging ends). They are now read where they are kept. The phone has not been measured since. On the cloud computer, with nothing else running:

| Day | 5 | 20 | 40 | 53 |
|---|---|---|---|---|
| Before, ms a tick | 20 | 32 | 59 | 66 |
| After, ms a tick | 17 | 19 | 20 | 25 |

(The first three "after" figures are from a trial of the same change.)

**The phone tells the same story as the computer.** After 15,304 ticks both have 4,673 living, 296 undead, 2,427 dead and 1,822 who left. The digests were not compared.

A card takes 7 ms just after a save. In Navarro it takes up to 0.9 s after a day without one, on the run's thread. The app then asks less often.

## Navarro's memory

Three things make it up:

1. **Routes.** `run.routing_cache_trees` says how many worked-out ways are kept, 2,500 by default. Each is about 0.1 MiB in Navarro. The cache empties when a road closes, which made the climb look random. Runs with 2,500 and 150 had the same counts every day compared. On day 9 they stood at 526 and 327 MiB. The app sets 150.
2. **The state**, 131 MiB on day 1 and 164 on day 14. What grows is what people remember: whom they trust (0.8 to 10 MiB), which places had nothing left (0.3 to 12), who is infected (0.2 to 7). This is the story, so nothing was cut. Memories of empty places older than their use could be dropped without changing anything.
3. **Ticks and saves**, some 20 MiB for a moment.

There is no sign of a leak. The contained run stayed at 641 MiB from day 12 to day 30, through the end of the outbreak and the recovery.

**Recovery works on Navarro too.** It had not been run there before. The last of the undead was gone on day 23. On day 30, 50,677 of 50,792 people were living ordinary days, 5 were hungry and nobody was thirsty.

## One family, followed

I picked the Dawsons of Ashford from the app's own suggestions on the first evening: Ryan, 52, a doctor, Eleanor, 46, and three children. Little Tallis, seed 1, hard-won.

- **Day 1, evening.** They leave home for the middle school and are caught in a fight on the way. They hide in a stranger's house.
- **Day 2.** They go for water. In a store Eleanor flees and is cut off. In a restaurant Giovanni, 6, is scratched and Charlotte, 1, is bitten by what had been Grace Barnes. Ryan takes the three children into a house.
- **Day 2, 16:55 and 19:10.** Both children die in the living room and get back up. In between, Madison, 12, runs to another house. Ryan tells Eleanor, who is not there. At 21:20 Charlotte bites him in the bathroom.
- **Day 3, 01:55.** Ryan dies and gets up.
- **Day 7.** After five days alone Madison is taken in by James Alves. On day 20 she is alive, wounded, with a new family. Eleanor is alive too, at Kemper School, and has twice set out to find her family. She last saw Ryan and Madison in the store, and nobody has told her more.

All of this can be read in the app. I compared the cards of Ryan and Eleanor with `zsim history`: the events, times, places and beliefs agree. On the map, the house where the children died is dark and marked red, and by then the towns carry the mark of an outbreak.

**What was hard to find out,** as input for Phase 4:

- **Before it began.** A run starts at 20:00 on the evening of the outbreak. There is one ordinary evening, and no ordinary day to compare with. This is the largest gap.
- **Why.** Cards say what people decided and not why, though the engine keeps it (`zsim history`, `why`).
- **Being cut off.** Eleanor's flight on day 2 is the turning point, and no line says so. The card only shows that she was last seen in a store.
- **Who is telling.** "Hears from Ryan that Giovanni is dead" leaves out that they were apart, and how he reached her.
- **Two truths.** Eleanor "takes charge: Ryan is dead" at the minute he dies, while her card rightly says that she does not know. The engine names a new leader before anyone could have told her.
- **Sorting.** "Decides to look for supplies" stands beside the death of a child, and looks almost the same.
- **The family as one story.** Each person has a card. Nothing tells the household's days in one place.

## The phone test

On the Pixel 7a, about 20 minutes:

1. On GitHub open the newest `godot` run of the pull request and started by a push, and download `zomsim-0.2.N.apk`. Open it and allow the install. If Play Protect asks: More details, Install anyway.
2. **New simulation**, Little Tallis, Hard-won, Begin. Note how long it takes.
3. Play at 5 min/s, then Fastest. Drag, pinch, tap a building, tap a person, Follow, County.
4. **Leave and return:** home button, screen lock, then swipe the app away from the recent apps and open it again. Continue. The day should be the one you left, or at most a minute of play before it if it was killed.
5. Press **Save**. It says "Saving…", then "Saved" once the save is on the disk.
6. **Menu, Developer, Measure drawing, Measure.** Hands off for 40 seconds. It saves the run, plays it at full speed to measure, throws that away and puts you back at the same moment. No save is made while it measures, so the cost of saving is not in its numbers. The result is on the clipboard: paste it anywhere.
7. Play at Fastest for ten minutes without leaving the app. Then **Menu, Developer, Copy report**. Below the report is a table with a line for every ten seconds: frames, ms a tick, memory, heat and battery. Heat is `thermal` (0 is cool, 3 is severe) and, where the phone tells, `headroom` (1 is where it starts to slow down).
8. If you have time, the same with Navarro County, five minutes.

Good: `frame_ms` p95 under 33 at all four closenesses, `samples_p95_over_33` near 0 and `peak_thermal` at most 1 over the ten minutes, `rss_mib` under 400 for Little Tallis. Heat is read every ten seconds, so a shorter peak can be missed. `frame_ms` in the report itself covers only the last 20 seconds; the table covers the last hour. If the app closes by itself, `adb logcat -s godot AndroidRuntime DEBUG` says why.

## What could go wrong on a phone

| Risk | How likely, how bad | What to do |
|---|---|---|
| Ticks too slow for a large county | certain for Navarro. The Pixel 7a needs about two thirds of the cloud computer's time for a tick of East Navarro, so a day of Navarro should take some 1 to 4 minutes (estimated) | keep phones at about 10,000 people. Then make ticks cheaper: they use one core |
| Heat | seen: light heat (`thermal` 1) after about nine minutes at Fastest, with no loss of speed that can be told | cap the speed when `thermal` reaches 2. Not built |
| Shaders behave differently on the phone's graphics chip | not seen on the Pixel 7a (Mali-G710). Other chips are untried | the same test on another phone |
| Android ends the app before a save is done | possible for Navarro, where a tick and a save may take more than four seconds | costs at most a minute of play. The save before it stands |
| Outcomes differ between phone and computer | not seen: the same totals after 53 days on a Pixel 7a and on Linux | saves open on either |
| A change of the phone's theme or wallpaper colors closes the app | was certain: Android 12 and later restart an app's screen for it, and Godot 4.6 does not survive that | fixed: `godot/tools/keep_open.py` adds one flag to Godot's Android template. A newer Godot must go through the same script |
| Old saves after an engine change | certain, by design | they open, with a notice, and go on under the new rules |
| Runs fill the phone | slow: 10 to 35 MB for 50 days of a small county, up to 500 MB for 100 days of Navarro | the app can delete runs |

**Ceiling.** Until a phone is measured, offer counties of up to about 15,000 people there. The limit is time for each tick and not memory.

## For Phase 4

In this order:

1. **Give the story a before.** Start a day or more ahead of the outbreak.
2. **Tell a household as one thread**, with turning points first and the reasons the engine already keeps.
3. **Cheaper ticks**: spread the work of a tick over cores. That decides how large a county a phone can hold.
4. Correct when a new leader is named, and tell when a family is parted.
5. Then looks and sound.

**Godot stays recommended.** The binding is one file of about 350 lines, the Android build worked at the first attempt, and one shared buffer is enough for thousands of figures. What would change this: the phone test failing in the drawing. Even then only `godot/` and `sim-godot` would be replaced.

## Left out on purpose

Playing in the background, iOS, stores and release signing, sound, final art. Navarro can be begun from the menu, with a warning that it is slow on a phone.
