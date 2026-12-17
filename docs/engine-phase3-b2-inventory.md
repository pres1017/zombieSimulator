# Engine phase 3, milestone B2: random-number inventory (full findings)

The working notes behind [engine-phase3-b2.md](engine-phase3-b2.md): how the
inventory was made, every stream, every method and form, and every ordering
hazard found. Line numbers are those of `zombiesim/` at `simulation` @ 2345936
(identical to `simulation-mobile` @ 0503863). The tables themselves are
`tools/phase3/rng_streams.tsv` and `tools/phase3/rng_draw_sites.tsv`, and
`tests/test_phase3_rng.py::test_draw_site_inventory_covers_every_engine_draw`
keeps the draw-site table complete.

Files: `rng_streams.tsv` lists 20 generator constructions. `rng_draw_sites.tsv` has 449 runtime draw-call rows, ordered by file, then line, then Python evaluation order within a line. This file is the summary.

## How this was built

1. **Static scan.** An AST walk over `zombiesim/*.py` collected every call to `random uniform normal integers choice shuffle permutation permuted lognormal exponential spawn standard_normal poisson binomial gamma beta geometric bytes standard_exponential triangular` whose receiver is a generator expression. The receivers that occur are `rng`, `sim.rng`, `self.rng`, `self.sim.rng`, `urng`, `self._u` and `np.random.default_rng(...)`. For each call the scan recorded the enclosing qualified function, enclosing loops and comprehensions, enclosing `if`/`IfExp` tests, and short-circuit `and`/`or` positions. A second scan listed every binding and parameter named `rng`, plus every call that passes a generator: `_weighted_pick(sim.rng)`, `A.locate/through/damage(rng)`, `at_wall(..., rng)`, `dress/arm_melee(kit)`, `_bodies(H, rng.spawn(1)[0])`, `household_sizes(rng)`, `place_by_schedule(..., rng)`, `wobble(..., rng)`, `Vehicles(..., rng)` and `Zombies(..., rng)`.
2. **Dynamic trace.** I monkeypatched `np.random.default_rng` in a separate process, so nothing in the repository was modified (bytecode writing was off). Each generator was wrapped and every draw recorded its call site, its call chain, argument types and shapes, and the tick of day. There were three runs:
   - `configs/small.yaml` for 100 days
   - `small.yaml` with `run.seed=3 restore.on=true` for 60 days
   - `configs/navarro_east.yaml` (a map county) with `run.seed=2` for 30 days

   The runs exercised **400 of the 420 distinct (file, line, method) runtime sites**. Every traced site resolved to the same stream as the static analysis (0 mismatches). The 20 sites that never fired are marked `NOT exercised in traced runs` in the notes column:
   - actions.py:560, 592
   - checkpoint.py:112
   - combat.py:502, 514, 617
   - intents.py:312
   - know.py:101
   - mood.py:315
   - rule.py:422
   - sim.py:536
   - social.py:712
   - worldgen.py:577 (x2), 618 (x3), 665, 667, 668 (x2)
   - zombies.py:677, 680. These two are gated by `zombies.cohesion_prob`, which defaults to 0.
3. **Set-order audit.** I ran the engine's own `tools/order_audit.py` on `small.yaml` with seed 2, writing output to `/tmp`. It checkpointed at ticks 2880 and 8640, scrambled every set (20,714 and 28,427 sets), and compared the next 288 ticks against an unscrambled copy, 2 shuffles each. All 4 of 4 windows were identical in events, state and the positions of all 8 held generators.

## Confirmations requested

- **Only `numpy.random.Generator` over PCG64.** Every construction is `np.random.default_rng(<seed material>)` or `Generator.spawn`. The engine never calls legacy `np.random.<dist>()` and never constructs a `RandomState`. `replay.py:83` only has an `isinstance(v, np.random.RandomState)` branch in the state hasher.
- **Python `random` is NOT entirely absent.** `zombiesim/replay.py:197-209` `scramble_sets()` does `import random; random.Random(seed).shuffle(items)`. This is the set-order audit helper used by `tools/order_audit.py` and the replay tests. It is seeded and is never on the `Sim.run` path, so it is excluded from `rng_draw_sites.tsv`.
- **Build-time tools.** Their draws are listed in the last section only.

