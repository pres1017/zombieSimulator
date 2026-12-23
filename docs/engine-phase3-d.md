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

## D2 as built: the past, as it was

The log tells what was done and decided. It does not say where everyone was meanwhile, whom they were with, who
saw it, or who had heard; and a reader of the log has to go through all of it. D2 writes those things
down beside the log, and answers questions about any moment of a run
(rust/sim-core/src/history/). How stories are told is as it was.

```rust
let past = store.history(save)?;              // up to a save; store.history_of(&run) up to this tick
let then = past.at(860);                      // the world at the start of tick 860, and nothing after it
then.standing(aaron)?;                        // where he is, alive, bitten, does he know, his group
then.path(aaron, 0)?;                         // every place he has been since tick 0
then.why(madison, 192)?;                      // why she left: doing what, with whom, what the log says
then.beliefs(aaron)?;                         // what he thinks has become of each of his family
then.apart(household, 0)?;                    // when they were separated, and how it ended
then.about(What::Building, church, 0)?;       // what happened there; the same of a person, a group, one of the undead
then.standings(Area { x, y, r })?;            // a neighborhood day by day: who is home, gone, dead; power; homes lived in
```

`zsim history DIR person|knew|household|building|group|undead|area ... [--at TICK]` asks the same from a
command line and answers in plain words.

| Part | What it does |
|---|---|
| `history/record.rs` | after every tick, notes what changed: each person's place, state and group, the undead's places, buildings' power and doors, who saw what the log tells of, who learned of whose death and from whom |
| `history/pack.rs` | a day of that as columns in the same file as the day's log, laid out so that one person's day is read without the others' |
| `history/kinds.rs` | what each field of each kind of log line is about, who of those named knows of it, and what nobody could know |
| `history/facts.rs` | names, families, homes and the map, from the start of the run |
| `history/view.rs` | the questions |

### Three kinds of knowing

| | Where | Example |
|---|---|---|
| What happened | every answer of a `View` | "Kevin Cruz was bitten at 00:20 by the man who used to be Héctor Cruz" |
| What one person knew | `known_to`, `beliefs`, `witnesses`, `news_of` | The same, without who it used to be. A bite that carried nothing is a bite to them. A child out of sight is "last seen on day 1 at 12:00, at home", not dead |
| What nobody could know yet | in no answer | When the bitten will turn (the engine logs it with the bite) |

A view is of a moment. It is made only of what the ticks before it brought, so it is the same whatever came later,
and the same as in a run that got no further. That is tested, not only intended: every question, asked at
five moments of a two-day run, against the saves made at those moments.

### Who people are stays

One number per person, household, building and group for the whole run, in the state, the log and the
history alike. Whoever gets up again is a new one of the undead, tied to the person they were (`undead_of`, `Frame::was`).
A run carried on from a save writes the same history as one never stopped. On Navarro a day
replayed in two sittings from a save made earlier gave the same 5.2 MB file, byte for byte.

### What it costs

Navarro (57,200 people), seed 1, six days, on one core of a cloud machine, not a phone. History is written with each save.

| A day of the run on disk | Day 0 | 1 | 2 | 3 | 4 | 5 |
|---|---|---|---|---|---|---|
| The log | 3.6 MB | 3.9 | 3.7 | 3.4 | 3.7 | 4.1 |
| What D2 adds | 2.1 MB | 1.9 | 1.6 | 1.3 | 1.3 | 1.4 |

No day holds a copy of the state. Each begins with everyone's place (about 90 KB); the rest is what changed. The whole folder
after six days is 92 MB.

| | |
|---|---|
| Time per tick, recorded or not | 254 and 264 ms against 274 and 258: less than the machine's own noise |
| Memory while playing | about 3 MB for where everyone was last, and 20 bytes for each change since the last save: an estimated 12 MB for the busiest day played without one, a few MB with the default six hours. The process peaked at 513 and 590 MB in two runs of the six days; D1's run at 543 |
| An ordinary save | as before: 10.2 MiB on top of the run, and no measurable difference in time |
| The first save after midnight, which joins the day | up to 28 MiB (10 in D1) and 200 to 300 ms longer than the others |
| Opening the past of the run | 55 ms, 13 MiB; 21 MiB after 2,900 questions |

