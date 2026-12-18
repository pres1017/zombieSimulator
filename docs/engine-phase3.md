# Engine phase 3, milestone A: routing in Rust

> **Superseded parity rules (18 Dec 2026).** The exact-match contract below was milestone A's
> and stays as its record. For all remaining work, [rust-migration-priorities.md](rust-migration-priorities.md)
> replaces every Python-parity requirement: Python is a reference, not a specification.

The goal of milestone A: start the Rust engine with the road network and route search,
the part Phase 2 found behind the slowest tick (seed 1, tick 5306). The port has to give
the Python router's answers exactly. Python–Rust comparison tooling, deterministic tests
and release-build measurements come with it, so later milestones can reuse them. The
Python engine and the browser viewer are unchanged. Only routing is ported, so nothing
here claims a whole-engine speed-up.

- Branch `claude/project-thread-as46hs`, from `simulation-mobile` at `a397415`. That is
  the reference SHA: the Python engine every fixture was recorded from. `simulation`
  (`2345936`) is untouched.
- Rollback point: `a397415`. Milestone A adds files and changes none of the engine's.
  The only edit to an existing file is one line in `.gitignore`.
- Machine for every measurement: a cloud VM with 4 vCPUs (Intel Xeon @ 2.10 GHz), Linux,
  Python 3.13.18, NumPy 2.5.3, SciPy 1.18.1 and Rust 1.97.0. Every run is single-threaded
  with `OPENBLAS_NUM_THREADS=1`.

Milestone B1 (the county at tick zero, read and written by Rust) is written up in
[engine-phase3-b1.md](engine-phase3-b1.md). Milestone B2 (the engine's random numbers in
Rust, bit for bit) is written up in [engine-phase3-b2.md](engine-phase3-b2.md).
Milestone B3a (configuration, strain and geography built natively by `zsim init`, compared
stage by stage) is written up in [engine-phase3-b3a.md](engine-phase3-b3a.md), with the
behavioral-equivalence amendment that applied from B3b to C3 (now superseded by
[rust-migration-priorities.md](rust-migration-priorities.md)).

## Status

