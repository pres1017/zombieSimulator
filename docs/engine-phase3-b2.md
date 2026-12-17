# Engine phase 3, milestone B2: the engine's random numbers, in Rust, bit for bit

B2 gives the Rust engine NumPy's random numbers. Every draw the Python engine
makes comes from `numpy.random.Generator` over PCG64; the Rust port has to give
the same 64-bit words, the same doubles, the same integers, in the same order,
from the same seed material and from any saved position. Nothing here is
statistical: every comparison is exact.

The work has four parts:

- an **inventory** of every generator the engine builds and every place it
  draws (`tools/phase3/rng_streams.tsv`, `tools/phase3/rng_draw_sites.tsv`,
  with the full findings in [engine-phase3-b2-inventory.md](engine-phase3-b2-inventory.md));
- a **native Rust port** of NumPy 2.5.3's seed expansion, PCG64 and every
  method the engine uses (`rust/sim-core/src/rng/`), written from NumPy's
  own source;
- **golden vectors**: NumPy's recorded answers for a script of seeds and
  draws, and the engine's own call sequence continued from B1 tick-zero
  snapshots, both replayed by `zsim rng-check`, which names the first draw that
  differs;
- an **architecture review** of B1 and B2 against the product's later features
  (below). Nothing of those features is implemented.

Base: `simulation-mobile` @ 0503863 (the merge of B1). The Python control is
`simulation` @ 2345936; `git diff 2345936 HEAD -- zombiesim configs maps` is
empty: B2 changes no engine code, no config, no map and no B1 golden output.

## Status

| Item | Status |
|---|---|
| Inventory of streams and draw sites | done: 17 streams, 449 draw sites; a test fails on any draw the inventory does not list |
| SeedSequence, PCG64, buffered 32-bit half | done, exact |
| random, uniform, normal, lognormal, exponential, integers, choice (all forms), shuffle, permutation, spawn | done, exact |
| Golden vectors, 3 seeds × 15 seed materials + edge seeds | 67 cases, 1,016 ops, 134,642 outputs: all match |
| Continuation from B1 snapshots (4 runs, 3 seeds) | 12,093 engine calls, 3.7 M values: all match |
| Negative controls | 7 in Rust, 11 in Python: each names the exact op and draw |
| First-divergence report | case, stream, op, method, arguments, draw index, expected/observed bits, state before and after |
| Mobile platforms (other libm) | not tested: see risks |

## Reproduce

```
# Rust (also builds zsim)
(cd rust && cargo fmt --check && cargo clippy --locked --all-targets --release -- -D warnings \
   && cargo test --locked --release && cargo build --release)

# NumPy's draws: the file must be exactly what NumPy 2.5.3 draws now
OPENBLAS_NUM_THREADS=1 python tools/phase3/rng_golden.py check
rust/target/release/zsim rng-check tests/phase3/rng/golden.zsfx

# continuation: export tick-zero snapshots, re-record the engine's draws, replay them in Rust
OPENBLAS_NUM_THREADS=1 python tools/phase3/rng_continue.py check --snapshots /tmp/snaps
rust/target/release/zsim rng-check tests/phase3/rng/continue.zsfx --snapshots /tmp/snaps

# everything, including the negative controls and the inventory check
OPENBLAS_NUM_THREADS=1 ZSIM_REQUIRED=1 python -m pytest -q \
   tests/test_phase3_rng.py tests/test_phase3_state.py tests/test_phase3_routing.py
rust/target/release/zsim rng-bench --n 5000000
```

CI (`.github/workflows/phase3.yml`) runs the golden check and the Python tests
in the fixtures job, and the zsim replays (golden, continuation, negative
controls) in the tickzero job.

## 1. Inventory

### Streams

Every generator is `np.random.default_rng(<list>)`, i.e. a `SeedSequence` over
the list's 32-bit words feeding PCG64 (XSL-RR 128/64, not DXSM), or a
`.spawn()` child of one. There is no legacy `np.random.*`, no `RandomState`,
no Python `random` on the run path, and no wall clock or OS entropy reaches a
draw.

