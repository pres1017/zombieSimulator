# Engine phase 3, milestone B1: the county at tick zero, in a form Rust can hold

Milestone B makes the Rust engine start a run exactly as Python does. B1, this
stage, does not generate anything natively. It fixes what "the state at tick
zero" is, writes it down once, and proves that Python and Rust read and write
it without losing a bit:

- an **inventory** of every attribute the constructor leaves behind, each one
  classified, typed and described (`tools/phase3/state_inventory.tsv`);
- a **Python exporter** that snapshots a live `Sim` into a versioned schema
  (`tickzero` v1 in a `.zsfx` file), and a loader that rebuilds a live `Sim`
  from the file alone;
- a **Rust reader/writer** that decodes the file into typed structs generated
  from the inventory, checks it, and writes it back from those structs;
- an **independent Python comparator**, written from the format spec alone by
  a separate helper that never saw the encoder, which names the first
  difference by field, index and entity.

Native generation (B2 random streams, B3 map/population/core state, B4
acceptance runs) is left for the next PRs.

Base: `simulation-mobile` @ 281e09a (the merge of milestone A). That is the
rollback point. The Python control is `simulation` @ 2345936; its
`zombiesim/`, `configs/` and `maps/` are identical to 281e09a's (`git diff
2345936 281e09a -- zombiesim configs maps` is empty). Every snapshot records
the engine it imported (module path, SHA, dirty flag) apart from the tooling
SHA.

## Status

| check | small (10,000 people) | East Navarro (8,922) | Navarro County (57,200) |
|---|---|---|---|
| fields stored / other kinds present | 580 / 92 | 592 / 93 | 592 / 93 |
| columns, file size | 1,566, 14.7 MB | 1,598, 18.7 MB | 1,598, 113.4 MB |
| Python: construct, export, read | 0.59 s, 0.18 s, 0.04 s | 0.37 s, 0.17 s, 0.04 s | 2.49 s, 0.82 s, 0.18 s |
| Rust `zsim snapshot`: read+check, write | 31 ms, 50 ms | 36 ms, 58 ms | 182 ms, 232 ms (peak RSS 344 MiB) |
| Python → Rust → Python, comparator | IDENTICAL | IDENTICAL | IDENTICAL |
| columns byte for byte after Rust | all 1,566 | all 1,598 | all 1,598 |
| Sim rebuilt from Rust's file vs live: state digest, 8 generators | same | same | same |
| then 288 ticks (one day) of both: events, digest | 20,163 same, same | 16,293 same, same | 100,621 same, same |
| Rust changes person 17's home | comparator: `sim.H.home[17] (person 17, Christopher Rawlings): A=1592 B=5`, exit 1 | | |

Measured on the 4-core cloud container. Raw results, the snapshots (county
excepted, 113 MB, regenerated in 3 s) and SHA-256 sums are in project files
`engine-phase3/b1/`.

## What's here

| file | what |
|---|---|
| `tools/phase3/state_inventory.tsv` | 685 rows, one per attribute reachable from `Sim` after `__init__` |
| `tools/phase3/tickzero.py` | type grammar, type inference, column codec (encode/decode), config JSON, object walk |
| `tools/phase3/export_state.py` | `export`, `restore` (rebuild a live Sim and check it), `inventory --check/--update` |
| `tools/phase3/compare_state.py` | the independent comparator |
| `tools/phase3/gen_rust_state.py` | generates `rust/sim-core/src/state/generated.rs` from the inventory; `--check` for CI |
| `rust/sim-core/src/state/` | `codec.rs` (column codec, typed values, rule checks), `mod.rs` (`Snapshot::read/write`), `generated.rs` |
| `rust/sim-cli` | `zsim snapshot STATE.zsfx [--out OUT] [--damage-home P:B] [--json J]` |
| `tests/test_phase3_state.py` | 41 tests (below); Rust codec tests in `state/codec.rs` |
| `docs/phase3-fixture-format.md` | the `tickzero` schema: header, columns per type, canonical config JSON |
| `.github/workflows/phase3.yml` | new `tickzero` job: build zsim, generated code current, the tests |

## Reproduce

```
pip install numpy==2.5.3 scipy==1.18.1 pyyaml pytest
(cd rust && cargo build --release)
export OPENBLAS_NUM_THREADS=1

