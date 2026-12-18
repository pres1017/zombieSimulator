# Phase 3, Milestone B3a: configuration, strain and geography in Rust

The Rust engine now builds the start of a run itself, with no Python, no snapshot and no recorded draws. It reads the configuration (bundled defaults, a config file and `--set` overrides) and draws the strain. It then loads the Navarro map, adds the lake refuge and derives the water and spatial indexes, or generates the synthetic county. Every stage matches the Python reference **exactly**, on every scenario, seed, override and toggle tried below.

B3b (population, households, vehicles) and B3c (complete initialization) are not started.

The behavioral-equivalence amendment (2026-12-17) arrived while this stage was being finished. B3a was not restarted and still meets the old bit-exact bar. See "What the amendment changes" for how later stages will differ.

## What is ported

| Stage | Reference | Rust |
|---|---|---|
| YAML | PyYAML 6.0.3 `safe_load` (YAML 1.1 implicit types) | `init/yaml.rs`, `init/py.rs` (Python values, `repr`, `round`, canonical JSON) |
| Configuration | `config.load_config`: defaults, `deep_merge`, `set_dotted` | `init/config.rs`. defaults.yaml is bundled with `include_str!`; the layers are kept apart (below) |
| Strain | `strain.draw` on `[seed, 99]` | `init/strain.rs` (B2 Generator, libm `exp`/`log`) |
| Map | `World.load`, `add_lake_refuge`, `add_building`, `_add_footprint` | `geo/map.rs` (order-keeping JSON, npz member order) |
| Derived | `edge_of`, `out_edges_sorted`, `out_ptr`, water distance, `b_near_water`, `RoadIndex` | `geo/derived.rs`, `geo/roadindex.rs` |
| Distance transform | `scipy.ndimage.distance_transform_edt` | `geo/edt.rs` (exact squared distances, so the result is the same bits) |
| Spatial trees | `scipy.spatial.cKDTree` 1.18.1: build, k-nearest with bound, single-point ball queries | `geo/kdtree.rs` (GCC 14 libstdc++ introselect partition, scipy's heaps) |
| Synthetic county | `worldgen.generate` with `[world_seed, 11]` | `geo/worldgen.rs`, `geo/csgraph.rs` (`connected_components`), `geo/names.rs` |
| Stage file | `tools/phase3/export_stage.py export` | `init/stage.rs`, `zsim init` |

## How it is checked

A **stage file** (schema `b3-stage` v1, ZSFX container) records the state after each step, in the order `Sim.__init__` runs them:

- the header holds `config_before`, `config_after`, `strain`, `seed`, `world_source`, `lake_refuge`, `worldgen_rng` (the six state words of `[world_seed, 11]` after worldgen) and `map_sha256`;
- the columns hold every stored `sim.world.*` field of the B1 inventory, encoded exactly as a tick-zero snapshot encodes it;
- the `derived.*` columns hold the rebuilt indexes, the water distance grid, `b_near_water`, and the answers of `node_tree`, `b_tree` and the road index to a fixed query script shaped like the engine's own calls. The script covers k=1, k=8, k=60 within 3 km, k=1 within 60 m, single-point ball queries at 300 m and 1.5 km (tree order), a many-point ball query (sorted) and the nearest road point on a 48×48 grid.

`export_stage.py compare A B` checks the header values and every column (dtype, shape, bytes). It names the first difference, with the inventory field it belongs to, or prints MATCH. Provenance (writer, timings) is never compared.

```
cargo build --release --manifest-path rust/Cargo.toml
OPENBLAS_NUM_THREADS=1 python tools/phase3/export_stage.py export --config configs/navarro.yaml -o /tmp/county.py.zsfx
./rust/target/release/zsim init --config configs/navarro.yaml -o /tmp/county.rs.zsfx
python tools/phase3/export_stage.py compare /tmp/county.py.zsfx /tmp/county.rs.zsfx       # MATCH
./rust/target/release/zsim init --config configs/small.yaml --set run.seed=7 --config-only # config + strain as JSON
```

### Results (reference: Python engine at simulation-mobile 5da10f3; candidate: this PR's head)

Every row below is **MATCH**, meaning every header value and every column is identical, `derived.*` included.

| Scenario | Overrides |
|---|---|
| small (synthetic, 24 km) | none; `county.world_seed=2`, `3`, `9`, `17`; `run.seed=7`; `strain.enabled=false`; `strain.virulence=2.5 strain.fix.speed=-1`; `restore.on=true county.lake_refuge=false`; every toggle off (`small-off`); `county.width_km=36 county.height_km=20 county.population=18000`; `world.water_cell_m=40` |
| East Navarro (map) | none; `county.lake_refuge=false`; `run.seed=7 strain.virulence=-1` |
| Navarro County (map, full) | none; `county.lake_refuge=false` |

The worldgen helper also matched these, with the KD-tree placeholder, apart from KD-tree ties that the exact tree has since resolved: the default 52 km county (world seeds 1 and 5), 12×14 km and 12×12 km counties, a float water cell, and several hamlet-bearing seeds.

Configuration and strain alone (`tests/test_phase3_init.py`) match for:
- all four bundled configs;
- 43 seeds, including 2^63−1;
- 33 override sets aimed at YAML 1.1 and the strain's knobs: octal/hex/underscore/sexagesimal ints, `1e9` read as a str, `.5` vs `-.5`, `yes`/`on`/`nULL`, quoted strings with escapes, `restore.on` beside the `True` key, pinned virulence and traits, units, zero spreads, clipped probabilities, a float seed and a str seed.

Inputs Python rejects are refused here too: a key through an int, a negative seed, a broken flow, a date value, and YAML this reader leaves out (anchors, tags).

Fixtures and tests:
- `tests/phase3/geo/kdtree.zsfx` (2.2 MB) records scipy's answers. `tools/phase3/kdtree_golden.py check` regenerates it byte for byte. The Rust test checks the build permutation, every node, and every k-nearest and ball answer, across 26 point sets (sizes 0 to 20,000, duplicates, grids, float32 coordinates, an introselect worst case) and 10,719 queries.
- `edt` is checked against brute force on 60 random grids.

**Negative controls**, which each produce DIFFERS naming the right place:
- one flipped bit of a building's x;
- one water-distance cell one ulp lower;
- the refuge id in the header;
- two entries of a ball query swapped;
- a different world seed;
- a changed config scalar (`5` vs `5.0`) and a changed strain value;
- in the KD-tree fixture test: one ulp on a distance, swapped tied neighbours, a reordered ball answer, and a swapped build permutation.

Before integration, the helpers also confirmed that the KD-tree checks catch sort-instead-of-introselect, `<` vs `<=` on the radius, and a changed heap tie rule.

CI (`.github/workflows/phase3.yml`) runs `kdtree_golden.py check` in the fixtures job and `tests/test_phase3_init.py` with the built `zsim` in the tickzero job. Stage files are not committed: they are 6 to 44 MB and are rebuilt in seconds.

## Time and memory

Measured on a 4-core cloud container, 3 runs each. The time is the whole process (export plus write) and the memory is peak RSS. The Python figures include the interpreter, NumPy and SciPy (about 60 MiB before any work).

| Scenario | Python wall | Rust wall | Python peak RSS | Rust peak RSS |
|---|---|---|---|---|
| small (synthetic) | 0.79–1.07 s | 0.06–0.08 s | 103 MiB | 22 MiB |
| East Navarro | 0.57–0.72 s | 0.10 s | 101 MiB | 35 MiB |
| Navarro County | 1.16–1.52 s | 0.42–0.47 s | 208 MiB | 132 MiB |

Rust stage times for the county:
- world: 0.14–0.18 s, which includes SHA-256 of the map files (about 40 MB) with a plain, unoptimised implementation;
- derived: 0.19–0.21 s, which includes the test query script, about 125,000 ball results;
- config: 0.6 ms;
- strain: 0.1 ms.

The county RSS includes the 44 MB stage file being built in memory. Population is not built yet, so these numbers are a floor for B3c, not a forecast.

## Initialization validation

Both CLI paths reject negative run seeds even when strains are disabled. Nonempty strain, fix and units sections must be mappings. Strain calculations reject nonfinite numeric inputs and outputs, including overflow from otherwise finite overrides.

## Unsupported, refused with an error rather than guessed

- **YAML:** anchors and aliases, tags, block scalars, merge keys, multi-line plain scalars, complex keys, timestamps (PyYAML reads them as dates, and no config can hold one), tabs and directives. None appear in the bundled configs.
- **Worldgen:** non-str names (`county.name`, `seat`, lake, river or interstate names, town and hamlet entries; Python would `str()` them), non-numeric sizes or shares, non-list `towns`/`town_shares`/`hamlets`, a non-positive `water_cell_m` or county size, and integer overflow. Cases where Python itself raises are also errors.
- **Map loader:** `b_*`/`foot_*` columns with a dtype other than the B1 schema's, map columns or lake/town/exit keys the World struct does not hold, and a lone surrogate in world.json. None occur in the Navarro maps.
- **KD-tree:** only the engine's settings (2-D, p=2, eps=0, leafsize 16, no periodic box). Many-point ball queries are the single-point lists sorted.

## Risks and findings

- **libm.** Python `math.exp/log/sin/cos/atan2` and Rust's `f64` methods both call the platform libm (glibc here), so they agree on one machine. glibc picks code paths by CPU (for example `__sin_fma`), so worlds could in principle differ between machines with and without FMA, for the Python reference as much as for Rust. A phone's libm (bionic, Apple) is a different implementation. Under the amendment this is an accepted platform divergence. A bundled, pure-Rust libm would make native runs identical across devices and is worth considering before Milestone E.
- **NumPy SIMD.** Vectorised `np.arctan2` gives different bits with AVX-512 than without: 30,915 of 400k random inputs differ, and 81,419 cells of the lake outline for small seeds 1–5. It never changed a generated world: Python worlds with and without AVX-512 match for the seeds tried, and swapping `np.arctan2` for `math.atan2` changed nothing for small seeds 1–100 or default-county seeds 1–20. Rust uses libm, which is NumPy's non-AVX-512 answer. `np.sin` and `np.hypot` matched libm. `math.hypot` is CPython's own algorithm, not glibc's (1,129 of 200k differ), so the port uses the Milestone A `hypot` there.
- **Tie order.** `RoadIndex.nearest` keeps the first of equal distances, visiting the edges of the 6 nearest road samples in CPython set order. Every road is stored in both directions, so ties are normal. Which twin edge wins, and occasionally which road, depends on cKDTree's tie order. Building-to-node assignment in worldgen ties too, because highway start nodes and the seat's centre street node coincide. Both are reproduced exactly here (CPython 3.13 set order, scipy's heap and partition).
- `b_near_water` indexes the water grid with float32 division (NumPy 2 rules), unlike `World._cell`, which uses float64. Kept as written.

## What the amendment changes

> **Superseded (18 Dec 2026)** by [rust-migration-priorities.md](rust-migration-priorities.md). Kept as the record of the rules B3b to C3 followed.

From B3b on, Rust is the production engine and Python is the behavioural reference. Exact comparisons stay where they are cheap or useful for debugging; everything else is judged on behaviour. For the remaining B3 work that means:

- **Copying Python internals stops.** No more porting of Python set and dict iteration order, NumPy's unstable sort tie order, CPython's `hypot` vs libm, or PyYAML corner cases beyond the bundled configs. Rust uses its own deterministic order, and each such choice is listed as an intentional divergence with its expected effect.
- **B3b population** is compared exactly where it is free (configuration, counts, id ranges). Otherwise it is judged on distributions across many seeds (household sizes, ages, occupations, relationships, vehicles), plus integrity checks: every person housed once, ties symmetric, capacities respected, ids stable.
- **B3c and B4** validate tick-zero integrity, Rust save/resume fidelity, and multi-seed behavioural baselines, rather than requiring equality with Python snapshots.
- **The B3a ports stay as they are.** They work and they cost nothing to keep, and the stage comparison remains a debugging tool. If one of them later blocks a Rust-native improvement, it can be replaced, with the divergence documented.

## Design notes for player customization (no gameplay implemented)

**Configuration layers.** `init::config::Config` keeps four values apart:
- `defaults`, the bundled defaults.yaml;
- `file`, the config file's own tree;
- `overrides`, each `--set` key with its parsed value, in order;
- `resolved`, the merge of the three.

The strain then writes its drawn values into a copy (`config_after`), and the strain record is kept beside it. So "what the scenario says", "what the player changed" and "what the simulation runs with" are three different objects, and a settings screen should show the first two, never `config_after`. Validation of player overrides belongs at the `overrides` layer, as a whitelist of keys, types and ranges, before `resolved` is built. The reference has no schema, so this is new work, deferred until there is a settings screen.

**Reproducibility manifest.** The stage header already carries what is needed to rebuild a run's start: seed, all config layers (`config_before`, overrides in provenance), the SHA-256 of each map file, the engine version and the state schema hash. Save files (Milestone D) should carry the same manifest, plus the world-seed generator words for synthetic counties.

**Mystery strains.** The strain's true values (`z`, `values`) live in `Stages.strain` and `config_after`. The player-facing text is `strain.describe`'s sentence, a separate presentation that rounds and words the values. Keep it that way: the UI gets a description object derived from the strain, never the strain or the resolved config.

**Randomness and custom households.** Initialization draws from named streams: `[seed, 99]` for the strain, `[world_seed, 11]` for the synthetic county, the run stream `[seed, 7]`, and population `[seed, 22]` with its spawned children (B3b onward). Adding a player's household inside the generator's draw sequence would shift every later draw, so the whole county would change. Two approaches were considered:

1. *Generation constraints* ("one household of 4 with a nurse in Corsicana"), applied as the generator runs. These are natural for aggregate knobs that already exist (population, town shares), but for individuals they perturb all downstream draws and make the generator harder to reason about.
2. *Deterministic post-generation edits*. The county is generated as usual. Then a validated, ordered list of edits (add household, replace residents, set occupation, set relationship, set starting stock) is applied, each drawing only from its own stream (for example `[seed, 1000 + edit_index]`). Everyone the edits do not touch stays exactly as the seed made them.

**Recommendation: post-generation edits**, with aggregate scenario knobs left as generation inputs. Edits are reproducible, cheap to validate, and keep "same seed, my family added, everyone else the same". They also fit the persistent ids that bookmarks and character histories need: generated people keep their ids, and edited or added people get ids from a reserved range. B3b will keep household and person construction as plain functions over a generator so that an edit can call them.

**Execution independence.** Initialization reads no clock except the provenance timings, starts no threads, and iterates no hash map or set. The `HashMap`/`HashSet` uses in `derived.rs` and `worldgen.rs` are lookups only. Results depend only on the configuration, the map files and the seed.

## Suspected Python engine bugs (kept as they are; for review)

1. **worldgen: `k` is reused.** The county scale factor `k` (worldgen.py:181) is overwritten by the highway `enumerate` (290), by KD-tree query results (325, 376, 387) and by the county-road interpolation (361). The hamlet distance test then uses `t["r"] + 6000 * k` with `k` a leftover tree index, which is usually impossible to meet. The default county and small seed 1 get **no hamlets at all**, while small seeds 9, 23, 33 and most 12 km seeds do get them.
2. **worldgen: `take_lot` ignores `min_d`** unless `near_center` or `max_d` is also given. So the `min_d` of gas stations, stores, restaurants, offices and apartments (300–500 m), and of factories (`seat_r * 0.7`), has no effect: those buildings take the last lot.
3. **worldgen: duplicate road nodes.** Every highway starts with a new node at the seat centre, where the seat's (0,0) street node already is. Nearby buildings then tie between the two nodes.
4. **worldgen: `hw_names[k]`** only works because `zip` caps the towns at three.
5. **RoadIndex: the answer depends on KD-tree tie order** (see Risks). It is deterministic, but it is incidental.
6. **World: unguarded edge cases.** `_add_footprint` raises KeyError for a footprint table with `poly_ptr` but no `fw`/`fd`. `add_lake_refuge` would index with a negative marina id. Neither happens on the current maps.

Under the amendment, fixing 1–3 in Rust would be an intentional divergence. That is a product decision (hamlets in the default county, store placement), so they are left for Preston.