## Streams (detail in rng_streams.tsv)

All seed material is a list `[a, b]` passed to `SeedSequence`. Each element becomes one or more uint32 entropy words: `[seed, k]` gives the words `[seed, k]` when seed < 2**32, and `[seed_lo, seed_hi, k]` above that (verified: `SeedSequence([2**33+5,7])` == `SeedSequence([5,2,7])`). Seeds must be non-negative.

| # | stream_id | seed material | built at | lifetime | in tickzero |
|---|---|---|---|---|---|
| 1 | strain.rng | [seed,99] | strain.py:78 | setup, discarded (not built if strain.enabled=false) | no |
| 2 | **sim.rng** | [seed,7] | sim.py:98 | whole run | **yes** (`rng`) |
| 3 | worldgen.rng | [world_seed,11] | sim.py:107 | setup, only for generated (non-map) counties | no |
| 4 | population.rng | [seed,22] | sim.py:108 | setup | no |
| 4a | population.bodies | spawn #1 of [seed,22] (spawn_key (0,)) | population.py:440 | setup | no |
| 4b | population.kit | spawn #2 of [seed,22] (spawn_key (1,)) | population.py:443 | setup | no |
| 5 | vehicles.init | [seed,33] | sim.py:117 | setup (not stored) | no |
| 6 | zombies.init | [seed,44] | sim.py:118 | setup (not stored) | no |
| 7 | **specials.rng** | [seed,55] | specials.py:42 | whole run | **yes** |
| 8 | **specials._u** | [seed,56] | specials.py:43 (also checkpoint.py:120) | whole run | **yes** |
| 9 | sim.urng | [seed,44] | sim.py:174 | setup, 3 draws | no |
| 10 | mood.init | [seed,31] | mood.py:45 | setup, 1 draw | no |
| 11 | stealth.init | [cfg.run.seed,4242] | stealth.py:40 | setup, 1 draw | no |
| 12 | **evacuation.rng** | [seed,89] | evacuation.py:14 | whole run | **yes** |
| 13 | **util.rng** | [seed,55] | utilities.py:45 | whole run | **yes** |
| 14 | **supplies.rng** | [seed,77] | supplies.py:42 | whole run | **yes** |
| 15 | **recovery.rng** | [seed,91] | recovery.py:31 | whole run | **yes** |
| 16 | **restore.rng** | [seed,41] | restore.py:43 | whole run (drawn only if restore.on) | **yes** |
| - | checkpoint.legs | [seed,45] | checkpoint.py:112 | only when loading a checkpoint without `Z._legs_u` | no |
| - | zombies.fallback | `default_rng(0)` (int, not a list) | zombies.py:54 | dead path (rng always passed) | no |

- **The 8 held generators.** I confirmed them by running `replay.rng_states()` on a freshly built Sim. It reported `rng`, `specials.rng`, `specials._u`, `evacuation.rng`, `util.rng`, `supplies.rng`, `recovery.rng` and `restore.rng`. That matches `tools/phase3/state_inventory.tsv` rows 14, 223, 224, 591, 606, 657, 671 and 691, where the paths are `sim.rng`, `sim.specials.rng`, `sim.specials._u`, `sim.evacuation.rng`, `sim.util.rng`, `sim.supplies.rng`, `sim.recovery.rng` and `sim.restore.rng`. No other generator object is reachable from `sim` after `__init__`. Every setup-only stream is a local or argument and is garbage after construction.
- **No sim.rng draws during setup.** `sim.rng` makes no draws in `Sim.__init__` (traced): its first draw happens in the first `Sim.step`.
- **util.rng is already advanced at tick 0.** `Utilities.__init__` draws from it: `choice` for the presence level when `outside.presence == auto`, then `exponential` in `_storm_after(0)`, then `choice(cand, n, replace=False)` in `_hire_operators`.
- **`seed` vs `cfg.run.seed`.** `stealth.py:40` uses `cfg.run.seed`, while everything else uses `sim.seed = int(cfg.run.seed)`, which is set at `sim.py:95`. The two are always equal when `Stealth` is built: in `Sim.__init__`, and in `checkpoint.load` migrations, which run before `resume()` applies `--set` overrides. The stealth generator is used once and discarded, so a later `run.seed` override cannot desynchronise it.
- **`world_seed`.** `worldgen.rng` uses `cfg.county.world_seed` (default 1), not `run.seed`.
- **Seed 45 in the golden vectors.** `[seed,45]` (checkpoint.py:112) was added to `rng_golden.py`'s ENGINE_KEYS. The dead `default_rng(0)` fallback is covered by the golden file's int-seed-0 case.

