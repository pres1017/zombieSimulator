# Phase 3 · D — persistence, history and replay

Three milestones, one pull request each: **D1** saves and recovery, **D2** history, **D3**
observation, replay and desktop export; then an evaluation of the whole phase. This page is the
record of what was built. Priorities: [rust-migration-priorities.md](rust-migration-priorities.md).

## D1 as built: a run in a folder

A run lives in a folder of its own, and can be stopped at any moment, by the player, the phone or a
flat battery, and carried on as if it had not been (rust/sim-core/src/save/).

```
base.zsav           the start, whole; written once
plans.zsav          the residents' weekly plans; written once
ck/00000012.zsav    a checkpoint: the state after a tick, less what is as in the base,
                    and the list of the parts of the history that lead up to it
hist/*.zsav         the log, in parts of at most a day; a part is never changed
lock                held while a process plays the run
```

```rust
let (mut store, mut run) = Store::create(dir, snapshot, native_plans)?;   // or Store::open(dir)?
let mut run = store.restore_latest()?.run;                                // or store.restore(seq)?
run.run_ticks(1, "day")?;
store.after_tick(&mut run)?;                     // an automatic checkpoint when one is due
store.checkpoint(&mut run, Some("the bridge"))?; // a named save, or None when the app is closing
```

`zsim run DIR` and `zsim saves DIR` do the same from a command line. `start::from_config` makes a
start in one call, for an app that has no command line.

| Part | What it does |
|---|---|
| `save/archive.rs` | one file: compressed columns with checksums, written and read one column at a time, the index last |
| `save/disk.rs` | a file is written beside its name, synced, then named: it is there whole or not at all |
| `save/store.rs` | the folder: checkpoints, history, what to keep, what to do when something is damaged |
| `save/error.rs` | what is wrong with a save, by kind (missing, incomplete, damaged, newer, unsupported, in use, disk) |

### What happens when

| | |
|---|---|
| The process dies between checkpoints | The ticks since the last one are played again. The engine being deterministic, they come out the same, log included |
| It dies while saving, or the disk is full | The checkpoint before is untouched. The leftovers are swept up at the next opening. If the process lives, the run goes on and the log not yet written goes with the next save |
| The newest checkpoint is damaged | It is passed over for the one before (two automatic ones are always kept), and the caller is told. The damaged one does not count towards what is kept, so the one gone back to stays until enough good ones follow it |
| An older checkpoint is damaged and nobody has noticed | Before a save is tidied away, the newer ones that stand in for it must have been written, restored or read through since the run was opened. Once per opening, about 100 ms more at the first save that has something to remove on Navarro, and no more memory |
| Every checkpoint is damaged | An error, not a new game begun over the old one. `restore_start` is there for a player who wants that |
| The newest save is from a newer engine | An error, whether or not its state is laid out as this engine has it (`ENGINE_REV` is compared, not only the layout): playing on from an older one unasked would lose what was done since. The player can still open an older one by choice; the newer save is never tidied away, nor, while it is there, is any history |
| It is from an older engine | State layouts back to B1 are read (`PREVIOUS_HASHES`). The save records every engine it was played on, and says so when that is not this one: from there it is no longer the run a fresh start would give. `ENGINE_REV` is to be raised by any change that makes the same seed play out differently |
| Part of the history is damaged | The run plays on. A restore looks only at whether each part is there and its index is the one saved, so as not to keep the player waiting, and reports what is not. `check_history` (`zsim saves --check`) reads every line and names each damaged part (2.2 s for four saves and two days of Navarro, states included) |
| Going back to an older save | Another branch begins. Both keep their own past, so a save made before going back still opens with its own history |
| `base.zsav` or `plans.zsav` is damaged | The run cannot be opened. Both are read back and checked when the run is made, and never written again |

### State, history and presentation

- **State** is what the engine needs for the next tick. The log was carried in every snapshot; it is
  no longer in a save at all. The engine never reads it.
- **History** goes to disk with each checkpoint and is let go from memory. A day that is over is
  joined into one part, so a checkpoint names about as many parts as days played.
