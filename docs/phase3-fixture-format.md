# Phase 3 reference fixtures: file format (version 1)

*The Python tools named below (`export_routing.py`, `export_state.py` and the like) went with the old Python simulation on 31 December 2026. The format and the recorded files in `tests/phase3` are still in use. The tools are in the repository's history up to 240028c.*

Python (the reference) writes these; Rust and Python both read them. One file
per fixture, extension `.zsfx`. Everything is little-endian.

```
offset 0   4 bytes   magic "ZSFX"
offset 4   u32       format version (1)
offset 8   u64       H, the header's length in bytes
offset 16  H bytes   header: UTF-8 JSON (below)
then       arrays    each starting at a multiple of 8 bytes from the file start,
                     at the offset its header entry gives, raw C-order data
```

Header (JSON object):

| key | meaning |
|---|---|
| `schema` | what the file holds: `"routing"` (version 1) |
| `schema_version` | 1 |
| `source_sha` | Git SHA of the Python engine that wrote it, and `source_dirty` (bool) |
| `map` | map folder as configured (e.g. `maps/navarro`), `map_hash`: SHA-256 of `world.npz` then `world.json` bytes, or null for a generated world |
| `config_hash` | SHA-256 of the effective config as canonical JSON (sorted keys), or null |
| `seed` | run seed, or null |
| `numpy`, `scipy`, `python` | versions |
| `created` | ISO time |
| `units` | `{"length": "m", "drive_cost": "s", "walk_cost": "m"}` |
| `nulls` | conventions, see below |
| `ordering` | how requests are ordered (`"call order"`) |
| `arrays` | `{name: {"dtype": "<i4", "shape": [n], "offset": o, "nbytes": b}}` |
| anything else | schema-specific metadata (ticks covered, cache capacity, notes) |

dtypes: `|u1`, `<i4`, `<i8`, `<f4`, `<f8` for the routing schemas; `tickzero` adds
`|b1` (one byte, 0 or 1), `|i1`, `<i2`, `<u2`, `<u4`, `<u8`.

