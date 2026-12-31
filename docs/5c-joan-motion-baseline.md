# Phase 5C · Joan’s grapple

Use film 99 at 00:20–00:28, at 10 simulated seconds per second with the status card hidden. Follow the [combat animation checkpoint](product-roadmap.md#5c--combat-animation-checkpoint).

- Can a viewer identify who holds Joan throughout the turn?
- Between blows, what movement shows resistance or a shift in weight?
- Does a visible step or release explain each change of position?

Keep simulation events, outcomes and saves unchanged.

## Source

| | |
|---|---|
| Film | `99-the-door-is-down` in [film.gd](../godot/proto/scripts/tools/film.gd): East Navarro, severe, seed 1, from tick 270, pace 2 (10 s/s), 62 s, 1080×1920 |
| Joan | Joan Metcalf, person 533, in building 3937, floor 0 |
| Reproduced on | `ae686d1fe278a4f7c210a52633c6595e8305f9c0`, engine 19, Godot 4.6.3, 31 December 2026 |
| Roadmap’s footage | [Films run 52809186367](https://github.com/pres1017/zombieSimulator/actions/runs/52809186367) at `dc4c71d`, engine 18. Its MP4 expires on 13 January 2027 |

The film’s settings are the same at both revisions. So is the fight trace for this building at ticks 270–272.

## Reproduce

Needs Linux with Rust, Godot 4.6.3 (as `$GODOT`), ffmpeg, jq and xvfb. Work in a separate checkout, because step 2 edits a file that is not to be committed.

1. Build the engine and import the project, from the root of the repository:

   ```bash
   godot/tools/build.sh lib
   "$GODOT" --headless --path godot --import
   ```

2. Hide the card. Film 99 shows it, and [film.sh](../godot/proto/tools/film.sh) has no option to hide it. This local edit uses the app’s own “Only the picture” mode from the first frame, and stops at 30 s:

   ```bash
   sed -i '/"99-the-door-is-down"/{s/lasts = 62/lasts = 30/;s/soon = true}/soon = true, acts = [[0.0, "view quiet"]]}/}' \
     godot/proto/scripts/tools/film.gd
   ```

3. Make the film, then cut the eight seconds:

   ```bash
   godot/proto/tools/film.sh "$PWD/films" 99-the-door-is-down
   ffmpeg -ss 20 -t 8 -i films/99-the-door-is-down.mp4 films/joan-20-28.mp4
   ```

   `films/99-the-door-is-down.json` should say `first_tick` 270, `follows` 533 and `simulated_seconds_per_second` 10. Do not use `SHORT=1`: it ends at 12.4 s.

4. List the blows to compare with the picture. This needs no edit:

   ```bash
   cd rust && cargo run --release -p sim-host --example fights -- severe 1 273 --house=3937:30 271
   ```

   The fight with person 533 is the one to read. “Left out” marks a blow that the engine recorded and this playback does not show.

## What it shows

Film times are from a temporary timing printout in the `fights` example plus the film’s first second, before tick 271 begins. They agree with the picture to about 0.2 s.

| Film time | Recorded in tick 271 | In the picture, card hidden |
|---|---|---|
| 00:20–00:24 | Nothing yet between Joan and the undead | Joan and those around her barely move until about 00:23 |
| 00:24.4–00:25.4 | 68 lunges and misses. 60 takes hold, Joan struggles without effect, 67 takes hold too | The bodies overlap. It is hard to tell which of them has her |
| 00:25.4–00:27.1 | 60 bites her three times. Her two later struggles are left out | Blood shows the bites. Little shows resistance between them |
| 00:27.2–00:27.5 | No release and no step is recorded | Joan slides away from the group, and the camera with her, in about a third of a second |

Person 1354, held beside her, has similar hair and clothing. The marker over Joan stays when the card is hidden and is the surest way to tell them apart.

## Gaps and unverified steps

- **No committed way to hide the card.** Step 2 is a local edit. A permanent option would be a separate change.
- **Framing moves.** Without the card the scene sits about 100 pixels lower. Compare before and after with the card hidden in both.
- **The roadmap’s MP4 was not watched.** The download was blocked where this was written. The match to `dc4c71d` rests on the settings and the trace, not on the picture. Interiors changed between the two, so expect different furniture or light.
- **The trace has its own camera.** What `fights` calls “left out” may differ from the film’s view. Check each against the picture.
- **No footage is attached.** The renders were made on a cloud machine and not kept. Make them again with the steps above.
- **Not tested on the Pixel 7a.** These are offline renders with software graphics. They show timing and movement, not speed. Tapping “Only the picture” by hand in the app was not tried.