# a snapshot of the small county (scenarios: small, small-nostrain, small-nooutbreak, small-off,
# small-restore, east, east-nolake, county); --engine names the checkout to import zombiesim from
python tools/phase3/export_state.py export --scenario small -o /tmp/small.zsfx [--engine ../control]

# Rust reads it into typed state and writes it back; the comparator checks the two
rust/target/release/zsim snapshot /tmp/small.zsfx --out /tmp/small.rust.zsfx
python tools/phase3/compare_state.py /tmp/small.zsfx /tmp/small.rust.zsfx         # IDENTICAL, exit 0

# a Sim rebuilt from Rust's file alone against the live one, then a day of both
python tools/phase3/export_state.py restore /tmp/small.rust.zsfx --steps 288       # OK, exit 0

# negative control: Rust moves person 17 into building 5
rust/target/release/zsim snapshot /tmp/small.zsfx --out /tmp/bad.zsfx --damage-home 17:5
python tools/phase3/compare_state.py /tmp/small.zsfx /tmp/bad.zsfx                 # exit 1

# CI's checks
python tools/phase3/export_state.py inventory --check --scenario small --scenario east --scenario county
python tools/phase3/gen_rust_state.py --check
ZSIM_REQUIRED=1 python -m pytest -q tests/test_phase3_state.py
```

Sample first-difference output (the negative control):

```
A /tmp/small.zsfx: digest caa43147dd0887e464d5f70a666cb4445da8a1bc7244aad8188059a2f79ea5fd
B /tmp/bad.zsfx: digest d008d91c3241c4f59bac490ab9837f2b56a4b1a8b614f7fd92c4a6a2e7eca004
sim.H.home[17] (person 17, Christopher Rawlings): A=1592 B=5  [1 element of sim.H.home differs]
DIFFERENT: 1 of 580 fields, 0 header keys  (0.4 s)
```

## How it works

**Capture point.** `export_state.build` loads the config, keeps its canonical
JSON, then constructs `Sim(cfg, out_dir=None, verbose=False)`: headless, so the
output sinks hold nothing. The snapshot is taken when the constructor returns,
after `_seed_outbreak()` and `_recount_occupancy()`, before any `step()`. The
config is recorded before and after `strain.draw` (which writes the strain into
it). With no output folder the event log only counts events, so the
constructor's `start` and `strain` lines are captured by letting the log's own
`ev` format them into a scratch buffer and putting its fields back. A test
checks that a sim built this way has the same digest and generators as a plain
one.

**Inventory.** `tz.walk` visits every attribute reachable from `sim` through
engine objects, in `__dict__` order, and notes aliases (the same object at two
paths, also into a dict: `z_near` and `z_far` are `z_cnt3`). Eight constructor
branches were walked: the small county as shipped, without a strain, without an
outbreak, with every optional subsystem off, with `restore.on`, East Navarro
with and without the lake refuge, and the full county. That is how fields only
some branches have (`world.foot`, `walls.tree`, the lake's island) got in, with
`presence: cond:<branches>`. Types were inferred from the values, then from
values seen during 6-day runs of three branches (for containers that are empty
at tick zero), then checked against the code by four helpers, one per group of
modules. They also wrote each field's units, sentinels, ids it refers to,
source (`init`) and porting notes (`PORT:` in `notes`, 305 of them).

| kind | rows | what happens on load |
|---|---|---|
| stored | 592 | in the snapshot |
| object | 36 | the engine objects the fields hang from (class in the header) |
| alias | 33 | tied to the object or array its `type` names |
| rebuilt | 12 | `World.DERIVED` (edge index, KD-trees, out-edge CSR) and the road graphs by the engine's own `__setstate__`, the route cache empty (answers don't depend on it, milestone A), the supply and wall KD-trees as their constructors build them, the log's clock |
| transient | 12 | the frame writer, the event file's plumbing, `verbose`, `out_dir`, the wall clock, `_vis` |

`inventory --check` fails on any attribute the inventory does not list, a value
whose type differs from the declared one, a `stored` type with an unknown part,
an array whose extents break its `shape` rule (`[sim.H.n,6]`,
`[#sim.supplies.shops]`), an id outside its `ref` range (`building,-1`;
`household` ids are bounded by the length of `sim.H.hh_members`), a
rebuilt field with no rebuild rule, an object's fields out of depth-first order,
or a non-stored field without a reason. The test adds a field to a live sim and
checks that the check names it.