Null conventions: a missing path is `path_len = -1`; an unreachable distance
is `+inf` (f32); a node with no predecessor is `-9999` (scipy's NULL); "no
edge" is `-1`.

## Schema `routing`, version 1

Graph (as the router builds it, before any request in the file):

| array | dtype | meaning |
|---|---|---|
| `node_x`, `node_y` | f4 [n_nodes] | metres |
| `e_u`, `e_v` | i4 [n_edges] | directed edge u -> v |
| `e_len` | f4 | metres |
| `e_speed` | f4 | m/s |
| `blocked0` | u1 | edges closed when the trace starts |
| `drive_indptr`, `drive_indices`, `drive_data` | i4, i4, f8 | the reversed driving graph exactly as `scipy.sparse.csgraph.dijkstra` sees it (CSR, f64) |
| `walk_indptr`, `walk_indices`, `walk_data` | i4, i4, f8 | the same for walking |

Header: `n_nodes`, `n_edges`, `blocked_cost` (1e9), `cache_capacity` at the start,
`graph_version` (the router's counter at the start), `tick_from`, `tick_to`.

Starting state: every routing fixture starts with **no route trees cached**. A trace recorded
mid-run (`--record-from`, or from a checkpoint) drops the trees cached before the first
recorded call and keeps the closures (`blocked0`), the graph version and the cache capacity
(`export_routing.start_recording`). A replay from the start at `cache_capacity` therefore
repeats the recorded per-call `searches` exactly. Dropping trees changes no answer, only
how many searches the recorded run makes.

Operations, in call order (`n_ops` rows):

| array | dtype | meaning |
|---|---|---|
| `op` | u1 | 0 path, 1 distance, 2 set_blocked, 3 set_capacity, 4 tick (a marker: everything after it happened in that tick) |
| `a` | i4 | path/distance: source node; set_blocked: edge; set_capacity: trees; tick: the tick |
| `b` | i4 | path/distance: destination node; set_blocked: 1 closed, 0 open |
| `drive` | u1 | path/distance: 1 driving, 0 walking |
| `max_nodes` | i4 | path: the limit (4000 by default) |
| `dist` | f4 | distance: the answer (`float(float32)`), else 0 |
| `path_off` | i8 | path: start in `path_nodes` |
| `path_len` | i4 | path: node count, or -1 for None |
| `searches` | i4 | how many shortest-path searches the reference ran for this call |
| `path_nodes` | i4 [total] | every returned path, concatenated |

Comparisons are exact: every path node for node, `path_len` (None vs a
path), every distance bit for bit (inf equal to inf). `searches` is compared
separately, call by call, and only for a replay from the trace's start at the
recorded `cache_capacity`: it checks the cache, not the answers. Python
(`export_routing.py replay`) and Rust (`zsim replay`) both report the first
differing call and exit 1. A partial start (`--from-tick`) or another cache
size compares answers only.

## Schema `routing-answers`, version 1

Another engine's answers to a `routing` fixture's calls (`zsim replay F --answers A.zsfx`),
read by `export_routing.py compare F A.zsfx`. Same row order as the fixture.

| array | dtype | meaning |
|---|---|---|
| `op` | u1 | copied from the fixture (compare refuses answers for another call list) |
| `answered` | u1 | 1 where the call was answered |
| `dist`, `path_off`, `path_len`, `path_nodes` | as in `routing` | the answers |

Header: `engine`, `of_fixture_created`.

## Schema `hypot`, version 1

`dx`, `dy` (f4) and `hypot` (f8): Python's `math.hypot(float(dx), float(dy))`, for checking
the straight-line distance that sets how far walking searches reach
(`tests/phase3/hypot_navarro_4096.zsfx`; `zsim check-hypot`).

## Schema `tickzero`, version 1

The whole simulation as `Sim.__init__` leaves it: after `_seed_outbreak()` and
`_recount_occupancy()`, before the first `step()`. Written by
`tools/phase3/export_state.py export`, read by `export_state.py restore` (which
rebuilds a live `Sim`), by Rust (`zsim snapshot`, `rust/sim-core/src/state/`)
and by the comparator (`tools/phase3/compare_state.py`).

Which fields exist and how each is typed comes from one table,
`tools/phase3/state_inventory.tsv` (the inventory). Only its `stored` fields
are in the file; `rebuilt` fields (KD-trees, the road graphs, the route cache,
`World.DERIVED`) are rebuilt on load by the rule its `init` column names,
`transient` fields (output sinks, wall clocks) are set to their headless value,
`alias` fields are tied to the object their `type` names, and `object` rows are
the engine objects the fields hang from.

Header keys:

| key | meaning |
|---|---|
| `schema`, `schema_version` | `"tickzero"`, 1; a reader refuses anything else |
| `schema_hash` | SHA-256 of the UTF-8 text made of one line `path\tkind\tpresence\ttype\n` per inventory row, in order (comment and column-name lines left out): a reader built from another inventory refuses the file |
| `seed`, `tick` | `run.seed`; 0 |
| `config_before`, `config_after` | the config as canonical JSON text (below) before and after the strain draw (`strain.draw` writes into the config) |
| `strain` | what was drawn, as compact JSON text, or null when strains are off |
| `events` | the lines the constructor logged (`start`, and `strain` when drawn), exactly as the event log writes them |
| `map_sha256` | `{file: SHA-256}` of the map folder the world was loaded from; `{}` for a generated world |
| `fields` | the stored fields present, in inventory order (depth first: an object's fields right after it, the order a writer walks the state in) |
| `others` | the alias, object, rebuilt and transient fields present (a field whose presence is `cond:` may be absent) |
| `classes` | `{object path: "module.Class"}` |
| `provenance` | scenario, config file, overrides, the engine's module path, SHA and dirty flag, the tooling SHA, versions, machine, construction time. Not state: digests and comparisons leave it out |
| `arrays` | as for every `.zsfx` |

### Columns

Every stored field is a set of 1-D arrays named after its path. A field is
encoded as a list of one item; containers encode all their items' children
together, so a column holds the values of every item at that position. For a
type `T` at name `P` with `n` items:

| type | columns |
|---|---|
| `bool` | `P#v` `|b1` [n] |
| `int` | `P#v` `<i8` [n] (Python int; out of i64 range is an error) |
| `float` | `P#v` `<f8` [n] (bits as they are, NaN payloads included) |
| `np.X` | `P#v` of dtype X [n] (a numpy scalar stays a numpy scalar) |
| `str` | `P#o` `<i8` [n+1] offsets into `P#b` `|u1` (UTF-8) |
| `cfg` | as `str`, the canonical config JSON |
| `rng` | `P#v` `<u8` [6n]: state high, state low, inc high, inc low, has_uint32, uinteger (numpy PCG64) |
| `nd<DT,R>` | (DT `b1`, `i1`, `u1` are `|b1`, `|i1`, `|u1`; the others `<DT`) `P#s` `<i8` [n*R] the shapes; `P#v` DT, every item's values in C order, one after another |
| `arr<i>`, `arr<d>` | `P#o` offsets; `P#v` `<i4` / `<f8` |
| `opt<T>` | `P#m` `|b1` [n]; the present items as T at `P?` |
| `list<T>`, `deque<T>`, `vtuple<T>` | `P#o` `<i8` [n+1]; all elements as T at `P[]` |
| `set<T>`, `frozenset<T>` | as list, each set's members sorted (numbers by value, tuples element by element, strings by code point; numbers before strings when a set holds both, which none does today) |
| `tuple<T0,..,Tk>` | element i of every item as Ti at `P[i]` |
| `dict<K,V>`, `odict<K,V>` | `P#o` offsets; keys as K at `P<k>`, values as V at `P<v>`, in insertion order |
| `struct<a:T,b?:U>` | key a of every item at `P{a}`; an optional key adds `P{b}#p` `|b1` [n] and stores only the present values at `P{b}` (so an `opt` key that is present adds `P{b}#m` too) |
| `inst<mod.Class;a:T,...>` | as struct, over the object's attributes |
| `union<T0,..>` | `P#t` `|u1` [n] the variant (the first that fits); variant i's items at `P|i` |

Offsets start at 0, never decrease, and end at the child's item count. Every
column in the file must be read by exactly one field; a reader refuses missing
or extra columns, wrong dtypes or lengths, booleans other than 0/1, sets or
dicts with repeated members, and union tags out of range.

Field rules from the inventory a reader also checks: `shape` (each array's
extents, by other fields: `[sim.H.n,6]`, `[#sim.supplies.shops]` for another
field's length) and `ref` (the values are ids of buildings, people, zombie
slots, vehicles, nodes, edges or households, or one of the listed sentinels; the
number of households is the length of `sim.H.hh_members`). Python's reader, Rust's reader and
the exporter all enforce both.

### Canonical config JSON

Keys in their order, no spaces. A dict with any non-string key (YAML reads
`on:` as `True`) becomes `{"$pairs": [[key, value], ...]}`; a tuple
`{"$tuple": [...]}`; a non-finite float `{"$float": "inf"}`. Floats are
written as Python's `repr` (shortest text that reads back to the same bits).