| Item | Status |
|---|---|
| Rust workspace `rust/` (`sim-core`, `sim-cli`), lockfile, fmt/clippy clean | done |
| Fixture format, Python exporter, Python replay, regeneration check, cross-engine compare | done |
| Router port: graphs, Dijkstra, cache, walking reach and retry, closures, `max_nodes` | done |
| Parity: 20 edge-case fixtures (caches 0, 1, 150, 2,500), a mid-run trace and 3 county traces | **pass**: every answer, and every per-call search count at the recorded cache size |
| Comparator catches a deliberately changed route, distance or search count | **pass** (Rust and Python tests) |
| Release-build comparison with Python on the Phase 2 spike workload | **done**, below |
| CI (`.github/workflows/phase3.yml`: fmt, clippy, Rust tests, Python fixture tests) | **pass** on GitHub for `8b8ef8d` and `9ae6044` |
| Review round 1 (Preston, at `49fd6d0`): mid-run traces start with no trees; Python replay checks search counts per call | **fixed**, with regression and negative tests (below) |
| Independent review (a separate agent, against `world.py` and SciPy's source) | **pass**: no answer-changing bugs. It replayed 400 more random graphs in 6 modes and 3 million hypot pairs, all equal. Its robustness findings are fixed: malformed fixtures and maps are refused instead of panicking or looping, an unanswered call counts as a mismatch, and `zsim replay` exits 1 when the graphs differ |
| `sim-core` compiles for `aarch64-linux-android` and `aarch64-apple-ios` (`cargo check`) | **pass**; not built into an app, not run on a phone |
| Seeds other than 1, severe strain, days other than 0 and 18 | untested |
| Whole-engine timing in Rust | not applicable: only routing is ported |

## What's here

```
rust/Cargo.toml                 workspace; release profile: opt 3, 1 codegen unit, thin LTO
rust/sim-core/src/csr.rs        the reversed graphs, built as SciPy builds them
rust/sim-core/src/dijkstra.rs   single-source Dijkstra in SciPy's order
rust/sim-core/src/router.rs     the Router port; hypot as Python computes it; batching
rust/sim-core/src/roads.rs      roads from a map's world.npz
rust/sim-core/src/npz.rs        .npz/.npy reader (zip, inflate, CRC-32)
rust/sim-core/src/fixture.rs    .zsfx reader and writer
rust/sim-core/src/replay.rs     replay a routing fixture, compare, report the first mismatch
rust/sim-core/tests/            Rust against the committed fixtures, negative controls
rust/sim-cli/src/main.rs        zsim replay | check-map | check-hypot
rust/sim-cli/src/measure.rs     wall, CPU, peak RSS, allocation counts
tools/phase3/zsfx.py            .zsfx in Python
tools/phase3/export_routing.py  cases | trace | replay | check | compare
tools/phase3/bench_routing.py   alternating Python/Rust benchmark
tests/phase3/routing/*.zsfx     edge-case fixtures (1.3 MB), tests/phase3/hypot_navarro_4096.zsfx
tests/test_phase3_routing.py    Python side: regenerate, replay, negative controls, compare
docs/phase3-fixture-format.md   the file format
docs/engine-phase3/*.json       benchmark results behind the tables below
```

`sim-core` depends on `serde_json` (fixture headers) and `miniz_oxide` (pure-Rust inflate,
for `world.npz`). It has no platform code and needs no Python.

## Reproduce

```bash
# Rust: build, lint, test (the tests replay every committed fixture at caches 0/1/150/2500)
cd rust && cargo fmt --check && cargo clippy --all-targets --release -- -D warnings && cargo test --release && cd ..

# Python: the edge cases regenerate bit for bit; Python replays them; negative controls
pip install numpy==2.5.3 scipy==1.18.1 pyyaml pytest
OPENBLAS_NUM_THREADS=1 python -m pytest -q tests/test_phase3_routing.py
OPENBLAS_NUM_THREADS=1 python tools/phase3/export_routing.py check

# County traces (kept out of Git: 0.7-6.6 MB each). Record them from the reference engine:
OPENBLAS_NUM_THREADS=1 python tools/phase3/export_routing.py trace -c configs/navarro.yaml --seed 1 --to-tick 288 -o county_s1_0_288.zsfx
OPENBLAS_NUM_THREADS=1 python tools/phase3/export_routing.py trace --checkpoint gen_0005184.ckpt.gz --to-tick 5310 -o s1_day18_5185_5310.zsfx
OPENBLAS_NUM_THREADS=1 python tools/phase3/export_routing.py trace --set county.population=6000 --set strain.enabled=false --seed 1 --to-tick 576 -o small_s1_0_576.zsfx

# Rust answers them and compares, then Python checks Rust's answers independently
rust/target/release/zsim replay s1_day18_5185_5310.zsfx --answers rust_answers.zsfx
python tools/phase3/export_routing.py compare s1_day18_5185_5310.zsfx rust_answers.zsfx
rust/target/release/zsim check-map maps/navarro s1_day18_5185_5310.zsfx   # Rust's own map reading gives SciPy's graphs

# Benchmarks (about 3 minutes each)
OPENBLAS_NUM_THREADS=1 python tools/phase3/bench_routing.py s1_day18_5185_5310.zsfx --out bench/day18 --repeat 3
OPENBLAS_NUM_THREADS=1 python tools/phase3/bench_routing.py county_s1_0_288.zsfx --only warm150 warm2500 warm_batched --out bench/day0
```

The traces and the day-18 checkpoint (`gen_0005184.ckpt.gz`, SHA-256 `244a11b4…cf99`,
from the Phase 2 seed-1 soak) are kept in the project's files under
`engine-phase3/fixtures/`. Their SHA-256s:

| file | SHA-256 |
|---|---|
| `s1_day18_5185_5310.zsfx` | `24565db47b633c770c9daf2aa3f3c113692fe240ace5fc23b689c2fb51599f88` |
| `county_s1_0_288.zsfx` | `82a957a41ee90f999e71ed45a4871d01bd8aacc12c98ff7d0d298273b1ddf204` |
| `small_s1_0_576.zsfx` | `69fa1493a6fdd659b44ead2ae259ffdd630477b1c7fe6ab69447256396d89f8f` |

Re-recording a trace changes only its `created` time. The trace headers record the
engine's SHA, the map and config hashes and the seed.

## The workload

Phase 2 found that tick 5306 is when about 3,000 walks start at once. On seed 1 that is
elapsed day 18.42, 06:10, calendar day 19. A run starts at 20:00 on day 0, so tick *t*
is *t*×5 minutes after that. The trace confirms it:

| | trace from `gen_0005184` (ticks 5185–5310) |
|---|---|
| router calls in the 126 ticks | 23,419 (6,687 paths, 16,732 distances, no closures; 7 roads closed from earlier) |
| tick 5306 | **13,030 calls, 5,315 searches** at 150 trees (Phase 2 reported 5,315) |
| engine time at tick 5306 while recording | 8.19 s (Phase 2: 8.55 s) |
| the next slowest ticks | 189 and 187 searches |

Most of the spike's calls come from `actions.py: _walk_roads`. Each walk asks for four
walking distances, from both ends of the walker's road to both ends of the destination
road, and then for one path. That makes two destination trees per walk: 2,532 distinct
destinations at the spike, each a walking search of at least 3 km.

The day-0 trace (`configs/navarro.yaml`, seed 1, ticks 1–288) covers the evacuation:
33,965 calls, 6 crash closures and 2,464 searches at the default 2,500 trees. The small
trace is the 6,000-person generated county used in CI-sized tests.

## Parity

Router answers are compared exactly: paths node for node, `None` against a path, and
distances bit for bit (`inf` equals `inf`). Separately, the number of searches each call
runs is compared with the number Python ran, call by call, when the replay starts at the
trace's start with its recorded cache size. Both Python's `replay` and `zsim replay` report
the first call whose count differs and exit 1. Search counts check the cache, not the answers.

Every trace starts with no route trees cached, including one recorded mid-run. Before review
round 1, a trace started with `--record-from` kept the trees cached during the unrecorded
steps, so its recorded counts couldn't be replayed (20 recorded against 50 replayed, with
equal answers). Recording now drops those trees at the boundary and keeps closures, graph
version and capacity. That changes no answer of the run being recorded. The existing traces
were unaffected: they start at tick 0 or from a checkpoint, which holds no trees.