| Stream | Seed material | Built | Lifetime | In a tick-zero snapshot |
|---|---|---|---|---|
| strain | [seed,99] | strain.py:78, first of all | setup (skipped if `strain.enabled: false`) | no |
| **sim.rng** | [seed,7] | sim.py:98 | whole run; first draw in the first step | yes |
| worldgen | [world_seed,11] | sim.py:107 | setup, generated counties only | no |
| population | [seed,22] | sim.py:108 | setup | no |
| population.bodies, .kit | [seed,22].spawn(1)[0], twice | population.py:440, 443 | setup | no |
| vehicles | [seed,33] | sim.py:117 | setup | no |
| zombies | [seed,44] | sim.py:118 | setup (frailty, legs, restlessness) | no |
| urng | [seed,44] | sim.py:174 | setup (power, water, radio failure ticks) | no |
| **specials.rng** | [seed,55] | specials.py:42 | whole run | yes |
| **specials._u** | [seed,56] | specials.py:43 | whole run | yes |
| **util.rng** | [seed,55] | utilities.py:45 | whole run; already drawn from at tick 0 | yes |
| **restore.rng** | [seed,41] | restore.py:43 | whole run | yes |
| **supplies.rng** | [seed,77] | supplies.py:42 | whole run | yes |
| **evacuation.rng** | [seed,89] | evacuation.py:14 | whole run | yes |
| **recovery.rng** | [seed,91] | recovery.py:31 | whole run | yes |
| mood | [seed,31] | mood.py:45 | setup | no |
| stealth | [cfg.run.seed,4242] | stealth.py:40 | setup (always equals `sim.seed` there) | no |
| checkpoint legs | [seed,45] | checkpoint.py:112 | loading an old checkpoint only | no |

The handoff's table listed 7 streams; the engine has 17 (plus a dead
`default_rng(0)` fallback in zombies.py:54). The 8 in bold are what a running
Sim owns, exactly the `rng` rows of `state_inventory.tsv`; the Rust list
`state::HELD_GENERATORS` is tested against those rows.

**Shared seed material.** `[seed,44]` builds two generators (zombies at setup,
then the utility timers) and `[seed,55]` two more (specials and utilities). In
each pair the two objects start from the identical position and then advance
independently: the timers' three `uniform` draws are the zombie generator's
first three words, not its next ones. The Rust port keeps them as separate
`Generator` values built from the same seed material. Tests: advancing one
never moves the other (`golden.zsfx` cases `shared [s,44]`/`[s,55]`, and
Python `test_owners_with_the_same_seed_material_do_not_share_draws`), and the
continuation check refuses a snapshot in which `specials.rng` and `util.rng`
were swapped.

### What is drawn, and how

`rng_draw_sites.tsv` has one row per draw call site (file, line, function,
stream, method, arguments, form, phase, loop context, gate). The methods and
forms actually used decide what had to be ported:

- `random()` scalar or `random(n)`; never `dtype=` or `out=`.
- `uniform(lo, hi[, n])`, always with scalar bounds.
- `normal`: scalar, no-argument, `size=n`, one 2-D size `(k, 2)`, and one
  array scale (setup only).
- `lognormal`, `exponential`: scalar only.
- `integers`: scalar or `size=n`; no `endpoint=`, `dtype=` or array bounds;
  every range below 2**32, so every one takes the 32-bit path that uses PCG64's
  buffered half word.
- `choice`: int or 1-D `a`, with or without `p`; `replace=False` 11 times,
  never together with `p`; never `shuffle=False`.
- `shuffle` of 1-D lists and int64 arrays, `permutation(int)`, `spawn(1)` twice.

Zero-size draws consume nothing, and about 50 `size=len(x)` sites hit length 0.
`test_draw_site_inventory_covers_every_engine_draw` walks the engine's syntax
tree and counts every draw call (three calls on one line count three times);
it fails if a draw is added, moved or removed without the inventory following,
and separately if anything draws from NumPy's or Python's global generator.

## 2. The Rust port

`rust/sim-core/src/rng/mod.rs` (no new dependencies):

- `SeedSequence`: entropy words (each integer split into little-endian 32-bit
  words, 0 → `[0]`), spawn key, pool of 4, `hashmix`/`mix`,
  `generate_state`, `spawn` with its child counter.
- `Pcg64`: NumPy's seeding (`srandom` with state and increment from
  `generate_state(4, u64)`), `next_u64`, the **buffered `next_u32`** (the
  `has_uint32`/`uinteger` pair), `next_double`. It converts losslessly to and
  from B1's stored `state::codec::Pcg64`, so a snapshot's six words per
  generator drive it directly.