## Counts: rows per stream x method (rng_draw_sites.tsv, static call sites)

| stream | random | uniform | normal | integers | choice | shuffle | permutation | lognormal | exponential | spawn | total |
|---|---|---|---|---|---|---|---|---|---|---|---|
| sim.rng | 130 | 28 | 18 | 14 | 13 | 5 |  | 1 |  |  | 209 |
| strain.rng |  |  | 2 |  |  |  |  |  |  |  | 2 |
| worldgen.rng | 18 | 72 |  | 7 | 6 |  | 1 |  |  |  | 104 |
| population.rng | 25 | 9 | 27 | 19 | 4 | 4 |  | 1 |  | 2 | 91 |
| population.bodies |  |  | 2 |  |  |  |  |  |  |  | 2 |
| population.kit | 4 |  |  |  |  |  |  |  |  |  | 4 |
| vehicles.init |  | 3 |  |  |  |  |  |  |  |  | 3 |
| zombies.init | 2 |  | 2 |  |  |  |  |  |  |  | 4 |
| sim.urng |  | 3 |  |  |  |  |  |  |  |  | 3 |
| specials.rng | 1 |  |  |  |  |  |  |  |  |  | 1 |
| specials._u | 1 |  |  |  |  |  |  |  |  |  | 1 |
| mood.init |  |  |  |  | 1 |  |  |  |  |  | 1 |
| stealth.init |  |  | 1 |  |  |  |  |  |  |  | 1 |
| evacuation.rng | 4 |  |  |  |  |  |  | 1 |  |  | 5 |
| util.rng | 6 | 2 |  |  | 2 |  |  |  | 1 |  | 11 |
| supplies.rng |  |  |  |  |  |  | 1 |  |  |  | 1 |
| recovery.rng | 2 |  |  |  | 2 |  |  |  |  |  | 4 |
| restore.rng | 1 |  |  |  |  |  |  |  |  |  | 1 |
| checkpoint.legs | 1 |  |  |  |  |  |  |  |  |  | 1 |
| **total** | **195** | **117** | **52** | **40** | **28** | **9** | **2** | **3** | **1** | **2** | **449** |

The next table shows traced call volume, summed over the three runs. It shows where the port's hot paths are.

| stream | random | uniform | normal | integers | choice | shuffle | permutation | lognormal | exponential | spawn |
|---|---|---|---|---|---|---|---|---|---|---|
| sim.rng | 11,145,991 | 1,070,558 | 56,158 | 6,626,778 | 3,371,728 | 15,680 |  | 4,601 |  |  |
| population.rng | 193,957 | 82,775 | 432,706 | 85,133 | 9,997 | 12 |  | 28,922 |  | 6 |
| worldgen.rng | 22,516 | 13,832 |  | 1,782 | 10,090 |  | 8 |  |  |  |
| util.rng | 6,341 | 326 |  |  | 6 |  |  |  | 17 |  |
| specials.rng / specials._u | 5,147 / 5,147 |  |  |  |  |  |  |  |  |  |
| others | small | | | | | | | | | |

`Social.gossip` (social.py:226, 228) and `Social._tell` (social.py:241) dominate sim.rng with about 4.7M draws. They are followed by `AI.decide` (ai.py:33, 596, 614, 702-818), `Mood._talk` (mood.py:259) and `combat.fight.lunge` (combat.py:601).

## Reconciliation with a grep count (`\.<method>\(`, zombiesim/*.py)