| fixture | calls | answers | searches per call | graphs (CSR) equal SciPy's |
|---|---|---|---|---|
| 5 edge cases × caches 0/1/150/2,500, both tree stores | 8–256 per file | match | match | yes |
| `s1_day18_5185_5310` (cache 150) | 23,419 | match | match (8,717) | yes |
| `county_s1_0_288` (cache 2,500, 6 closures) | 33,965 | match | match (2,464) | yes |
| `small_s1_0_576` (cache 2,500) | 11,072 | match | match (456) | yes |
| `midrun_small_s1_130_150` (cache 2,500, recorded from tick 130; committed) | 259 | match | match (50) | yes |
| the three traces, batched (below) | | match | n/a | |
| straight-line distance (`hypot`), 1,000,000 Navarro node pairs | | **all equal** | | |

Python's `compare` also read Rust's answer files for all three traces, one by one and
batched, and found no difference. That check doesn't use the Rust comparator at all.

The edge cases cover:

- `grid_ties`: a 6×6 grid with 100 m streets, full of equal-cost routes.
- `dups_zero_oneway`: duplicate edges, a zero-length edge, a self loop, a one-way street,
  an island and an isolated node.
- `closures`: closing and reopening roads, closing both directions, and closing an
  already closed road.
- `walk_reach`: a winding road where the cut-off search misses the walker, then the
  whole-map retry, then a second miss.
- `max_nodes`: a 4,100-node chain, so routes longer than 4,000 nodes and explicit limits.

`src == dest` is covered in several cases.

**Negative controls.** These pass in both languages:

- Changing one node of one recorded route is reported at that call.
- Moving a distance by one unit in the last place is reported at that call.
- Adding one search to a call's recorded count is reported.
- `compare` flags an edited answer file.