| Question, about all six days | First, ms | Then, mean | Worst |
|---|---|---|---|
| Where someone is and in what state | 2 | 0.4 | 1.5 |
| Everywhere they have been | 7 | 1.9 | 6 |
| Why they left a place | 1 | 2.0 | 4 |
| What the log says of them | 3 | 2.2 | 20 |
| What they knew of | 9 | 8.3 | 42 |
| What they believe of each of their family | 7 | 3.3 | 10 |
| When a household was apart | 1 | 1.8 | 3 |
| Everyone who has been in a group | 3 | 2.8 | 3 |
| Everyone who has been in a building | 6 | 2.0 | 6 |
| What happened within 500 m on one day | 6 | 5.6 (39 on a busy day) | 39 |
| How a neighborhood stood, each day | 43 | 39 | 41 |
| Where everyone in the county is | 19 | 19 | 27 |

(`zsim history-bench`.) A question about a moment reads one day. A question about a life reads a little of each
day, so its time grows with the days it covers and not with the number of people.

### An example

Navarro, seed 1, six days, saved every six hours. The Evans family of Corsicana: Madison Dale (40), Aaron Evans (37) and
five children. Everything here comes from the history, by asking about the household.

- **Why they left.** Day 1, 12:00: Madison decides to look for somewhere safe and sets out on foot for a church, with
  Cristian (14), María José (5), Jesus (2) and Jacob (1). Aaron and Julio (16) stay in the apartment. From this moment the household is apart.
- **What happened to them.** One of the dead gets into the shops where they shelter. Jacob dies at 22:30 that night, María José at 01:50, Jesus the next
  afternoon, all three with their mother there; all three get up again (undead 221, 250 and 409). Cristian runs at 09:50 on day 2, and she loses him.
- **Who knew.** Asked at 20:00 on day 2, Aaron's view of his family is that he last saw them at home on day 1 at 12:00. At 01:00
  on day 3 Madison gets home and tells Julio, and he tells his father at 02:00. She leaves again five minutes after she came, for a doctor.
- **What nobody has told them.** Madison is killed on day 4 at 07:00, in the street. Aaron still has her as last seen on day 3 at 01:05.
- **How it ended.** Cristian, on his own for two days, goes from shop to shop for water, and the last place
  he tries, at 10:35 on day 4, is his own building. At 11:00 his father tells him about Jesus. The three who are left are together
  again. None of them knows about Madison on day 6.

Asked at 19:40 on day 3 (between two saves), the same questions say that Cristian was last seen at home on day 1, and nothing of his return.

### Deliberate changes

- The format of a save's files is version 2 (columns that can be read in part, checksums per 64 KiB of
  them). D1's saves open and play on; the days they already have answer what the log can answer, and are
  not said to know the rest.
- Someone's place outdoors is kept to 10 m, the undead's to 50 m. Buildings, vehicles and groups are exact.
- "Together" is the same building, the same vehicle or within about 100 m outdoors: finer than that is in the log
  (rooms, fights), not here.
- Nobody else's outcome moves: recording only looks.

### Checks