| method | grep, engine files | grep incl. osm_build/crop | rows here | build-time rows | explanation |
|---|---|---|---|---|---|
| random | 196 | 214 | 195 | 18 | grep +1: `ai.py:28` docstring (`rng.random()` in text) |
| uniform | 117 | 144 | 117 | 27 | - |
| normal | 52 | 52 | 52 | 0 | - |
| integers | 40 | 42 | 40 | 2 | - |
| choice | 29 | 34 | 28 | 5 | grep +1: `ai.py:28` docstring (`rng.choice(...)`) |
| shuffle | 10 | 11 | 9 | 1 | grep +1: `replay.py:209` is Python `random.Random.shuffle`, excluded |
| permutation | 2 | 2 | 2 | 0 | - |
| lognormal | 3 | 3 | 3 | 0 | - |
| exponential | 1 | 1 | 1 | 0 | - |
| spawn | 4 | 4 | 2 | 0 | grep +2: `sim.py:2453`, `sim.py:2498` are `self.Z.spawn(...)` (zombie spawner, not a generator) |
| power | 2 | - | 0 | - | `np.power` (zombies.py:198, 725), not a draw |
| standard_normal, poisson, binomial, gamma, beta, geometric, bytes, permuted, standard_exponential, triangular | 0 | 0 | 0 | 0 | never used |

The expected magnitudes in the brief (~215 random, ~145 uniform, ~42 integers, ~34 choice, ~11 shuffle) match the grep **including** osm_build.py (213/144/42/33/11 actual call sites, plus the docstring and replay hits). The runtime engine alone has 449 numpy draw sites.

## Method + form combinations actually used (this decides what must be ported)

- **`random`**
  - `random()` scalar (140 sites).
  - `random(size)` 1-D float64 vector (55 sites). The size is a Python int: `H.n`, `world.n_b`, `nf`, `cap`, `n`, or `len(x)`, which is often 0.
  - Never `dtype=float32`, never `out=`. Results are cast afterwards with `.astype(np.float32)` at zombies.py:67/77, checkpoint.py:112 and sim.py:2326 (on the uniform).
- **`uniform(low, high[, size])`**
  - Scalar (104 sites) or 1-D vector (13 sites, including the fixed sizes 2, 3 and 4 in worldgen).
  - low and high are always Python scalars. **Never array low/high.**
  - Verified: equals `low + (high-low)*random()` bit for bit.
- **`normal`**
  - `normal(loc, scale)` scalar (36 sites).
  - `normal()` with no args (strain.py:86).
  - `normal(size=cap)` keyword-only (zombies.py:55, 77).
  - `normal(loc, scale, n)` 1-D vector.
  - **`normal(0.0, 22.0, (len(ii), 2))` 2-D tuple size** (zombies.py:295), filled in C order.
  - **One array scale**: `normal(0.0, np.where(adult, 0.17, 0.12), n)` (population.py:63, setup, population.bodies stream). This is the only broadcast-array parameter in the engine.
  - Verified: `normal(l, s)` == `l + s*standard_normal()` (ziggurat).
- **`lognormal(mean, sigma)`**
  - Scalar only (population.py:255, sim.py:2200, evacuation.py:86).
  - Verified: equals libm `exp(normal(mean, sigma))`, i.e. `math.exp`. It does **not** equal `np.exp`: the vectorised SIMD `np.exp` differs by 1 ulp in about 5% of 2000 tries.
- **`exponential(scale)`**: scalar only (utilities.py:112). Verified == `scale*standard_exponential()`.
- **`integers`**
  - `integers(high)` scalar, `integers(low, high)` scalar, and `integers(0, len(farms), 24)` (sim.py:1519, the only vector).
  - **Never array bounds, never `endpoint=`, never `dtype=`** (default int64).
  - **No range reaches 2**32.** The largest is `integers(0, 10**9)` at sim.py:1515, and that result is never used: it is a "burn" draw.
  - Three sites pass a numpy `int8` scalar as `high`: `wb["floors"][b]` at population.py:396, 413 and sim.py:1722. The result is still int64.
  - Every range is < 2**32, so numpy takes the **32-bit bounded path, which consumes the PCG64 `has_uint32`/`uinteger` half-word buffer**. Verified: after `integers(0,10)` the state has `has_uint32=1`.
  - **`random()` does not touch that buffer.** After `integers(0,10); random()`, the random() returns the 2nd u64 of the stream and the buffered half survives for the next 32-bit draw. The port must model this buffer exactly. It is part of the 6-word state recorded in tickzero.
  - `integers(0,1)` and `choice(1)` consume nothing.