- `Generator`: every method above, with NumPy's algorithms and draw order:
  ziggurat normal and exponential with their tail and wedge paths
  (tables generated from NumPy's `ziggurat_constants.h` by
  `tools/phase3/gen_rng_tables.py`), Lemire bounded integers on the 32- and
  64-bit paths, `random_interval` masked rejection for `shuffle`/`permutation`,
  and all of `choice`'s branches (cumulative `p` with `cdf /= cdf[-1]` and a
  right-side search; Floyd's sampler with its hash set; the tail shuffle when
  the population exceeds 10,000; the loop for `p` without replacement). Each
  method validates its arguments before drawing, as NumPy does, so a refused
  call draws nothing.
- `exp` and `log1p` come from Rust's std, which on Linux calls glibc, as
  NumPy's C code does (see risks).

The engine never spawns after setup, and a generator restored from a saved
state cannot spawn the original's children in NumPy either (the seed sequence
is not part of `bit_generator.state`); Rust behaves the same way.

## 3. Proof of parity

### Golden vectors (`tests/phase3/rng/golden.zsfx`, 1.2 MB)

`tools/phase3/rng_golden.py` records a script and NumPy's answers. Each
operation stores its outputs as raw 64-bit words (a double's bits, an integer
as two's complement) and the generator's full state after it (state,
increment, `has_uint32`, `uinteger`). Floats in the script are written as their
bits, so nothing parses a decimal. Coverage:

- every engine seed material `[s,k]` for k in 7, 11, 22, 33, 44, 55, 56, 41,
  77, 89, 91, 31, 4242, 99, 45 and s in 1, 2, 11, through a mixed scalar and
  vector script of every method;
- seed edge cases: 0 as an int and as a list, an empty list, 2**40+5,
  2**64−1, 3- and 5-word seeds;
- raw 64-bit draws; pure 32-bit draws; an odd number of 32-bit draws followed
  by 64-bit draws, then restoring the state and continuing; continuation from a
  cloned state;
- every integer path, including the 2**32 boundary and near 2**63;
- every `choice` path, including the tail shuffle and a constructed `p` where
  summing in another order changes the answer;
- 60,000 normals and 40,000 exponentials, enough to hit the ziggurat tail
  (9 and 19 times) and the wedge rejections (1,302 and 1,354 extra raw draws);
- spawning twice from one parent and spawning from a child;
- independent advancement of the `[s,44]` and `[s,55]` pairs.

### Continuation from B1 snapshots (`tests/phase3/rng/continue.zsfx`, 1.9 MB)

`tools/phase3/rng_continue.py` takes each run below, exports its tick-zero
snapshot with B1's exporter, rebuilds a Sim from that file alone (B1's
`restore`), and steps it with every held generator wrapped in a tap. Each call
the engine makes is repeated on a shadow generator through the golden
vocabulary, which must give the same output and the same state after; then
each generator runs the short mixed script, so streams the first ticks do not
touch (evacuation, supplies, recovery, restore) are continued too. A Sim built
live, with no snapshot, must make the identical calls with identical results.

| Run | Seed | Ticks | Engine calls recorded |
|---|---|---|---|
| small | 1 | 36 | 3,819 |
| small, seed 7 | 7 | 12 | 2,194 |
| small with every toggle off, seed 3 | 3 | 12 | 2,371 |
| East Navarro | 1 | 12 | 3,197 |

Every case starts with eight `snapshot` operations. `zsim rng-check
--snapshots DIR` reads `DIR/<run>.zsfx` with B1's Rust snapshot reader, takes
the eight states from the typed structs, checks each against the recorded
words, and replays the engine's calls in the order the engine made them,
interleaved across streams. All 12,093 calls (3,735,239 values) match, from
the Python-written snapshots and from the copies Rust wrote back.

The generators are **part-way through their streams** at tick zero: setup has
drawn from `util.rng`, and in all four snapshots it holds a buffered 32-bit
half (`has_uint32 = 1`), which the first 32-bit draw after the snapshot must
use. `sim.rng` reaches that state many times during the recorded ticks.

Long vector draws in the continuation file are stored as their first 8 and
last 8 values plus a 64-bit FNV-1a digest of all of them (each op says so);
the golden file stores everything.