**Schema.** Each stored field is a set of flat arrays named after its path
(`sim.H.home#v`, `sim.H.known<v>[]#v`, ...), laid out by its type: offsets for
anything of variable length, masks for `opt`, presence columns for optional
record keys, tags for unions, extents for arrays. Integer and float widths are
the engine's own (`nd<i2,1>` stays `int16`); Python `int` and numpy `int64`
scalars are different types and stay so; floats are kept as their bits (NaN
payloads, -0.0); dicts keep insertion order; sets are stored sorted (their order
is not state, docs/engine-phase1.md); random generators keep their full PCG64
position. The config is canonical JSON text with tagged non-string keys (YAML
reads `on:` as `True`) and tuples. Nothing is pickled. The header carries the
schema hash of the inventory, so a reader built from another inventory refuses
the file.

**Rust.** `gen_rust_state.py` turns the inventory into one struct per engine
object (`Sim`, `World`, `Humans`, ..., `Field` shared by sound, light and
moan), a struct per record type, an enum per union, and `check_rules` from the
shape and ref columns. `Snapshot::read` refuses another schema, version or
inventory; fields out of order, unknown or missing; wrong classes; missing,
extra, mistyped or short columns; offsets that start anywhere but 0 or go down;
booleans other than 0/1; union tags out of range; invalid PCG64 states; and
values that break a shape or ref rule. `Snapshot::write` serializes from the
structs (after `check_rules`) and recomputes the field list, so what Rust
changes is what the file says.

**Comparator.** `compare_state.py` has its own type parser and decoder, written
from `docs/phase3-fixture-format.md`. It compares the header logically
(provenance and layout excluded), then every field bit for bit, and reports the
deepest first difference per field with the entity it belongs to (person and
name, building, zombie slot, vehicle, node, edge) and how many elements differ.
It prints a digest over the logical content only. Exit 0 identical, 1
different, 2 malformed.

## Tests (`tests/test_phase3_state.py`, 41)

- the inventory covers six constructor branches with no problems; an unlisted
  field is named; the generated Rust is current;
- ten grammar cases decode to the exact Python types they were; mistyped values
  are refused; the config JSON keeps bool keys, tuples and float bits;
- exporting (twice) leaves the sim and its generators where they were, and it
  steps as an unexported one; capturing the start events changes nothing;