- **`choice`**
  - Scalar `choice(int, p=...)` (9 sites).
  - Scalar `choice(list, p=...)`:
    - list of 3 ints (population.py:202, 350; worldgen.py:720)
    - list of 4 ints (sim.py:1671)
    - list of 3 `np.int64` (population.py:128)
  - Vector `choice(int, n, p=...)` (mood.py:47) and `choice(list6, size=n, p=...)` (population.py:45).
  - Scalar `choice([-1, 1])` without p (actions.py:594, worldgen.py:706).
  - `choice(list('BCDHKLMRTW'), 3)`: a **str array**, size 3, no p (worldgen.py:593).
  - **`replace=False` (11 sites), never with p:**
    - a=int with size 12/16/20/k: rule.py:64, scarcity.py:224, 225, 345, worldgen.py:740, 762
    - a=1-D int64 ndarray with size k: recovery.py:106, 113, utilities.py:153
  - **Never `shuffle=False`, never a 2-D `a`, never `axis=`.**
  - p is a list, tuple or float64 ndarray (`w/w.sum()`, `odds[:,1]/sum`, `probs`).
  - Verified:
    - `choice(n)` == `integers(0,n)`, including state.
    - `choice(a, p=p)` == one `random()` per output and `cdf=cumsum(p); cdf/=cdf[-1]; searchsorted(u, 'right')`.
    - A degenerate p (e.g. [0,0,1]) still consumes the draw.
    - `choice(arr, k, replace=False)` == `arr[choice(len(arr), k, replace=False)]`.
  - The `replace=False, shuffle=True` algorithm is numpy's own branch (in numpy 2.x source, a set-based Floyd sampler followed by a shuffle of the result, or a tail partial shuffle when pop_size > 10000 and size > pop_size//50). My quick Python re-implementation of the Floyd branch with `integers(0, j+1)` + `shuffle` did **not** reproduce numpy's output, so port it from numpy's `_generator.pyx` and check it against golden vectors. Do not guess. With default configs every engine call is in the small-size branch.
- **`shuffle(x)`**
  - 1-D only: Python lists (6 sites: ints, `np.int32`, `(job, bid)` tuples, `_Fighter` objects) and int64 ndarrays (3 sites).
  - Verified: list and ndarray shuffles consume identically, and length 0 or 1 consumes nothing.
- **`permutation(n)`**: int argument only (supplies.py:169, worldgen.py:539). Verified == `shuffle(arange(n))`.
- **`spawn(1)[0]`**: twice at setup (population.py:440, 443). Verified: spawning does not advance the parent PCG64. The children are `SeedSequence(entropy=[seed,22], spawn_key=(0,))` and `spawn_key=(1,)`. Spawn keys survive pickling.
- **Zero-size draws** (`random(0)`, `normal(..,0)`, `uniform(..,0)`, `integers(..,0)`, `choice(a,0,replace=False)`) consume nothing. This was verified, and it matters: about 50 `size=len(x)` sites hit len 0.
- **Python evaluation order within a line**: arguments left to right, inner calls before outer, the `IfExp` test before its branch. Examples:
  - population.py:128 draws `integers` x3, then `choice`.
  - worldgen.py:716 `int(rng.integers(8,60)) if rng.random() < 0.45 else 0` draws `random` first.
  - sim.py:2676 draws the outer `np.where` arg vector, then the inner one; both are always drawn.

  rng_draw_sites.tsv orders same-line rows in evaluation order.

## Draws whose count depends on data