### First-divergence report

On the first mismatch `zsim rng-check` exits 1 and prints, and writes as JSON:

```
first divergence: case "doubles", stream default_rng([2, 7]), op 6 (normal)
  args: {"g":0,"loc":"0x0000000000000000","n":40,"op":"normal","scale":"0x3ff0000000000000","size":40}
  draw 5: expected 0x3fced6e5982065d3 (2.4093313148550397e-1 as f64, ...), observed 0x3fced6e5982065d2 (2.4093313148550394e-1 as f64, ...)
  state before:         {state: 0x95202a30f40ca589828c14d296f82f69, inc: 0x9057fb9ee7cfd83548cfc81c1a66078d, has_uint32: 0, uinteger: 0}
  expected state after: {state: 0xd9e61ac8eba51eb5e2291b89ebb72e41, inc: 0x9057fb9ee7cfd83548cfc81c1a66078d, has_uint32: 0, uinteger: 0}
  observed state after: {state: 0xd9e61ac8eba51eb5e2291b89ebb72e41, inc: 0x9057fb9ee7cfd83548cfc81c1a66078d, has_uint32: 0, uinteger: 0}
```

(That is the negative control with one bit of a recorded normal flipped: the file
"expects" the flipped value, Rust draws NumPy's.)

The state before plus the arguments reproduce the draw in isolation in NumPy
(`g.bit_generator.state = {...}; g.normal(0.0, 1.0, 40)[5]` gives `0x3fced6e5982065d2`, Rust's value). In the
continuation file each op also carries a note naming the engine call that made
it (`t5 combat.py:105`). A mismatch inside the digested middle of a long draw
is reported as such, with the op and its state before.

### Negative controls

Each control changes one detail to a plausible wrong one and must be reported
at the exact op and draw:

| Control | Where | Reported as |
|---|---|---|
| one flipped state bit | Rust test | that op |
| `has_uint32` dropped on restore | Rust test | the restore op (state) |
| 64-bit Lemire for a small range | Rust test | first draw of the op |
| Lemire in place of masked rejection in `shuffle` | Rust test | first draw of the op |
| compensated summation in `choice` with `p` | Rust test | the constructed case |
| one output changed by 1 ULP | Rust test | draw 7 |
| a state-only difference | Rust test | state after the op |
| golden file with one bit flipped | Python + zsim | op and draw 5, both tools |
| snapshot loses `util.rng`'s buffered half | Python + zsim | snapshot op 4, `sim.util.rng` |
| `specials.rng` and `util.rng` swapped in a snapshot | Python + zsim | snapshot op 1 |
| a tail draw of a long (compressed) draw changed | Python + zsim | its index in the whole draw (n−8), not the stored offset |
| the digest of a long draw changed | Python + zsim | that op, as a digest mismatch, no draw index |
| a real middle draw changed before compression | Python + zsim | that op, as a digest mismatch |
| a draw call added to the engine without an inventory row | Python | the file and line |
| one of three same-line `integers` rows removed from the inventory | Python | `population.py:128 integers: 3 call(s), 2 inventory row(s)` |
| a draw on NumPy's or Python's global generator | Python | flagged separately; building generators is allowed |

## 4. Measurements

Same machine as the rest of phase 3 (4 vCPUs, Xeon @ 2.10 GHz, Python 3.13.18,
NumPy 2.5.3, Rust 1.97.0, release build, one thread).

| Draw | Rust ns/value | NumPy, one scalar call | NumPy, vectorised (1e6) |
|---|---|---|---|
| random | 1.9 | 240 | 2.5 |
| uniform | 2.0 | 1,498 | 4.2 |
| normal | 9.7 | 647 | 13.3 |
| lognormal | 15.1 | 614 | 18.8 |
| exponential | 4.4 | 385 | 6.1 |
| integers(0,100) | 1.2 | 1,099 | 2.5 |
| choice(6, p) | 25.8 | 5,362 | 19.2 |
| shuffle(1000), per call | 8,040 | 9,993 | n/a |

The engine makes most of its draws as scalar calls (about 11 M
`sim.rng.random` calls over the inventory's three traced runs), where Rust
is 100 to 500 times cheaper per draw. Replays: `zsim rng-check` takes 3 ms for
the golden file and 0.13 to 0.25 s for the continuation file including reading
four snapshots; the Python `check` of the continuation (four exports, four
restores, eight short runs) takes 11 s.

## 5. Architecture review for later features

The product is to grow player-configurable scenarios, custom households,
mystery strains, persistent character tracking, branching timelines and
optional player interventions, and must run in the foreground or catch up
headless. This section says what B1 and B2 already give those features, where
the reference engine makes them harder, and where they should hook in. It
proposes no framework and changes no behaviour; the Rust engine must first
reproduce the reference exactly, hazards included.

### What already holds

- **The engine's state is complete and owned.** A tick-zero snapshot holds every
  stored field and the exact position of all eight generators; the continuation
  check proves a run picks up from it with nothing else. A branch, a save and a
  headless catch-up are the same operation: load a state, step N times.
- **No clock, no scheduler, no renderer in the dice.** No draw depends on wall
  time, OS entropy, thread timing or the route cache size (milestone A proved
  the router's answers do not depend on the cache). `time.time()` appears only
  in progress output. The Rust `Generator` is a plain value inside the state:
  no global, no thread-local, no lazy seeding. Foreground play and accelerated
  headless catch-up can run the same step function; the only difference has to
  be how often a frame is rendered from the state.
- **Most systems own their dice.** Specials, utilities, supplies, recovery,
  restore and evacuation each have a stream; turning one of them off, or
  changing how much it draws, leaves the others' draws where they were. The
  strain already does the right thing for pinned traits: every trait's
  `normal()` is drawn whether or not it is pinned, so pinning one leaves the
  others unchanged.

### Where the reference makes these features harder

1. **`sim.rng` is one stream for about 30 modules.** Any change in how many
   draws one system makes (a feature toggle, a different scenario, a player
   intervention that changes who is where) moves every later `sim.rng` draw of
   every other system. Eleven feature flags gate `sim.rng` draws today (know,
   refuge, stealth, scout, mood, rule, scarcity, watch, watch_turn, cohesion,
   walls). This is the largest obstacle to "customisation without perturbing
   unrelated systems", and it is reference behaviour: the port keeps it.
2. **A logging setting changes the dice.** sim.py:874 draws from `sim.rng`
   only when `run.log_decisions` is not `none`, so a run with decision logging
   off is a different run. An output setting must not change the simulation; a
   phone build that turns logging down would silently diverge from the
   reference. This should be fixed in the Python reference (draw always, log
   conditionally) as a deliberate, separately reviewed behaviour change, with
   new golden outputs; B2 does not change it.
3. **Setup draws are sequential across entities.** The population is drawn
   household by household from one stream (`[seed,22]`); adding, removing or
   editing a custom household before generation moves every household after it.
   Vehicles (`[seed,33]`) follow resident order the same way.
4. **Pinning the strain's virulence removes a draw.** With `strain.virulence`
   set, the first `normal()` is skipped and every trait's noise shifts; with
   `strain.fix` it is not. A "mystery strain" chosen by the player should
   follow the `fix` pattern.
5. **Shared seed material.** `[seed,44]` and `[seed,55]` each start two
   streams at the same position, so the utility timers reuse the zombies'
   first draws and utilities reuse specials' first draws. This is a statistical
   coupling, not a determinism bug; new streams should never reuse a key.
6. **NumPy pads seeds with zero words.** `default_rng([7, 0])` is the same
   stream as `default_rng(7)`, and `[s]` equals `[s, 0]`. Any future key scheme
   that can end in 0 can collide with another stream.

### Extension points (documented, not built)

- **New randomness gets a new stream, never `sim.rng`.** A future system,
  scenario rule or intervention should draw from its own generator with seed
  material `[seed, k]` for an unused `k` (or a NumPy spawn of one), stored as a
  new `rng` row in the inventory so snapshots carry it. Then adding it, or
  switching it off, moves nothing that exists today. Interventions in
  particular should draw from `[seed, k_interventions, n]` keyed by the
  intervention's own index, so applying one does not shift another's dice. (The
  intervention still changes the world, so the systems that react to it will
  of course play out differently.)
- **Per-entity streams for persistent identity.** If characters must keep their
  fate across scenario edits, their personal dice must not come from a
  sequential stream. NumPy's `SeedSequence(entropy, spawn_key=(entity,))`, which
  the Rust port implements exactly, gives each person or household an
  independent, addressable stream. Moving existing draws onto such streams
  changes the reference's outcomes, so it is a design decision for later, not a
  port detail.
- **Scenario edits after generation.** Custom households, custom stats or a
  chosen strain can be applied as edits to the generated tick-zero state (the
  B1 snapshot is exactly that state, typed and validated) rather than as inputs
  to the generator, which keeps every generated entity where it was.
- **Branching timelines.** A branch is a snapshot plus the tick it was taken at.
  The generator positions are part of it, so two branches from the same point
  replay identically until an intervention differs. Mid-run snapshots are B3's
  work (B1 exports at tick zero only; exporting a stepped Sim is refused today
  because mid-run caches are not yet in the inventory).
- **Person ids** are dense indices fixed at setup (no one is born mid-run), so
  persistent tracking can use them within a run and across branches of it.

### Concerns for the reviewer

- The reference's dice coupling (items 1 to 4 above) limits how far
  customisation can go without changing outcomes. Each change that removes a
  coupling must be a reviewed behaviour change of the Python reference first,
  then ported.
- **`combat.py:300` sorts distances with NumPy's unstable `argsort`**, and the
  order decides which zombie each approach shot targets, so it decides later
  draws. Equal distances (zombies on the same point) take NumPy's sort
  implementation's order, which can depend on the CPU's SIMD sort dispatch. B3
  has to reproduce NumPy's order exactly or show ties cannot happen.
- Outside the RNG, the engine uses NumPy's vectorised `np.exp` (SIMD, which
  differs from libm by 1 ULP in about 5% of inputs) alongside `math.exp`; B3
  has to match whichever each site uses.

## 6. Risks and open items

- **Other platforms' maths library.** `normal`'s wedge test and tail,
  `exponential`'s tail and every `lognormal` value call `exp` or `log1p`. Rust
  calls the platform libm (glibc here, like NumPy). Android's bionic and Apple's
  libm can differ from glibc in the last bit for some inputs: a `lognormal`
  value would differ by 1 ULP, and very rarely a wedge test would flip and
  change every later draw. Not measured on a phone yet. Before the phone build,
  vendor one deterministic `exp`/`log1p` in the engine and check it against the
  golden file; if it can't match glibc on every recorded value, that needs a
  decision.
- **The Python reference is itself only bit-exact on x86-64 Linux.** NumPy's
  compiled code computes `low + range * u` and `loc + scale * z`; a compiler
  that fuses those into one multiply-add (common on ARM) gives different last
  bits. NumPy's x86-64 build does not fuse, and Rust never fuses; parity is
  defined against x86-64 Linux, which CI uses.
- **NumPy's vector maths depends on the CPU.** NumPy dispatches `np.power`,
  `np.exp` and friends to AVX-512 kernels when the CPU has them, and those give
  other last bits. CI caught this in B2's own tooling: the golden script built
  one case's weights with `10.0 ** array`, and a runner without AVX-512 produced
  a different weight. That case is now built from draws, powers of two and
  left-to-right sums only; the golden check passes with and without AVX-512
  (`NPY_DISABLE_CPU_FEATURES="AVX512_ICL AVX512_SPR X86_V4"`), and so does the
  continuation check, i.e. the engine's first ticks drew identically. The engine
  itself uses `np.exp` and `np.power` on arrays (e.g. zombies.py:198, 725), so
  the Python reference may not be bit-identical across x86 CPUs over long runs.
  B3 must pin down which kernel the reference uses and match it.
- **NumPy version.** The golden files are NumPy 2.5.3's and the test asserts the
  version. A NumPy upgrade must re-run `rng_golden.py check`; a changed answer
  there means NumPy changed an algorithm, and the Rust port must follow it
  before the reference moves.
- **Not exercised:** `choice` with a float32 `p`, NaN arguments, and seeds wider
  than 64 bits; none occur in the engine.
- **Old checkpoints** build fresh generators mid-run when they lack an attribute
  (checkpoint.py). The Rust engine will only load current snapshots.
- **Tooling fix.** B1's snapshot reader built each restored generator as
  `PCG64()` (seeded from OS entropy) before overwriting its state. The draws were
  exact, but the seed sequence was random; it is now `PCG64(0)`.
