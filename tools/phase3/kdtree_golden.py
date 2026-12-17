"""Golden answers for the Rust port of scipy.spatial.cKDTree (Phase 3, Milestone B3a).

    OPENBLAS_NUM_THREADS=1 python tools/phase3/kdtree_golden.py write   # (re)record tests/phase3/geo/kdtree.zsfx
    OPENBLAS_NUM_THREADS=1 python tools/phase3/kdtree_golden.py check   # re-record in memory, compare byte for byte
    python tools/phase3/kdtree_golden.py check --file OTHER.zsfx        # compare another file with a fresh recording

Each case is a 2-D point set built into `cKDTree(points)` with the engine's defaults (leafsize 16,
balanced, compact). The file keeps, per case:

  * the points (float64) and the tree's `indices` permutation;
  * every node in pre-order (scipy's buffer order): split_dim (-1 for a leaf), split, and the
    number of points under it;
  * k-nearest queries `tree.query(x, k, distance_upper_bound=ub)` and scipy's (distance, index)
    answers, padded as scipy pads them (inf, n);
  * single-point `tree.query_ball_point(x, r)` answers, unsorted, in scipy's traversal order.

The point sets: uniform random (sizes 0, 1, 2, 15, 16, 17, 33, 100, 1000, and 20000 float32-rounded
over a 70 km county), clustered towns with repeats, heavy duplicates, integer and 50 m grids (ties
everywhere), equal x or equal y, and an adversarial order that drives GCC's introselect into its
heap-select fallback. Queries sit on, between and outside the data; k runs past n; bounds and radii
include 0 and exact data distances (and their neighbouring doubles).

rust/sim-core/src/geo/kdtree.rs (`cargo test`) rebuilds every tree and compares all of it bit
for bit, naming the first difference. Nothing here is statistical: every comparison is exact.
"""
from __future__ import annotations

import argparse
import sys
import tempfile
from pathlib import Path

import numpy as np
import scipy
from scipy.spatial import cKDTree

sys.path.insert(0, str(Path(__file__).resolve().parent))
import zsfx  # noqa: E402

ROOT = Path(__file__).resolve().parents[2]
OUT = ROOT / "tests/phase3/geo/kdtree.zsfx"
INF = float("inf")

# the engine's call shapes, then some that cut harder
ENGINE_KNN = [(1, INF), (1, 60.0), (6, 3000.0), (8, 3000.0), (60, 3000.0)]
ENGINE_RADII = [100.0, 250.0, 400.0, 800.0, 1000.0, 1500.0]


def preorder(node, out):
    out.append((node.split_dim, node.split if node.split_dim != -1 else 0.0, node.children))
    if node.split_dim != -1:
        preorder(node.lesser, out)
        preorder(node.greater, out)


def sq(pts, x):
    """scipy's squared distances: (0 + dx*dx) + dy*dy with dx = data - query (one rounding per op)."""
    dx = pts[:, 0] - x[0]
    dy = pts[:, 1] - x[1]
    return (0.0 + dx * dx) + dy * dy