- **Rejection loops**
  - `AI.decide` `while kept is None` (ai.py:750) re-calls `_weighted_pick` (one `random()` each) whenever the chosen option's target lambda returns < 0. Those lambdas can themselves draw: `Sim.rural_target` makes 1 + 24 + len(s) draws or returns early.
  - `Actions._shoot_from_building` `while left > 0` (actions.py:813; draws at :826 and :837).
  - `worldgen` rural placement `while placed < rural_hh and tries < rural_hh*20` (worldgen.py:700). Every try draws choice + 2 uniform + choice. Successful tries draw 1-13 more, depending on the farm/house branch.
  - The worldgen hamlet search `for _ in range(200): ... break` (worldgen.py:394).
  - population `while len(members) < size` (population.py:138).
  - `Evacuation.step` `while queue head due`.
- **Draws inside a `key=` lambda** (one draw per element, in element order):
  - intents.py:141 and :160 (`max(able|..., key=...+rng.random())`)
  - mood.py:198 (`min(grown, key=...)`)
  - social.py:609 (`max(able, key=...)`)
  - population.py:407 (`sorted(candidates, key=-age+uniform(0,40))`)
  - scout.py:144: the `pick` lambda draws a `random(len(able))` vector each time it is called.
- **Variable-length vectors**: 49 `size=len(x)` sites, plus `size=min(k, len(pz))` (stealth.py:123) and `size=k`/`k2` choices.
- **Fixed-size but unconditional vectors**: `random(H.n)` x18 in `_perceive`/`know`/`refuge`/`_line_open_news`, and `random(world.n_b)` (sim.py:580) every night tick. These are drawn for the whole population even when few people are eligible.
- **Short-circuit and conditional draws**: 46 rows have a draw on the right of `and`/`or` (see the gate column, marked `And-shortcircuit after (...)`), plus many draws inside `if`/`IfExp` branches. For example, `Wounds.hurt` draws only if `dirty > 0`.
- **Per-entity loops with caps**: `Sim._decide` caps at 6000 people per tick (urgent first). Other caps include `callers[:5000]`, `short[:400]`, `sick[:200]`, `talkers[:20]`, `blds[:max_checked]`, `others[:12]` and `helpers[:4]`.
- **Burn draw**: sim.py:1515 `k = self.rng.integers(0, 10**9)` is drawn and never used. It must still be ported.

## Generator sharing hazards

1. **sim.rng is one stream shared by about 30 modules** in fixed `Sim.step` order. Every draw on it is order-critical. It is also passed as a parameter to `ai._weighted_pick`, `body.Arms.locate/through/damage` (from `combat.strike` and `gunfight._attack`) and `walls.Walls.at_wall`. Local aliases (`rng = sim.rng`, tuple unpacks `H, A, rng = sim.H, sim.arms, sim.rng`, closures `fight.pick`/`fight.lunge`) are listed in rng_streams.tsv.
2. **Identical seed material, two generator objects.** These are statistically correlated but not a determinism bug. The port must build each pair as two independent PCG64s:
   - `specials.rng` [seed,55] and `util.rng` [seed,55]
   - `zombies.init` [seed,44] and `sim.urng` [seed,44]

   Do not "optimise" either pair into one shared object.
3. **Feature flags that gate sim.rng draws**, so toggling one shifts every later sim.rng draw in the run. The figures are rows in rng_draw_sites.tsv with that gate:

   | flag | rows |
   |---|---|
   | `know.enabled` | 9 |
   | `refuge.enabled` | 3 |
   | `stealth.enabled` | 3, plus `stealth.evade.enabled` 1, plus scout's 10 |
   | `scout.enabled` | 10 (also needs stealth) |
   | `mood.enabled` | 12 |
   | `rule.enabled` | 12 |
   | `scarcity.enabled` | 11 |
   | `watch.enabled` / `watch.every_ticks` | 6, plus gunfight via `Watch._at_people` |
   | `watch_turn.enabled` (with know) | 1 |
   | `zombies.cohesion_prob > 0` | 2 |
   | `walls.on` (map footprints present) | 4 |
   | `traffic.cordon` | - |
   | `run.outbreak` | - |
   | `hold_door` factors | - |

   - **`run.log_decisions` is a logging setting that changes the dice.** sim.py:874: `if self.cfg.run.log_decisions != "none" and (how != "alert" or self.rng.random() < 0.02)`. With `log_decisions: none`, this sim.rng draw disappears and the whole remainder of the run shifts.
   - **Correctly isolated.**
     - `Specials.on_rise` draws `specials.rng` before checking `specials.enabled`.
     - `mood.init` and `stealth.init` are built and drawn even when mood or stealth is off.
     - supplies, recovery, restore, evacuation and utilities draw from their own streams, so turning them off does not move sim.rng.
     - `specials._u` is skipped when `specials.body.enabled=false` or `p<0`, but it is its own stream.
   - **`strain`** writes its drawn values into `cfg` before anything else reads it. A pinned `strain.virulence` removes one strain draw. `strain.fix` does not, because every trait's `normal()` is "drawn every time".