**Known difference (no effect on any map).** SciPy adds three or more duplicates of one
directed edge after an unstable sort. Float addition depends on order, so that sum can't
be promised; Rust adds duplicates in edge order. Two duplicates (covered) agree exactly.
Navarro and East Navarro have no duplicate edges (`zsim check-map` and
`Roads::report` count them).

## Decisions

1. **Port the behaviour, not just the result.** The Rust Dijkstra reproduces SciPy's
   method:
   - a binary heap of (distance, node) that settles the smallest distance first and, on
     ties, the largest node id first;
   - strictly-smaller relaxation, so the predecessor is set on each improvement;
   - an inclusive limit, and stale heap entries skipped when popped.

   This gives SciPy's predecessor tree, ties included, which matters because a route's
   tie-break decides which street a character walks down. The graph is built the way
   `csr_matrix` builds it:
   - reversed edges;
   - columns sorted within each row;
   - duplicates added in the weight's own type (`f32` for driving times);
   - explicit zeros kept;
   - weights then read as `f64`.

   Distances are stored as `f32` and predecessors as `i32`, as Python stores them.
2. **`hypot` matches Python's bit for bit.** Walking searches stop at
   `max(3 km, 3 × straight-line distance)`. The platform `hypot` differed from Python's
   `math.hypot` on 5,598 of 1,000,000 Navarro pairs. That would only change where a search
   stops, never an answer (see 3), but it would break search-count parity. `router::hypot`
   computes an exact sum of squares plus one fused-multiply-add correction, and matched all
   1,000,000.
3. **Answers don't depend on the cache. This finding shapes later milestones.** A search
   cut off at a limit settles every node within it in the same order, with the same
   predecessors, as a whole-map search: entries beyond the limit are never pushed, and they
   would only have been popped after every entry within it. So `path` and `distance` are a
   function of the roads, the closures and the request alone. A property test checks this
   on 400 random graphs full of ties against whole searches and Bellman-Ford. The recorded
   traces agree at every cache size from 0 to 2,500. **The Rust engine may therefore choose
   its cache size, tree layout, eviction or batching per device without changing a story.**
   Phase 1 had seen the same thing empirically (cache 50–2,500 never changed events).
4. **Search state is stamped with a generation, not cleared.** SciPy allocates and fills
   two whole-map arrays per search. Rust reuses its arrays and resets only the nodes a
   search touches, so a short walking search costs only what it reaches.