- `sim-core/tests/history.rs` (17), on two days of a bad outbreak in the small county, closed and opened again four times,
  with where everyone really was written down beside it every few ticks:
  - everyone's place, state and group at 97 moments is what it really was; so are who was in a building and in a
    group, the undead at the end and who they had been;
  - every answer about an earlier moment is that of a run that got no further;
  - asked from the moment itself on, people are where they are then, and asked from later than that there is no answer,
    in the middle of a day and where two days meet, before and after a day's parts are joined;
  - the run is the same recorded, not recorded, or recorded from the middle on; a day played in one go is the same file as one
    interrupted;
  - whoever was awake on the same floor is named as a witness, and nobody who slept or was elsewhere;
  - a family believes a relative alive or "last seen" up to the tick they hear, and never where they were not seen;
  - when the bitten will turn is in no answer; a clean bite, and one not noticed, are told as the bitten person would;
  - a damaged day is reported as lost, the others answer, and nothing is made up for it;
  - every field the engine writes in a log line is one the history knows the meaning of (read off the engine's source).
- `sim-core/tests/save.rs`: after every interruption and failed save there, the record has no gap and no tick told twice.
- `sim-cli/tests/history.rs`: each question of the command, at the end and at a moment before.
- Navarro over six days: the state's digest and all 691,398 log lines are those of the same run made with D1.
- Of the 95 times that 60 people of Navarro left a building in three days, other than on an ordinary day's round, all have a reason in
  the history: 49 their own decision, 44 that of someone they went with, 2 an errand.
- Deliberate breakages: 21 rules broken one at a time (something shown a tick early, a secret told, sleepers counted as witnesses, a
  loss called a reunion, and so on). Each fails a test. Two did not at first, and a test was added for each.

### Found on the way, not changed

These are in the engine as it was, and would alter outcomes. They are for the evaluation after D3.

- **Few hear of a death.** After three days of Navarro there were 791 dead with 1,169 living family members between them
  (counting each pair): 296 were there, 38 had been told, 835 did not know. Most were simply apart. Two causes
  are the engine's: someone who did not yet know of the outbreak when a relative at home died is never told later (34 of
  them), and family in another household only hears if the two are also friends.
- **Back and forth between two clinics.** On day 3 Madison Dale (above) walks into the same clinic four times in 35
  minutes, each time setting out for another and turning back: having just been to a place does not weigh against it.
- **A family at home can be three groups.** Aaron, Julio and Cristian Evans live together again from day 4, each
  in a group of his own, formed on different evenings.

### Left for later

- **A long run is mostly log.** Three quarters of a day on disk is the log, and about 40% of its lines are decisions
  with the numbers behind them. At this rate a hundred days of Navarro would be about 500 MB. What to thin out, and after how long,
  belongs with the hundred-day run at the end of D.
- `why` gives what was logged around someone leaving. It does not work out reasons that nobody logged.
- The history is of the run's own past. Going back to an older save and playing on starts another, and
  each save opens with its own.

## D3 as built: watching, playing back, exporting

An app watches a run in play or plays back a recorded one, and is told the same things in the same form either way
(rust/sim-core/src/observe/).

```rust
let mut eyes = Observer::new(&run, Lens { every: 12, ..Lens::default() });
run.run_ticks(1, "day")?;
if let Some(u) = eyes.after_tick(&run) { draw(u) }        // a run in play: it is only read

let mut p = Player::new(Arc::new(store.history(&save)?), Lens::default())?;
draw(p.seek(600)?);                                       // everything in sight at the start of tick 600
draw(p.step(12)?);                                        // on (or back): what is different, what happened
p.speed = 2.0;                                            // ticks a second; below zero, backward
if let Some(u) = p.play(1.0 / 60.0)? { draw(u) }          // each frame of the screen
let next = p.find(&Find { weight: Some(Weight::County), ..Find::default() }, false)?;
p.view().why(person, t)?;                                 // every question of D2, as of the moment shown
```

| Part | What it does |
|---|---|
| `observe/mod.rs` | `Lens`: how often, which part of the world (all of it, an area, some people, around someone), what of it, and events from which weight up. `Update`: what there is to see, or what is different since the last one, with a count of everyone |
| `observe/live.rs` | `Observer`: beside a run in play. Any number of them, each with its own lens. It takes `&Run`, so it cannot change it |
| `observe/play.rs` | `Player`: a place in a recorded run, a speed, a lens, and a limit past which nothing is shown or found. `population` |
| `observe/session.rs` | `Session`: the same player asked in JSON, for an app that is not written in Rust |
| `history/cursor.rs` | everyone's place, moved along a day by its changes instead of read afresh |

An event weighs `County` (the power goes out, a refuge falls), `Life` (a death, a bite, someone taken in) or `Detail` (each
decision, each shot). What the bitten do not know of themselves (when they will turn) is in no update, as in D2.

