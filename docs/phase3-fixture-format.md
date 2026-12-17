# Phase 3 reference fixtures: file format (version 1)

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

dtypes: `|u1`, `<i4`, `<i8`, `<f4`, `<f8` only.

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