5. **Compact trees.** A whole-map tree is stored as Python stores it (8 bytes a node,
   215 KB on Navarro). A cut-off walking tree keeps only the nodes it reached (12 bytes
   each). At 2,500 trees the cache held 238 MiB compact and 514 MiB dense (`--store dense`
   gives Python's layout), with the same answers.
6. **Queue choice was measured.** Two other priority queues were tried on the day-18 trace
   and dropped:
   - a 4-ary heap that lowers keys in place (each node queued once) was 1.8× slower, and
     only 4% of SciPy-style entries go stale here;
   - a 4-ary heap of the same lazy entries was 1.35× slower.

   `std::collections::BinaryHeap` with the (distance, node) order packed into one `u128`
   key was the fastest. All three gave identical answers.
7. **Determinism.** Nothing iterates a hash map. The cache is a linked list over slots,
   found through a table indexed by (destination, mode). Batches group requests with a
   stable sort and answer them in caller order. Arithmetic types follow Python's: the `f32`
   difference of coordinates, `f64` searches and `f32` results.
8. **No new abstractions for later milestones yet.** There is one error type
   (`sim_core::Error`, a message), no traits over the router, no threads and no `unsafe`
   outside the CLI's counting allocator. Fixtures are a small versioned binary format: a
   JSON header plus raw little-endian arrays (`docs/phase3-fixture-format.md`). Both
   languages read it without extra dependencies, and the same format can carry later
   subsystems' traces (new `schema` values).
9. **Batching is an experiment, not the engine's behaviour.** `Router::answer_batch`
   answers a tick's calls (between closures) together. It runs one cut-off search per
   destination and mode, reaching as far as the farthest request needs, plus one whole-map
   search when any request misses. The answers are those of one-by-one calls (checked on
   all traces). The engine asks one call at a time today, each decision before the next, so
   using this needs the tick to gather its route requests first. That is a design question
   for milestone B (below). Calls also depend on each other within a walk: in
   `_walk_roads`, four walking distances pick which of the two destination nodes the
   following `path` goes to. A trace replay already knows that choice; a live batch doesn't.
   Live batching must answer the distances first and then make the path request the engine
   would make, in the engine's decision order. Batching the four distances and then the
   paths is one way; whatever is batched must not change which request comes next.

## Benchmarks

Each number is the median of 3 runs. Python and Rust ran alternately, each in a fresh
process, on the same fixture and machine, with the Rust release build (`build_profile:
release`). "Run" is only answering the calls. Reading the fixture (Python 2.7–3.6 ms, Rust
4.6–6.9 ms) and building the router (Python 3–6 ms, Rust 3–6 ms) are timed separately and
excluded. CPU time matched wall time within 1% in every run. Raw results:
`docs/engine-phase3/bench_day18.json` and `bench_county_day0.json`, measured at `9ae6044`.

**Day-18 spike trace.** *Cold* means the replay starts at tick 5306 with no cached trees
(ticks 5306–5310). *Warm* means the whole 126 ticks, with trees cached by the ticks before.

| scenario | searches | Python run | Rust run | Rust ÷ Python | tick 5306: Python → Rust | peak RSS: Python → Rust |
|---|---|---|---|---|---|---|
| cold, 150 trees | 6,006 | 4.53 s | 2.41 s | 0.53 (1.88× faster) | 4.17 → 2.23 s | 107 → 33 MiB |
| warm, 150 trees | 8,717 | 5.73 s | 3.03 s | 0.53 (1.89×) | 3.97 → 2.11 s | 107 → 34 MiB |
| cold, 2,500 trees | 3,231 | 3.18 s | 1.84 s | 0.58 (1.73×) | 3.00 → 1.73 s | 598 → 258 MiB |
| warm, 2,500 trees | 4,287 | 3.82 s | 2.25 s | 0.59 (1.70×) | 2.63 → 1.58 s | 595 → 266 MiB |
| Rust, 2,500 trees stored densely | 4,287 | | 2.10 s | | → 1.42 s | → 532 MiB |
| Rust batched, cold, no cache | 3,261 | | **1.46 s** | | → **1.30 s** | → 17 MiB |
| Rust batched, warm, no cache | 6,629 | | 2.18 s | | → 1.32 s | → 18 MiB |

The Rust replay allocated 41k–72k times per run, mostly the cached trees, with a heap peak
of 27 MiB at 150 trees and 262 MiB at 2,500. Python's peak RSS includes the interpreter,
NumPy and SciPy (about 100 MiB before any tree).

**Day-0 trace** (288 ticks, 6 closures): Python 3.01 s and Rust 1.46 s at 150 trees
(2.05×); Python 2.44 s and Rust 1.23 s at 2,500 (1.98×). Batched it took 2.27 s and 6,995
searches. That is slower than one by one with a cache, because day 0 asks for the same
destinations tick after tick, and the batch measurement keeps nothing between ticks.

**Startup:** reading the roads from `world.npz` takes 10–13 ms in Rust (Python's `np.load`
of the same arrays takes 61–66 ms, including the NumPy import). Building the router from a
fixture takes 3–6 ms in both languages. The first Rust version was slower here (9 ms):
every initially closed road rebuilt the graph. It now rebuilds once
(`Router::set_blocked_many`) and builds the CSR with two counting sorts.

What this does and doesn't say:

- The routing kernel is 1.7–2.1× faster in Rust. That is modest because SciPy's Dijkstra
  is already compiled C++ doing the same heap work: 50.7 million heap pops and 110 million
  edge relaxations on the day-18 trace at 150 trees. The rest is likely Python's per-call
  overhead (validation and an `f64` copy of the graph, whole-map array fills and `f32`/`i32`
  copies per search), but that split was not measured.
- **Routing is about half of the spike tick, not all of it.** Python's engine took 8.19 s
  for tick 5306, and its routing replay 3.97–4.17 s. The rest of that tick (decisions,
  waypoints, everything around the calls) is not ported, so these numbers say nothing about
  a whole Rust tick.
- At the spike, Rust spends **2.1–2.2 s at 150 trees and 1.6–1.7 s at 2,500** on routing
  alone. The phone target for a cold 12-tick wake is under 3 s. A wake that lands on a
  spike like this would spend most of that budget on routing, before the rest of the tick
  and before a phone's slower cores. The kernel port alone does not remove this risk; the
  recommendations below are about doing fewer searches.

## Risks and bottlenecks

1. **Spike-tick routing still costs about 1.3–2.2 s in Rust.** The cause is volume: two
   walking trees of at least 3 km per walk, and 2,532 destinations at once. A faster heap
   won't fix it (decision 6); fewer searches can.
2. **Memory at large caches.** 2,500 compact trees hold 238 MiB, close to the 300 MiB
   typical-memory target by themselves. A phone build should use a smaller cache or a
   smaller tree. Predecessors could be stored as a 1-byte index into the node's edge list.
   Answers don't depend on the cache (decision 3), so this is a free choice.
3. **The reference depends on SciPy's internals.** Tie order comes from `std::priority_queue`
   plus strictly-smaller relaxation. A SciPy release that changes this would change Python's
   answers, and the fixtures would show it. CI pins NumPy 2.5.3 and SciPy 1.18.1.
4. **Coverage.** Only seed 1 is covered (days 0 and 18) plus the small generated county.
   Severe strain, other seeds and late-game closures are untested. The county traces are
   regenerated by command; CI doesn't regenerate them (the checkpoint is 36 MB).
5. **Hardware.** All numbers come from a cloud Xeon at 2.1 GHz. Phone timings are untested,
   and the Android and iOS targets were type-checked, not built or run.
6. **Benchmark noise.** Repeat runs differed by up to 10% (for example 2.83–3.15 s). All
   comparisons alternate engines and report medians of 3.

## Recommendations for milestones B–E

- **B (agents and decisions): make route requests two-phase where the order allows.**
  The order does not always allow it: in `_walk_roads` the four distances decide the path
  request (decision 9). If a
  tick first collects the walks it starts and then asks for their routes together, batching
  cut the cold spike from 2.23 s to 1.30 s with identical answers and no cache. Batching
  should consult the cache for its misses only, so steady days like day 0 don't lose the
  cache (2.27 s batched against 1.23 s cached). This changes code structure, not behaviour:
  Python could adopt it first and keep the fixtures equal.
- **B: decide on the walking-route query. This is Preston's call.** `_walk_roads` asks for
  four distances to both ends of the destination road and so builds two trees per walk. A
  single search from the destination point would halve the searches. But it accumulates
  distances in a different order, so ties and last-bit rounding could choose different
  streets: a behaviour change. It would need doing in Python first, with the fixtures
  re-recorded and an approved story diff. Not done here.
- **B: port the rest of the spike tick next to the router** (walk planning, waypoint lists,
  the decision loop around them). Then measure whole ticks with the same record-and-replay
  method, extended to a `tick` schema.
- **C–E: pick the cache per device** (size and compact or dense) from measured memory, not
  for behaviour (decision 3). Keep single-threaded: nothing here needed threads. Running
  separate destinations in parallel within a batch would be the natural later step, and it
  is deterministic.
- **Every milestone: reuse the method.** Record the Python engine's inputs and outputs as
  a `.zsfx` schema, replay them in Rust, compare exactly, report the first mismatch with a
  replay command, add a negative control and keep the regeneration check in CI.

## Progress record (for a resumed session)

- Done: everything in the Status table marked done or pass. Benchmarks were measured at `9ae6044`; later commits only harden input checks and docs.
- First mismatch: none. Every fixture passes, both languages.
- Next task: review of milestone A. Nothing from milestone B has been started.
- Scratch locations (container, not durable): a reference worktree at `/home/user/ref`
  (`a397415`) and traces in `/home/user/p3/fx`. Durable copies are in the project's files,
  `engine-phase3/`.