4. **Draws in other owners' code paths.**
   - `util.rng` is drawn from `Traffic._crash -> Utilities.on_crash` (event-driven, model mode only) as well as from the utilities' own hourly code.
   - `evacuation.rng` is drawn from `Sim.reach_county_line -> Evacuation.blocked`.
5. **Checkpoint migrations build generators mid-run.** `checkpoint.load` creates new generators when an old checkpoint lacks an attribute:
   - `Evacuation(sim)`, `Supplies(sim)`, `Recovery(sim)`: fresh [seed,89], [seed,77], [seed,91] at the load tick.
   - `Stealth(sim)` and `Mood(sim)`: re-draw their setup vectors.
   - `specials._u` = fresh [seed,56] (checkpoint.py:120).
   - `Z._legs_u` from [seed,45] (checkpoint.py:112).

   A resumed old checkpoint therefore does not equal an uninterrupted run. A port that only loads current checkpoints can ignore these.
6. **Restored generators in tooling.** B1's snapshot reader (`tools/phase3/tickzero.py`) built each restored generator as `PCG64()`, seeded from OS entropy, then overwrote its state. Draws were exact, but the seed sequence was random, so a `.spawn()` after a restore would not have been reproducible. B2 changed it to `PCG64(0)`. The engine never spawns after setup.

## Order hazards (draw order depending on iteration, hashing, sorting, floats)

- **Set iteration: none found on a draw path.**
  - Statically, every set reached near a draw is used only for membership tests (`in_fight`, `gone`, `staggered`, `moved`, `seen`, ...) or is sorted before iteration (`sorted(self.active)`, `sorted({...})` for live_edges, `sorted(self.radio_pairs)`, `sorted(known_places)`).
  - The engine's set-scramble audit (above) found no difference in any of its 4 windows.
  - `world.py:305` `RoadIndex.nearest` iterates a set of edge ids, but takes a strict `<` minimum. It makes no draws; only exact-distance ties would depend on set order.
  - `director.py`/`miner.py` set loops are post-run story tools.
- **Dict iteration (insertion order, deterministic in CPython; the port must preserve insertion order, not key order):**
  - `soc.groups.values()` in `Rule.daily`, `Scarcity.daily`, `Social.daily`, `Social._dissent`, `Social.radio_hour`, `Recovery._relief` stand-down, and the `Sim._social` help calls. This is group-creation order. A re-inserted key keeps its old slot.
  - `self.door_holders.items()` (`Sim._doors`, breach order)
  - `slow_by.items()` (`Actions._slowest`)
  - `self.of.items()` (`Intents._watch`)
  - `list(self.jobs)` (`Restore.hourly`)
  - `TRAITS.items()` (strain, a literal)
  - worldgen `grid.items()`, `gid.items()` and `roads.edges.items()` (construction order)
- **heapq ties**: `Evacuation.queue` holds `(tick, kind, person, left)` tuples. Ties are broken by the kind string ("report" < "return" < "turn"), then person id, then left tick.
- **Unstable numpy sort feeding draw order: `combat.py:300 order = np.argsort(dist)`** (default quicksort on float64) decides which zombie each approach shot targets, and so how many later draws happen. Equal distances, such as zombies stacked on the same float32 point, give an implementation-defined order. numpy 2.x may dispatch this to x86-simd-sort depending on the CPU. The port must reproduce numpy's exact argsort or the engine should use `kind="stable"`.
  - `hordes.py:116 np.argsort(-cts)` is the same kind of unstable sort, but has no draws downstream in that loop.
  - All other engine argsorts use `kind="stable"` or sort plain ints (`np.sort` of ids, `np.unique`). `watch.py:137` uses `np.lexsort`, which is stable.