- a Sim rebuilt from the file matches the live one: `replay.state_digest` and
  `flat_state` (Phase 1's hasher, which knows nothing of this format), all 8
  generators, then 12 ticks of events;
- rebuilt indexes answer alike: edge index, out-edge CSR, four KD-trees queried
  at 500 points (k = 1 and 4), both road graphs, route trees for 6
  destinations; the route cache starts empty with the same capacity, closures
  and version;
- aliases come back as one object (`z_near`/`z_far` → `z_cnt3`, `router.w`,
  `traffic.V`, `wounds.arms`, the subsystems' `sim`);
- negative control on the Python side: one home changed, the restored digests
  part on `H.home` alone;
- the event log's stored state is part of the restore verdict: `log.n` and the
  ordered `log.counts` are compared before and after stepping (Phase 1's digest
  leaves the log out). A file with only `log.counts['start']` changed restores,
  logs the same 718 lines over 12 ticks, and still fails, naming that count;
- the Python reader holds a file to the inventory's shape and reference rules
  before it builds anything: a home of 1,000,000, a home column that is
  consistent but one person short, a household one past the last, and a
  vehicle household of -1 are refused by `read_snapshot`, `restore` and Rust,
  and flagged by the comparator; the last household (4,005) is accepted by
  both readers, and export refuses a sim holding 4,006;
- Python → Rust → Python: comparator identical, every column's bytes equal, the
  header differs only in provenance and layout, the Rust-written file restores;
- negative control on the Rust side: `--damage-home 17:5`, the comparator names
  `sim.H.home[17]`, person 17 and their name, one element;
- Rust refuses 11 broken files (schema version, inventory hash, shape, an
  entity count, an id out of range, two household ids, an extra column, a
  missing column, a boolean byte, decreasing offsets), each with the field or
  column named; Python refuses the same ones.

The routing checks are unchanged: 27 tests pass, the 20 golden fixtures
regenerate bit for bit, Rust's routing tests pass. The ZSFX writer keeps
writing routing booleans as `|u1` (the new `|b1` is used by `tickzero` only),
so no routing fixture changed.

## Findings and risks

1. **State created after tick zero.** Some attributes appear only once the run
   is going (`sim._refused`, `sim.radio_batt`, `sim.b_scent_tick`,
   `sim.decoys`, `sim._last_call`, `actions.exit_target`, `social.joined`, a
   group's `next_trade_tick`, ...). They are not tick-zero state, so they are
   not in this inventory. A mid-run snapshot (B4 or later) must add them; until
   then `export` refuses a sim that has them instead of dropping them.
2. **Random streams B2 must cover.** Besides the handoff's list, the
   constructor seeds `[seed,55]` twice (specials and utilities: two generators
   on the same stream), `[seed,56]` (specials' body dice), `[seed,41]`
   (restore), `[seed,77]` (supplies), `[seed,89]` (evacuation), `[seed,91]`
   (recovery), and draws once from `[seed,31]` (mood) and `[seed,4242]`
   (stealth) at setup. All eight generators the sim keeps are stored and
   checked by position.
3. **`log.counts` is behaviour.** `social.py` reads `counts["succession"]`,
   but Phase 1's `replay.SKIP` leaves the whole log out of the digest. The
   snapshot stores `log.n` and `log.counts`; the digest check above does not
   cover them (the comparator does).
4. **Types follow the YAML literal and the map.** `world.water_cell` is an
   `int` on generated worlds and a `float` on maps (a union in the schema);
   the fields' `cell` is `int` because the YAML says `100`. `world.foot`'s
   keys come in a different order on the two maps (kept as an ordered dict).
   `sim.posts[*].edges` mixes numpy and Python ints. Rust keeps the distinction
   only where a union records it; B3 must reproduce the widths, not just the
   values.
5. **Sets are stored sorted.** This relies on Phase 1's rule that code which
   walks a set sorts it. One unsorted use found by the helpers looks
   harmless (`max(set(gs), key=gs.count)` in sim.py, a set built fresh from a
   list).
6. **The config stays text in Rust.** It is validated as JSON and kept
   verbatim; typed config is B3's job.
7. **Engine oddities noticed, not changed** (the reference is the reference):
   `restore: {on: false}` reads as `{True: False}`, so `restore.on` can only be
   turned on with a command-line override; an `A_GUARD` deputy's `target_b`
   holds a roadblock index that `sim.py:1236` later uses as a building;
   `Z.bites_this_tick` and `drowned_this_tick` are never filled. Listed for a
   decision, not for this milestone.

## Not in B1

Native generation of anything (B2–B4), `Sim.step`, mid-run snapshots, typed
config in Rust, gameplay changes, Flutter, background scheduling.