class Recorder:
    def __init__(self):
        self.cases = []
        self.pts, self.indices = [], []
        self.node_dim, self.node_split, self.node_children = [], [], []
        self.knn_case, self.knn_q, self.knn_k, self.knn_ub, self.knn_d, self.knn_i = [], [], [], [], [], []
        self.ball_case, self.ball_q, self.ball_r, self.ball_len, self.ball_i = [], [], [], [], []

    def case(self, name: str, pts: np.ndarray, rng: np.random.Generator, n_queries: int = 16,
             radii=None, knn=(), big_k: bool | None = None):
        pts = np.ascontiguousarray(pts, np.float64).reshape(-1, 2)
        n = len(pts)
        tree = cKDTree(pts)
        ci = len(self.cases)
        nodes = []
        preorder(tree.tree, nodes)
        self.cases.append({"name": name, "n": n, "nodes": len(nodes)})
        self.pts.append(pts)
        self.indices.append(np.asarray(tree.indices, np.int64))
        for d, s, c in nodes:
            self.node_dim.append(d)
            self.node_split.append(s)
            self.node_children.append(c)

        radii = ENGINE_RADII if radii is None else radii
        big_k = n <= 100 if big_k is None else big_k
        qs = self.queries(pts, rng, n_queries)
        for x in qs:
            shapes = list(ENGINE_KNN) + list(knn)
            if big_k:
                shapes.append((n + 3, INF))
            if n:
                # bounds equal to an exact data distance: strict `<` drops that point
                ds = np.unique(np.sqrt(sq(pts, x)))
                for j in (0, len(ds) // 3, len(ds) - 1):
                    shapes.append((min(8, n + 1), float(ds[j])))
                    shapes.append((min(8, n + 1), float(np.nextafter(ds[j], INF))))
            for k, ub in shapes:
                d, i = tree.query(x, k=k, distance_upper_bound=ub)
                self.knn_case.append(ci)
                self.knn_q.append(x)
                self.knn_k.append(k)
                self.knn_ub.append(ub)
                self.knn_d.extend(np.atleast_1d(d).astype(np.float64).tolist())
                self.knn_i.extend(np.atleast_1d(i).astype(np.int64).tolist())
            rs = [0.0] + list(radii)
            if n:
                ds = np.unique(np.sqrt(sq(pts, x)))
                for j in (0, 1, min(12, len(ds) // 2)):
                    if j < len(ds):
                        v = float(ds[j])
                        rs += [v, float(np.nextafter(v, 0.0)), float(np.nextafter(v, INF))]
            for r in rs:
                res = tree.query_ball_point(x, r)
                self.ball_case.append(ci)
                self.ball_q.append(x)
                self.ball_r.append(r)
                self.ball_len.append(len(res))
                self.ball_i.extend(int(v) for v in res)

    @staticmethod
    def queries(pts, rng, m):
        n = len(pts)
        if n == 0:
            return [np.array([1.0, 1.0]), np.array([-5.0, 3.0])]
        lo, hi = pts.min(axis=0), pts.max(axis=0)
        span = np.maximum(hi - lo, 1.0)
        out = []
        for j in range(m):
            kind = j % 4
            if kind == 0:                                     # on a data point
                x = pts[rng.integers(n)].copy()
            elif kind == 1:                                   # between two data points
                a, b = pts[rng.integers(n)], pts[rng.integers(n)]
                x = (a + b) / 2
            elif kind == 2:                                   # anywhere in the box
                x = lo + rng.random(2) * span
            else:                                             # outside the box
                x = lo + (rng.random(2) * 3 - 1) * span
                j = int(rng.integers(2))
                x[j] = lo[j] - 0.25 * span[j] if rng.random() < 0.5 else hi[j] + 0.25 * span[j]
            out.append(np.asarray(x, np.float64))
        return out


def introselect_killer(n: int) -> np.ndarray:
    """Values that drive libstdc++'s std::nth_element(first, first + n/2, last) past its depth
    limit into the heap-select fallback (McIlroy's "antiqsort" adversary run against a Python
    copy of GCC's __introselect, which cKDTree's build calls at the root). Returns float values
    and asserts the fallback was reached, so the fixture exercises that path of the port."""
    gas = n
    val = [gas] * n
    state = {"solid": 0, "cand": 0, "heap": 0}

    def less(x, y):
        if val[x] == gas and val[y] == gas:
            z = x if x == state["cand"] else y
            val[z] = state["solid"]
            state["solid"] += 1
        if val[x] == gas:
            state["cand"] = x
        elif val[y] == gas:
            state["cand"] = y
        return val[x] < val[y]

    v = list(range(n))

    def adjust_heap(lo, hole, ln, value):
        top, second = hole, hole
        while second < (ln - 1) // 2:
            second = 2 * (second + 1)
            if less(v[lo + second], v[lo + second - 1]):
                second -= 1
            v[lo + hole] = v[lo + second]
            hole = second
        if ln % 2 == 0 and second == (ln - 2) // 2:
            second = 2 * (second + 1)
            v[lo + hole] = v[lo + second - 1]
            hole = second - 1
        parent = (hole - 1) // 2
        while hole > top and less(v[lo + parent], value):
            v[lo + hole] = v[lo + parent]
            hole = parent
            parent = (hole - 1) // 2
        v[lo + hole] = value

    def heap_select(first, middle, last):
        ln = middle - first
        if ln >= 2:
            parent = (ln - 2) // 2
            while True:
                adjust_heap(first, parent, ln, v[first + parent])
                if parent == 0:
                    break
                parent -= 1
        for i in range(middle, last):
            if less(v[i], v[first]):
                value = v[i]
                v[i] = v[first]
                adjust_heap(first, 0, ln, value)

    def median_to_first(r, a, b, c):
        if less(v[a], v[b]):
            m = b if less(v[b], v[c]) else (c if less(v[a], v[c]) else a)
        elif less(v[a], v[c]):
            m = a
        else:
            m = c if less(v[b], v[c]) else b
        v[r], v[m] = v[m], v[r]

    nth, first, last, depth = n // 2, 0, n, 2 * (n.bit_length() - 1)
    while last - first > 3:
        if depth == 0:
            state["heap"] += 1
            heap_select(first, nth + 1, last)
            v[first], v[nth] = v[nth], v[first]
            break
        depth -= 1
        median_to_first(first, first + 1, first + (last - first) // 2, last - 1)
        lo, hi, piv = first + 1, last, first
        while True:
            while less(v[lo], v[piv]):
                lo += 1
            hi -= 1
            while less(v[piv], v[hi]):
                hi -= 1
            if not lo < hi:
                break
            v[lo], v[hi] = v[hi], v[lo]
            lo += 1
        if lo <= nth:
            first = lo
        else:
            last = lo
    assert state["heap"] == 1, "the adversary did not reach the heap-select fallback"
    return np.asarray(val, np.float64)


def record() -> Recorder:
    rec = Recorder()
    rng = np.random.default_rng(20261217)

    # uniform random points, county scale (about 300 m apart)
    for n in (1, 2, 15, 16, 17, 33, 100, 1000):
        side = max(np.sqrt(n), 1.0) * 300.0
        rec.case(f"uniform_{n}", rng.random((n, 2)) * side, rng)
    # the engine's shape: float32 columns stacked to float64, a county of 70 km
    p = (rng.random((20000, 2)) * 70000.0).astype(np.float32).astype(np.float64)
    rec.case("uniform_f32_20000", p, rng, n_queries=24)
    p = (rng.random((1000, 2)) * 9000.0).astype(np.float32).astype(np.float64)
    rec.case("uniform_f32_1000", p, rng)
    rec.case("empty", np.zeros((0, 2)), rng)

    # clustered buildings (towns), float32, with exact repeats of some
    centres = rng.random((12, 2)) * 60000.0 + 5000.0
    c = centres[rng.integers(12, size=4000)] + rng.normal(0, 600.0, (4000, 2))
    c = np.concatenate([c, c[rng.integers(4000, size=300)]])
    rec.case("towns_f32_4300", c.astype(np.float32).astype(np.float64), rng, n_queries=20, radii=(100.0, 400.0, 1000.0))

    # heavy duplicates
    sites = rng.random((20, 2)) * 5000.0
    rec.case("dups_300_of_20", sites[rng.integers(20, size=300)], rng, radii=(300.0, 1000.0))
    rec.case("same_point_60", np.tile([[1234.5, 678.25]], (60, 1)), rng, radii=(1.0, 1e6))
    rec.case("same_point_40_plus_1", np.concatenate([np.tile([[10.0, 10.0]], (40, 1)), [[11.0, 10.0]]]), rng,
             radii=(0.5, 1.0, 2.0))
    rec.case("two_sites_120", np.repeat([[0.0, 0.0], [500.0, 500.0]], 60, axis=0)[rng.permutation(120)], rng,
             radii=(100.0, 1000.0))

    # integer grids: ties everywhere
    g = np.stack(np.meshgrid(np.arange(30.0), np.arange(30.0)), -1).reshape(-1, 2)
    rec.case("grid_30x30_unit", g, rng, radii=(1.0, 2.0, 5.0, np.sqrt(2.0), 3.0), knn=((4, 1.0), (9, 2.0), (25, INF)))
    rec.case("grid_30x30_unit_shuffled", g[rng.permutation(len(g))], rng, radii=(1.0, 5.0), knn=((4, 1.0), (13, INF)))
    g50 = np.stack(np.meshgrid(np.arange(40.0), np.arange(25.0)), -1).reshape(-1, 2) * 50.0 + 1000.0
    rec.case("grid_buildings_50m", np.concatenate([g50, g50[::7]]), rng, radii=(50.0, 100.0, 250.0, 400.0),
             knn=((5, 50.0), (13, 100.0)))
    g5 = np.stack(np.meshgrid(np.arange(5.0), np.arange(5.0)), -1).reshape(-1, 2)
    rec.case("grid_5x5", g5, rng, radii=(1.0, 2.0, 2.5), knn=((5, INF), (9, 1.5)))
    gi = np.stack(np.meshgrid(np.arange(60.0), np.arange(20.0)), -1).reshape(-1, 2) * 3.0
    rec.case("grid_60x20_step3", gi[rng.permutation(len(gi))], rng, radii=(3.0, 15.0), knn=((12, 6.0),))

    # equal x or equal y
    rec.case("equal_x_200", np.column_stack([np.full(200, 777.0), rng.random(200) * 4000.0]), rng)
    rec.case("equal_y_200", np.column_stack([rng.random(200) * 4000.0, np.full(200, 333.0)]), rng)
    rec.case("two_columns_300", np.column_stack([np.where(rng.random(300) < 0.5, 100.0, 900.0),
                                                 np.round(rng.random(300) * 50.0) * 20.0]), rng,
             radii=(20.0, 100.0, 800.0))
    rec.case("equal_y_ints_100", np.column_stack([np.round(rng.random(100) * 30.0), np.full(100, 5.0)]), rng,
             radii=(1.0, 2.0, 5.0))

    # adversarial order for GCC's introselect: the root's nth_element falls back to heap select
    x = introselect_killer(1000)
    rec.case("introselect_killer_1000", np.column_stack([x * 10.0, rng.random(1000) * 2.0]), rng,
             radii=(5.0, 30.0, 200.0))
    return rec


def payload(rec: Recorder) -> tuple[dict, dict]:
    header = {"schema": "kdtree-golden", "version": 1, "scipy": scipy.__version__, "numpy": np.__version__,
              "tree": {"leafsize": 16, "balanced_tree": True, "compact_nodes": True},
              "cases": rec.cases}
    arrays = {
        "pts": np.concatenate(rec.pts).reshape(-1, 2),
        "indices": np.concatenate(rec.indices).astype(np.int32),
        "node_dim": np.asarray(rec.node_dim, np.int32),
        "node_split": np.asarray(rec.node_split, np.float64),
        "node_children": np.asarray(rec.node_children, np.int32),
        "knn_case": np.asarray(rec.knn_case, np.int32),
        "knn_q": np.asarray(rec.knn_q, np.float64).reshape(-1, 2),
        "knn_k": np.asarray(rec.knn_k, np.int32),
        "knn_ub": np.asarray(rec.knn_ub, np.float64),
        "knn_d": np.asarray(rec.knn_d, np.float64),
        "knn_i": np.asarray(rec.knn_i, np.int32),
        "ball_case": np.asarray(rec.ball_case, np.int32),
        "ball_q": np.asarray(rec.ball_q, np.float64).reshape(-1, 2),
        "ball_r": np.asarray(rec.ball_r, np.float64),
        "ball_len": np.asarray(rec.ball_len, np.int32),
        "ball_i": np.asarray(rec.ball_i, np.int32),
    }
    return header, arrays


def write(path: Path) -> Path:
    header, arrays = payload(record())
    return zsfx.write(path, header, arrays)


def first_difference(a: Path, b: Path) -> str:
    ha, aa = zsfx.read(a)
    hb, ab = zsfx.read(b)
    for k in ("schema", "version", "scipy", "numpy", "tree", "cases"):
        if ha.get(k) != hb.get(k):
            return f"header {k}: {ha.get(k)!r} vs {hb.get(k)!r}"
    for k in aa:
        if k not in ab:
            return f"array {k} missing"
        x, y = aa[k], ab[k]
        if x.shape != y.shape:
            return f"array {k}: shape {x.shape} vs {y.shape}"
        bad = np.nonzero(x.reshape(len(x), -1).view(np.uint8) != y.reshape(len(y), -1).view(np.uint8))[0]
        if bad.size:
            return f"array {k}: first difference at row {int(bad[0])}: {x[bad[0]]!r} vs {y[bad[0]]!r}"
    return "layout differs (same header and values)"


def check(path: Path) -> int:
    with tempfile.TemporaryDirectory() as d:
        fresh = write(Path(d) / "fresh.zsfx")
        if fresh.read_bytes() == path.read_bytes():
            h, a = zsfx.read(path)
            print(f"OK {path}: {len(h['cases'])} cases, {a['pts'].shape[0]} points, {a['node_dim'].size} nodes, "
                  f"{a['knn_k'].size} knn queries, {a['ball_r'].size} ball queries, scipy {h['scipy']}")
            return 0
        print(f"DIFFERS {path}: {first_difference(fresh, path)}")
        return 1


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("cmd", choices=["write", "check"])
    ap.add_argument("--file", type=Path, default=OUT)
    a = ap.parse_args()
    if a.cmd == "write":
        p = write(a.file)
        print(f"wrote {p} ({p.stat().st_size} bytes)")
        return 0
    return check(a.file)


if __name__ == "__main__":
    sys.exit(main())