- **Presentation** (the list of saves: day, time, how many are living, dead, gone or undead, the
  player's name for it) is in the file's index, readable without the state.
- What does not change is not saved again. No list of static fields is kept for that: a column whose
  checksum is the base's is left to the base, whatever it is.

### The memory a save takes

The peak seen at the end of C5 (366 to 744 MB in the middle of a Navarro day) was the save's own.
It made a second copy of the whole state as columns (140 MB), then the whole file in memory beside
it, in a buffer that grew by doubling and so for a moment held the file up to three times. None of it was
needed. A save now holds one column and one block of 1 MiB; restoring does too.

Measured with `zsim save-bench` (release build, one core of a cloud machine, not a phone; "extra" is
the most heap held at once on top of the run itself):

| | Navarro, start | Navarro, day 1 | Navarro, day 6 | Small county, day 10 |
|---|---|---|---|---|
| The run itself in memory | 150 MiB | 180 MiB | 192 MiB | 28 MiB |
| Checkpoint on disk | 0.04 MB | 7.6 MB | 11.9 MB | 2.2 MB |
| The same as a `.zsfx` snapshot | 114 MB | 140 MB | 150 MB | 21 MB |
| Save: time | 98 ms | 268 ms | 351 ms | 68 ms |
| Save: extra memory | 9 MiB | 10 MiB | 10 MiB | 3 MiB |
| `.zsfx` snapshot: extra memory | 220 MiB | 271 MiB | 290 MiB | 42 MiB |
| Restore: time | 387 ms | 500 ms | 514 ms | 79 ms |
| Restore: extra memory | 12 MiB | 12 MiB | 12 MiB | 3 MiB |

The `.zsfx` figures are after its buffer was given its size in advance; before that the extra was
378 MB (resident) at the end of C5. A `.zsfx` snapshot is faster (185 ms on day 1) because it
neither compresses nor checks.

That is a save made again at once. In play, with the default policy, a save also writes the log since
the one before, and at the first save after midnight joins the day's parts into one. Measured over 600 ticks from the start
(`zsim run` lists every save): 162 to 489 ms, the midnight ones 433 and 489, and **10.2 MiB extra at each of
the nine, midnight included**. (Midnight first took 58 MiB: the day's 16 MB of lines were held in three
forms. They are now copied a block at a time.) The log waiting for the next save is memory too, held by the
run: at most 69,000 lines here, about 10 MB.

For sizing a phone, the save is no longer what sets the peak. The process peaked at 490 MB resident over those 600 ticks
and at 457 MB over a day without a save on the way: the ticks' own working memory, on top of the run's 184 MiB.
That is for the evaluation at the end of phase D.

Beside the checkpoints a Navarro run keeps 25 MB (base 17.1, plans 7.8), and its log
3.3 to 4.0 MB a day (about 115,000 lines a day). A checkpoint every six hours of the story costs about
2% of the time it takes to play them. After six days, with the
default policy (three automatic checkpoints), the whole folder is 81 MB.

### Deliberate changes

- The `.zsfx` snapshots stay for the stage harness and its fixtures (`zsim step`), with their buffer
  sized in advance. They are not for players' saves.
- Restoring does not work out again what the weekly plans say (200 ms and 95 MB on Navarro): their file is
  checked by its checksum to be the very one the run was made with. A companion given by hand still is.
- The workspace asks for Rust 1.89 (file locks in the standard library). One new dependency,
  `xxhash-rust` (checksums; no dependencies of its own).

### Checks

- `sim-core/tests/save.rs` (12): two days with the app closed ten times at odd moments, against a run
  never saved (state and every log line); a save stopped at each single operation it does to the
  disk, then opened again, and also carried on by the same process; making a run stopped the same
  way; six kinds of damage to the newest checkpoint; every byte of a small file changed and the file
  cut at every length; other versions, a newer engine
  with the same layout among them; a bit wrong in the lines of the history; going back, named saves and what is tidied away; a hole in the
  history; what is refused.
- `sim-cli/tests/saves.rs`: two branches with the same day in a file each; damage to either is
  reported for that branch, by file, and for no other.
- `sim-cli/tests/kill.rs`: a real process saving after every tick, killed over and over until it has
  got through 200 ticks, then played to 400: state and log as a run left alone.
- Deliberate breakages: 25 rules broken one at a time (written in place, older saves removed first,
  the log not given back after a failed save, checksums or the end mark not looked at, a newer save
  passed over, another run saved here, and so on). Each fails a test. One more, a flag for whether
  a run had been opened, failed none: the other checks already cover it, and it is gone.

### An example

Navarro, seed 1. Larry Miller, 79, lives alone. He is bitten indoors at 06:25 on day 4, drives for help, hides the
bite, and gives up his car on the way. The run was saved at 20:00. Restored from that save and played five hours
on, all 483,213 lines of its log are those of the run that was not stopped: Larry is turned away at a
door at 20:25, and dies of the bite on the road southwest of Corsicana at 22:25.

### Left for later

- **When to save on a phone** is milestone E's: the calls are here (`checkpoint` between any two
  ticks; the longest to wait is one tick). The default is every six hours of the story.
- Saving happens on the thread that plays. A second thread would need a copy of the state for it.
- Checksums catch damage, not tampering.
- Android's file locks and folder syncs have not been tried on a device. Where the system has no file locks
  the run opens without one.