A run is played with `run_ticks`, by whoever holds it. Neither the observer nor the player starts, stops or slows it. An app can watch
once a day, or not at all.

### For an app that is not written in Rust

`Session::answer(text) -> text` takes one JSON object and gives one back. Flutter can call it over one FFI function;
`zsim play DIR` does it over a pipe, a line each.

| Ask | Answer |
|---|---|
| `{"do":"info"}` | days, minutes to a tick, people, towns, which ticks were recorded |
| `{"do":"lens","every":12,"around":[7,500],"events":"life","show":["people","undead","houses"]}` | an update with all there is to see. Or `"area":[x,y,r]`, or `"people":[7,8]` |
| `{"do":"seek","tick":600}`, `{"do":"step","ticks":-12}` | an update |
| `{"do":"speed","ticks_per_s":2}`, then `{"do":"play","seconds":0.5}` | an update when one is due, else `null` |
| `{"do":"limit","tick":900}` | from here on, nothing after that tick |
| `{"do":"next","weight":"county"}` | the next event (`"back":true`: the last). Also `"kinds":[...]`, `"person":7`, `"building"`, `"group"`, `"undead"` |
| `{"do":"population","every":288}` | counts up to now |
| `{"do":"who","name":"Ada Boone"}` | their numbers |
| `{"do":"person","id":7,"from":0}` | how they are, where they went, with whom and why, their family and what they believe of each, what happened, what they knew. Also `household`, `building`, `group`, `undead`, `"area":[x,y,r]` |
| anything else | `{"error":"..."}` |

In an update, a person or one of the undead is `[id, at, x, y, how, doing, floor, room]`:

- `at` is a building, -1 outdoors, or -2 less the vehicle's number.
- `how` adds up 1 dead, 2 out of the county, 4 infected, 8 knows of their bite, 16 aware, 32 on an ordinary day's round, 64 locked away; of the
  undead, 128 crawls.
- `doing`, `floor` and `room` are known live and are -1 played back.

A building is `[id, how, living, undead, pressing, doors]` (`how`: 1 has power, 2 broken into, 4 a generator; the last two are live only). Whoever
goes out of the lens is in `people_left`, `undead_left`, `houses_left`. `"whole":true` says to forget what was drawn. `"blank":true` says that
nobody's place was recorded there; what happened is still told.

### On the desktop

The Python viewer, story miner and director work on a run the Rust engine made. None of them was changed.

```
zsim run runs/r1 --new --config configs/navarro.yaml --ticks 1728 --export runs/r1x    # beside the run
zsim export runs/r1 runs/r1x                                                           # afterwards, from the record
zsim export runs/r1 runs/r1x --again                                                   # afterwards, all of it
python -m zombiesim view runs/r1x        # also mine, direct, map
```

| | Beside the run, or `--again` | From the record |
|---|---|---|
| How long | 11 ms a tick, or the whole run once more | 11 s for six days of Navarro |
| Where people are | to the meter, with floor, room and the corners they turned | the building, or the 10 m they were in outdoors (50 m for the undead) |
| Sounds, doors holding, what someone is doing | yes | no |
| The log, with the reasons for every decision | yes | yes |

`view` can be opened while the run is played and follows it. `--again` also checks that it comes to the same state as the save. The export
only uses `Observer` and `Player`: the format is known to `sim-cli/src/export.rs` and to nothing in the engine.

### What it costs

Same machine as above, one core. A step tells of what changed; a jump tells of everyone.

| Played back | Small county, 10,000 people | Navarro, 57,200 people |
|---|---|---|
| A tick on, the whole county | 0.4 ms (worst 9, the first of a day) | 2.1 ms (worst 41) |
| An hour on | 1.6 ms | 7.8 ms |
| A tick back | 0.3 ms | 5.3 ms |
| A day back | 9 ms | 46 ms |
| A jump anywhere | 5 ms (worst 10) | 43 ms (worst 71) |
| The same, seeing only 500 m around one person | 0.5 to 8 ms | 3 to 56 ms |
| The next event that concerns the county | 15 ms | 73 ms |
| Next event of one person | 0.4 ms | 1.2 ms |
| Everyone counted, each day | 21 ms for 3 days | 264 ms for 6 days |
| Memory held, a day open | 12 MiB | 62 MiB |
| The process at its peak | 23 MiB | 92 MiB |

