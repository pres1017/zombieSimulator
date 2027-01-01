# Blow by blow, before and after (Phase 5C)

East Navarro, severe, seed 1. Both engines go on from the same save, which the engine of `adf409b` made (`godot/proto/benchmark/film-grips.tar.xz`). Each line: tick, which fight of the tick, building (-1 outdoors), round, who, what, with what, at whom, what came of it. To make them again, unpack the saves and run `cargo run --release -p sim-host --example grips -- --run=DIR TICKS --blows` at either revision.

## 534 and Joan (533), from tick 269

Before (`adf409b`):

```text
270 1 b3937 r0 45 Lunge Hands at 534: Nothing
270 1 b3937 r0 68 Lunge Hands at 534: Held
270 1 b3937 r0 50 Lunge Hands at 533: Held
270 1 b3937 r1 533 Struggle Hands at 50: Staggered
270 1 b3937 r1 534 Struggle Hands at 68: Nothing
270 1 b3937 r1 45 Lunge Hands at 534: Nothing
270 1 b3937 r1 68 Bite Hands at 534: Bitten
270 1 b3937 r1 56 Lunge Hands at 533: Nothing
270 1 b3937 r2 534 Struggle Hands at 68: Nothing
270 1 b3937 r2 47 Lunge Hands at 534: Nothing
270 1 b3937 r2 68 Bite Hands at 534: Torn
270 1 b3937 r2 56 Lunge Hands at 533: Nothing
270 1 b3937 r3 534 Struggle Hands at 68: Nothing
270 1 b3937 r3 47 Lunge Hands at 534: Held
270 1 b3937 r3 68 Bite Hands at 534: Torn
270 1 b3937 r3 60 Lunge Hands at 533: Nothing
270 1 b3937 r4 534 Struggle Hands at 47: Nothing
270 1 b3937 r4 47 Bite Hands at 534: Torn
271 5 b3937 r0 534 Shot Rifle at 70: Staggered
271 5 b3937 r0 60 Lunge Hands at 533: Nothing
271 5 b3937 r0 68 Lunge Hands at 533: Nothing
271 5 b3937 r0 66 Lunge Hands at 534: Nothing
271 5 b3937 r0 69 Lunge Hands at 534: Nothing
271 5 b3937 r1 534 Shot Rifle at 56: Nothing
271 5 b3937 r1 60 Lunge Hands at 533: Held
271 5 b3937 r1 68 Lunge Hands at 533: Nothing
271 5 b3937 r1 66 Lunge Hands at 534: Held
271 5 b3937 r1 69 Lunge Hands at 534: Nothing
271 5 b3937 r2 534 Struggle Hands at 66: Nothing
271 5 b3937 r2 533 Struggle Hands at 60: Nothing
271 5 b3937 r2 67 Lunge Hands at 533: Held
271 5 b3937 r2 60 Bite Hands at 533: Bitten
271 5 b3937 r2 68 Lunge Hands at 534: Nothing
271 5 b3937 r2 66 Bite Hands at 534: Torn
271 5 b3937 r3 534 Struggle Hands at 66: Nothing
271 5 b3937 r3 533 Struggle Hands at 60: Nothing
271 5 b3937 r3 68 Lunge Hands at 533: Nothing
271 5 b3937 r3 60 Bite Hands at 533: Torn
271 5 b3937 r3 70 Lunge Hands at 534: Nothing
271 5 b3937 r3 66 Bite Hands at 534: Felled
271 5 b3937 r4 533 Struggle Hands at 60: Nothing
271 5 b3937 r4 60 Bite Hands at 533: Torn
271 5 b3937 r4 66 Feed Hands at 534: Killed
```

After:

```text
270 1 b3937 r0 45 Lunge Hands at 534: Nothing
270 1 b3937 r0 68 Lunge Hands at 534: Held
270 1 b3937 r0 50 Lunge Hands at 533: Held
270 1 b3937 r1 533 Struggle Hands at 50: Staggered
270 1 b3937 r1 534 Struggle Hands at 68: Nothing
270 1 b3937 r1 45 Lunge Hands at 534: Nothing
270 1 b3937 r1 68 Bite Hands at 534: Bitten
270 1 b3937 r1 56 Lunge Hands at 533: Nothing
270 1 b3937 r2 534 Struggle Hands at 68: Nothing
270 1 b3937 r2 47 Lunge Hands at 534: Nothing
270 1 b3937 r2 68 Bite Hands at 534: Torn
270 1 b3937 r2 56 Lunge Hands at 533: Nothing
270 1 b3937 r3 534 Struggle Hands at 68: Nothing
270 1 b3937 r3 47 Lunge Hands at 534: Held
270 1 b3937 r3 68 Bite Hands at 534: Torn
270 1 b3937 r3 60 Lunge Hands at 533: Nothing
270 1 b3937 r4 534 Struggle Hands at 47: Nothing
270 1 b3937 r4 47 Bite Hands at 534: Felled
270 1 b3937 r5 47 Feed Hands at 534: Torn
270 1 b3937 r6 47 Feed Hands at 534: Torn
270 1 b3937 r7 47 Feed Hands at 534: Killed
271 0 b-1 r0 6 Lunge Hands at 533: Nothing
271 0 b-1 r0 43 Lunge Hands at 533: Nothing
271 0 b-1 r0 44 Lunge Hands at 533: Nothing
271 0 b-1 r0 45 Lunge Hands at 533: Nothing
271 0 b-1 r0 47 Lunge Hands at 533: Nothing
271 0 b-1 r0 50 Lunge Hands at 533: Nothing
271 0 b-1 r1 6 Lunge Hands at 533: Nothing
271 0 b-1 r1 43 Lunge Hands at 533: Nothing
271 0 b-1 r1 44 Lunge Hands at 533: Nothing
271 0 b-1 r1 45 Lunge Hands at 533: Nothing
271 0 b-1 r1 47 Lunge Hands at 533: Nothing
271 0 b-1 r1 50 Lunge Hands at 533: Nothing
271 0 b-1 r2 6 Lunge Hands at 533: Nothing
271 0 b-1 r2 43 Lunge Hands at 533: Nothing
271 0 b-1 r2 44 Lunge Hands at 533: Nothing
271 0 b-1 r2 45 Lunge Hands at 533: Nothing
271 0 b-1 r2 47 Lunge Hands at 533: Nothing
271 0 b-1 r2 50 Lunge Hands at 533: Nothing
271 0 b-1 r3 6 Lunge Hands at 533: Nothing
271 0 b-1 r3 43 Lunge Hands at 533: Nothing
271 0 b-1 r3 44 Lunge Hands at 533: Nothing
271 0 b-1 r3 45 Lunge Hands at 533: Nothing
271 0 b-1 r3 47 Lunge Hands at 533: Nothing
271 0 b-1 r3 50 Lunge Hands at 533: Nothing
```

## 534 and Joan, from tick 270: the scene of film 99

Before (`adf409b`):

```text
271 5 b3937 r0 534 Shot Rifle at 70: Staggered
271 5 b3937 r0 60 Lunge Hands at 533: Nothing
271 5 b3937 r0 68 Lunge Hands at 533: Nothing
271 5 b3937 r0 66 Lunge Hands at 534: Nothing
271 5 b3937 r0 69 Lunge Hands at 534: Nothing
271 5 b3937 r1 534 Shot Rifle at 56: Nothing
271 5 b3937 r1 60 Lunge Hands at 533: Held
271 5 b3937 r1 68 Lunge Hands at 533: Nothing
271 5 b3937 r1 66 Lunge Hands at 534: Held
271 5 b3937 r1 69 Lunge Hands at 534: Nothing
271 5 b3937 r2 534 Struggle Hands at 66: Nothing
271 5 b3937 r2 533 Struggle Hands at 60: Nothing
271 5 b3937 r2 67 Lunge Hands at 533: Held
271 5 b3937 r2 60 Bite Hands at 533: Bitten
271 5 b3937 r2 68 Lunge Hands at 534: Nothing
271 5 b3937 r2 66 Bite Hands at 534: Torn
271 5 b3937 r3 534 Struggle Hands at 66: Nothing
271 5 b3937 r3 533 Struggle Hands at 60: Nothing
271 5 b3937 r3 68 Lunge Hands at 533: Nothing
271 5 b3937 r3 60 Bite Hands at 533: Torn
271 5 b3937 r3 70 Lunge Hands at 534: Nothing
271 5 b3937 r3 66 Bite Hands at 534: Felled
271 5 b3937 r4 533 Struggle Hands at 60: Nothing
271 5 b3937 r4 60 Bite Hands at 533: Torn
271 5 b3937 r4 66 Feed Hands at 534: Killed
```

After:

```text
271 4 b3937 r0 534 Shot Rifle at 67: Staggered
271 4 b3937 r0 60 Lunge Hands at 533: Nothing
271 4 b3937 r0 69 Lunge Hands at 533: Held
271 4 b3937 r0 66 Lunge Hands at 534: Nothing
271 4 b3937 r0 70 Lunge Hands at 534: Nothing
271 4 b3937 r1 533 Struggle Hands at 69: Staggered
271 4 b3937 r1 534 Shot Rifle at 66: Nothing
271 4 b3937 r1 60 Lunge Hands at 533: Nothing
271 4 b3937 r1 68 Lunge Hands at 533: Nothing
271 4 b3937 r1 66 Lunge Hands at 534: Nothing
271 4 b3937 r1 70 Lunge Hands at 534: Nothing
271 4 b3937 r2 534 Shot Rifle at 69: Nothing
271 4 b3937 r2 60 Lunge Hands at 533: Nothing
271 4 b3937 r2 68 Lunge Hands at 533: Nothing
271 4 b3937 r2 66 Lunge Hands at 534: Nothing
271 4 b3937 r2 69 Lunge Hands at 534: Nothing
271 4 b3937 r3 534 Shot Rifle at 70: Nothing
271 4 b3937 r3 60 Lunge Hands at 533: Nothing
271 4 b3937 r3 68 Lunge Hands at 533: Nothing
271 4 b3937 r3 66 Lunge Hands at 534: Nothing
271 4 b3937 r3 69 Lunge Hands at 534: Nothing
```

## Dorothy (6477), from tick 221

Before (`adf409b`):

```text
222 0 b-1 r0 32 Lunge Hands at 6477: Held
222 0 b-1 r0 40 Lunge Hands at 6477: Held
222 0 b-1 r1 6477 Struggle Hands at 32: Nothing
222 0 b-1 r1 32 Bite Hands at 6477: Bitten
222 0 b-1 r2 6477 Struggle Hands at 32: Nothing
222 0 b-1 r2 32 Bite Hands at 6477: Torn
222 0 b-1 r3 6477 Struggle Hands at 32: Nothing
222 0 b-1 r3 32 Bite Hands at 6477: Torn
222 0 b-1 r4 6477 Struggle Hands at 32: Nothing
222 0 b-1 r4 32 Bite Hands at 6477: Torn
223 1 b-1 r0 26 Lunge Hands at 6477: Held
223 1 b-1 r0 32 Lunge Hands at 6477: Nothing
223 1 b-1 r0 40 Lunge Hands at 6477: Nothing
223 1 b-1 r0 6 Lunge Hands at 6477: Held
223 1 b-1 r0 30 Lunge Hands at 6477: Held
223 1 b-1 r0 38 Lunge Hands at 6477: Held
223 1 b-1 r0 44 Lunge Hands at 6477: Held
223 1 b-1 r1 6477 Struggle Hands at 6: Nothing
223 1 b-1 r1 32 Lunge Hands at 6477: Held
223 1 b-1 r1 40 Lunge Hands at 6477: Held
223 1 b-1 r1 6 Bite Hands at 6477: Felled
223 1 b-1 r2 6 Feed Hands at 6477: Torn
223 1 b-1 r3 6 Feed Hands at 6477: Torn
223 1 b-1 r4 6 Feed Hands at 6477: Killed
```

After:

```text
222 0 b-1 r0 32 Lunge Hands at 6477: Held
222 0 b-1 r0 40 Lunge Hands at 6477: Held
222 0 b-1 r1 6477 Struggle Hands at 32: Nothing
222 0 b-1 r1 32 Bite Hands at 6477: Bitten
222 0 b-1 r2 6477 Struggle Hands at 32: Nothing
222 0 b-1 r2 32 Bite Hands at 6477: Torn
222 0 b-1 r3 6477 Struggle Hands at 32: Nothing
222 0 b-1 r3 32 Bite Hands at 6477: Torn
222 0 b-1 r4 6477 Struggle Hands at 32: Nothing
222 0 b-1 r4 32 Bite Hands at 6477: Torn
222 0 b-1 r5 6477 Struggle Hands at 32: Nothing
222 0 b-1 r5 32 Bite Hands at 6477: Felled
222 0 b-1 r6 32 Feed Hands at 6477: Torn
222 0 b-1 r7 32 Feed Hands at 6477: Torn
222 0 b-1 r8 32 Feed Hands at 6477: Killed
```