- **Python sorted/min/max**: `sorted`/`list.sort` are stable, and `max`/`min` return the first maximal element in iteration order. Many draw targets are chosen this way, so the port needs stable sorts and first-wins ties with bit-identical float keys. Examples: `sides.sort(key=...)`, `targets.sort(key=-p_lunge)`, `grabs.sort(...)`, `max(medics, key=...)`, `rural_target`'s `min(known, key=hypot)`, `np.argmax(remote)`.
- **Floating-point ties and precision**:
  - Draws are compared with `<` / `>=` against float32 arrays. numpy promotes the float32 operand to float64, and the draw is never rounded to f32 first.
  - `.astype(np.float32)` after a draw rounds to nearest even.
  - `_weighted_pick` reproduces choice with its own Python arithmetic (`acc += x/tot; u *= cdf[-1]`). That is not numpy's `cdf /= cdf[-1]`, so port the Python arithmetic as written.
  - Using numpy's SIMD `np.exp` etc. elsewhere differs from libm by 1 ulp.
- **`id()`**: `sim.py:1610` `_first_live_call` caches on `id(self.help_calls)`, len and the first/last tick. It is used only to decide whether the list is sorted, and the list is appended in tick order, so it has no effect on draws. `rooms.py:203` maps `id()` to enumeration index, which is deterministic.
- **Python `hash()`: not used** in the engine. `rooms._h` is an explicit FNV-1a, with no draws. Tuple/int hashing in sets is PYTHONHASHSEED-independent, and no str-set is iterated on a draw path (per the audit).

## Wall-clock and OS entropy

- `time.time()` is used only for timing and progress output: sim.py:91, 224, 258, 329, 344, 431-432, 2839, 2877 and checkpoint.py:279 (`_t_start`). It feeds `progress.json` `wall`/`elapsed_s` and verbose prints, never sim state or draws.
- `os.getpid()` is used only for a temp-file name (durable.py:53).
- The engine has no `os.urandom`, `secrets`, `uuid`, `datetime.now`, unseeded `default_rng()` or `SeedSequence()`.
- `zombies.py:54 default_rng(0)` is a fixed seed, and it is a dead path.
- Outside the engine: B1's snapshot reader used an unseeded `PCG64()` before overwriting its state (see above; now `PCG64(0)`). `tools/trust_report.py` and `tools/phase3/export_routing.py` use seeded `default_rng`.

## Build-time map tools (not runtime; not in rng_draw_sites.tsv)

- **`osm_build.py`**: `rng = np.random.default_rng(seed)` at osm_build.py:222, where `seed` is the `build-map --seed` argument, default 1, given as an **int**, not a list. It has 53 draw sites: uniform 27, random 18, choice 5, integers 2, shuffle 1.
  - **`stock(t, area, rng, town)`** (osm_build.py:146-167, 16 scalar uniforms) receives `rng` as a parameter. It is called from `osm_build.py:538` and `:752` and from **`crop.py:201` with crop's own `rng = np.random.default_rng(7)` (crop.py:175)**. crop.py has no direct draw calls of its own.
  - **`build`**:
    - :625, 638, 640: `random()`
    - :648-656: farm and house kit, mostly `random()`, plus `integers(8,60)`, `uniform(800,3000)`, `uniform(100,900)`, `uniform(20,80)` and `choice([0,1,2], p=[.5,.32,.18])`
    - :727 (x2), 778: uniform
    - :803: `choice(len(farms), size=max(1,int(len(farms)*0.006)), replace=False)`
    - :804: uniform + random
    - :831: `choice(len(rural_e), p=probs)`
    - :832, 834: uniform, `uniform(50,400)` and `choice([-1,1])`
    - :845-848: random x5, `integers(8,60)`, `choice([0,1,2], p=...)`
    - :854: `shuffle(slots)`
  - **`build.add_bunker`** (:794): two uniforms.
- **`osm_fetch.py`**: no draws.

The forms are the same family as the runtime ones: scalar uniform/random, int `choice` with p, `replace=False`, and a list shuffle. Nothing new needs porting if the map is built in Python.