| Watching Navarro live | On top of each tick |
|---|---|
| The whole county each tick, as JSON | 7 ms |
| Exporting a frame each tick, first evening (150 ticks) | 6 ms |
| Exporting a frame each hour, same evening | 4 ms |
| Exporting a frame each tick, two whole days | 11 ms (a tick took 335 ms with other work on the machine) |

Recording was measured in D2: 1.3 to 2.1 MB a day and no measurable time. An export of Navarro is 11 MB a day from the
record and 27 MB a day live. The viewer adds an index of its own, 220 MB for six days.

### An example

Navarro, seed 1, exported from the record of the six-day run and opened with `view` and `direct`. The director picked Deanna Davis, 24, a nurse.

- At 03:20 on the first night she is in a factory in Corsicana with 29 people, one of the undead in there and five more near. She
  chooses to help over running (9.0 against 7.8) and leads 14 people out. Ten minutes later they reach the Barajas house.
- Naomi Leggett, 100, is one of them, with a scratch on the arm from the hospital. It never turns her. On day 5 Ari Morris turns her
  away at the door. That night she is bitten in a store, and three hours later she is dead. The log has Ari Morris carrying it.
- Erika Mendez, another of the 14, is bitten in the bathroom of the house Deanna brought them to, and gets back up there three hours later.

### Deliberate changes

- None to any outcome. Navarro's log of the first two days, played with an export beside it, is line for line that of D2's run.
- To the Python tools `led_out` is a band brought to safety, which the engine calls `band_safe`; its own `led_out` is one
  person who got out behind someone. The export writes the first as theirs and the second as `led_by`, which they pass over.
- Exports are never written over: a folder with a run in it is refused.

### Checks

- `sim-core/tests/observe.rs` (10), on a bad outbreak in the small county: the run is the same unseen or under several observers;
  played back it is what was seen live; a moment is the same reached by a jump, by steps, backward or across a day; a lens shows its own part and says who
  left it; the counts are the engine's; nothing past the limit is shown or found; along with
  someone who drives across the county the events are those near them at the time, in one step of an hour, in twelve, and live; the JSON says the same and answers nonsense with an error.
- `sim-cli/tests/export.rs` (3), and one in `export.rs`, where nobody looks when no frames are wanted: the same state and the same log for a run played plain, unrecorded, exported each tick, seldom or without
  frames, and watched; an export made beside the run is byte for byte the one made afterwards by playing it again; a run is played back over a pipe.
- `tests/test_phase3_d.py` (8, in CI): the Python tools have words for every kind of line; in the frames the dead are gone and the risen are up
  at the tick the log says and where it says; every page the viewer asks for is there; a story comes out.
- Navarro, 150 ticks: the same state plain, unrecorded, exported each tick, each hour, and watched.
- In a browser: the small county, six days of Navarro, and a run still being played, with no error on the page.
- 18 rules broken on purpose, one at a time; each fails a test. One did not at first (corners of a route given up counted as passed), and a test was added.

### Left for later

- The record does not have what someone was doing at each moment, their room, or places to the meter. An app that wants them for a past
  moment can play on from the nearest save with an `Observer` beside it, as `--again` does from the start.
- A first look at a day reads and sorts the whole of it (40 to 70 ms on Navarro on this machine; a phone was not measured). An app that plays
  across midnight will want to open the next day ahead of time, on another thread.
- `next` for the whole county reads a day of the log at a time. Quiet stretches of a long run will take a few of those.

## The audit after D3

Three 100-day runs, the defects they showed and what is still open: [engine-phase3-d-audit.md](engine-phase3-d-audit.md).
