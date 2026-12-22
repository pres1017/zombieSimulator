//! Single-source Dijkstra that reproduces SciPy's `csgraph.dijkstra` step for step.
//!
//! SciPy 1.18 (`_shortest_path.pyx`, `_dijkstra` and `_dijkstra_scan_heap`) keeps a
//! `std::priority_queue` of `(-distance, node)` pairs, so it settles the smallest distance
//! first and, among equal distances, the *largest* node id first. It scans a node's edges in
//! CSR order and accepts a new distance only if it is strictly smaller and not beyond the
//! limit, setting the node's predecessor each time. A popped entry is skipped only when the
//! node's distance is already strictly smaller. Doing exactly that gives the same distances
//! and the same predecessor tree, ties included; `tests/` checks it against SciPy's answers.
//!
//! What differs is bookkeeping, not results: SciPy fills a whole `n`-long distance and
//! predecessor array for every search; this marks the nodes a search touched with a
//! generation number, so a short walking search costs what it reaches, not the whole map.
//! Two other queues were measured on the county trace and dropped, both slower than this one
//! (docs/engine-phase3.md): a 4-ary heap lowering keys in place (1.8x slower; only 4% of
//! entries go stale here), and a 4-ary heap of the same entries (1.35x slower).

use std::collections::BinaryHeap;

use crate::csr::Csr;

/// SciPy's predecessor for "none" (the source, and nodes not reached).
pub const NULL_PRED: i32 = -9999;

/// A heap key: greater for a smaller distance, then for a larger node id (`BinaryHeap` pops
/// the greatest). Distances are never negative or NaN, so their bit patterns sort as they do.
#[inline]
fn pack(d: f64, v: u32) -> u128 {
    (((u64::MAX - d.to_bits()) as u128) << 32) | v as u128
}

#[inline]
fn unpack(k: u128) -> (f64, u32) {
    (f64::from_bits(u64::MAX - (k >> 32) as u64), k as u32)
}

/// A node's state in the current search: valid only when `stamp` is the search's generation.
#[derive(Clone, Copy)]
struct NodeState {
    dist: f64,
    pred: i32,
    stamp: u32,
}

/// Reusable search state for one graph size: the arrays are allocated once.
pub struct Search {
    st: Vec<NodeState>,
    heap: BinaryHeap<u128>,
    generation: u32,
    reached: Vec<u32>,
    /// nodes a search that stops early still waits for
    want: Vec<bool>,
    /// Edges relaxed and heap entries popped, summed over all searches (for profiles).
    pub relaxed: u64,
    pub popped: u64,
}

impl Search {
    pub fn new(n_nodes: usize) -> Search {
        let unset = NodeState { dist: f64::INFINITY, pred: NULL_PRED, stamp: 0 };
        Search {
            st: vec![unset; n_nodes],
            heap: BinaryHeap::new(),
            generation: 0,
            reached: Vec::new(),
            want: vec![false; n_nodes],
            relaxed: 0,
            popped: 0,
        }
    }

    pub fn n_nodes(&self) -> usize {
        self.st.len()
    }

    /// The node's state, first set to "not reached" if this search hasn't touched it.
    #[inline]
    fn touch(&mut self, v: u32) -> &mut NodeState {
        let g = self.generation;
        let s = &mut self.st[v as usize];
        if s.stamp != g {
            *s = NodeState { dist: f64::INFINITY, pred: NULL_PRED, stamp: g };
            self.reached.push(v);
        }
        s
    }

    /// Shortest distances from `source` over `g`, no further than `limit` (`f64::INFINITY` for
    /// the whole graph). Read the answer with `dist`, `pred` and `reached`.
    pub fn run(&mut self, g: &Csr, source: u32, limit: f64) {
        self.run_for(g, source, limit, &[]);
    }

    /// As [`Search::run`] over the whole graph, but done as soon as every one of `wanted` (each
    /// named once) is settled. For those, and every node on their way back to `source`, the
    /// answers are the whole search's; what else it reached is not to be read.
    pub fn run_until(&mut self, g: &Csr, source: u32, wanted: &[u32]) {
        if !wanted.is_empty() {
            self.run_for(g, source, f64::INFINITY, wanted);
        }
    }

    fn run_for(&mut self, g: &Csr, source: u32, limit: f64, wanted: &[u32]) {
        assert_eq!(g.n_nodes(), self.n_nodes(), "graph and search sizes differ");
        self.generation = self.generation.wrapping_add(1);
        if self.generation == 0 {
            // after 2^32 searches: start the stamps over
            self.st.iter_mut().for_each(|s| s.stamp = 0);
            self.generation = 1;
        }
        self.reached.clear();
        self.heap.clear();
        wanted.iter().for_each(|&v| self.want[v as usize] = true);
        let mut left = wanted.len();
        self.touch(source).dist = 0.0;
        self.heap.push(pack(0.0, source));
        while let Some(k) = self.heap.pop() {
            let (d, v) = unpack(k);
            self.popped += 1;
            if self.st[v as usize].dist < d {
                continue; // a stale entry: v was settled at a smaller distance
            }
            if left > 0 && std::mem::take(&mut self.want[v as usize]) {
                left -= 1;
                if left == 0 {
                    return;
                }
            }
            let (to, w) = g.row(v);
            self.relaxed += to.len() as u64;
            for (&j, &wj) in to.iter().zip(w) {
                let next = d + wj;
                if next <= limit {
                    let s = self.touch(j);
                    if s.dist > next {
                        s.dist = next;
                        s.pred = v as i32;
                        self.heap.push(pack(next, j));
                    }
                }
            }
        }
        // (those never reached)
        wanted.iter().for_each(|&v| self.want[v as usize] = false);
    }

    /// The distance to `v` from the last search's source (`inf` if not reached).
    #[inline]
    pub fn dist(&self, v: u32) -> f64 {
        let s = &self.st[v as usize];
        if s.stamp == self.generation {
            s.dist
        } else {
            f64::INFINITY
        }
    }

    /// The node before `v` on its shortest path ([`NULL_PRED`] for the source and nodes not reached).
    #[inline]
    pub fn pred(&self, v: u32) -> i32 {
        let s = &self.st[v as usize];
        if s.stamp == self.generation {
            s.pred
        } else {
            NULL_PRED
        }
    }

    /// The nodes the last search reached, in the order first reached. Every one has a finite
    /// distance once the search is done.
    pub fn reached(&self) -> &[u32] {
        &self.reached
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn graph(n: usize, edges: &[(u32, u32, f64)]) -> Csr {
        let rows: Vec<u32> = edges.iter().map(|e| e.0).collect();
        let cols: Vec<u32> = edges.iter().map(|e| e.1).collect();
        let w: Vec<f64> = edges.iter().map(|e| e.2).collect();
        Csr::from_edges(n, &rows, &cols, &w)
    }

    #[test]
    fn equal_costs_settle_the_larger_node_first() {
        // 0 -> 1 and 0 -> 2 cost 1; both reach 3 at cost 2. Node 2 is settled first (larger id,
        // same distance), so it sets 3's predecessor; 1 then offers no strict improvement.
        let g = graph(4, &[(0, 1, 1.0), (0, 2, 1.0), (1, 3, 1.0), (2, 3, 1.0)]);
        let mut s = Search::new(4);
        s.run(&g, 0, f64::INFINITY);
        assert_eq!(s.dist(3), 2.0);
        assert_eq!(s.pred(3), 2);
        assert_eq!(s.pred(0), NULL_PRED);
    }

    #[test]
    fn limit_is_inclusive_and_stale_state_is_forgotten() {
        let g = graph(3, &[(0, 1, 2.0), (1, 2, 2.0)]);
        let mut s = Search::new(3);
        s.run(&g, 0, 2.0);
        assert_eq!((s.dist(1), s.dist(2)), (2.0, f64::INFINITY));
        assert_eq!(s.reached(), &[0, 1]);
        s.run(&g, 2, f64::INFINITY);
        assert_eq!((s.dist(0), s.dist(1), s.pred(1)), (f64::INFINITY, f64::INFINITY, NULL_PRED));
    }

    #[test]
    fn zero_weight_edges_are_edges() {
        let g = graph(3, &[(0, 1, 0.0), (1, 2, 0.0)]);
        let mut s = Search::new(3);
        s.run(&g, 0, 0.0);
        assert_eq!((s.dist(2), s.pred(2), s.pred(1)), (0.0, 1, 0));
    }

    /// A small deterministic generator (SplitMix64), so the test needs no crates.
    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^ (z >> 31)
        }
        fn below(&mut self, n: u64) -> u64 {
            self.next() % n
        }
    }

    /// The property the router's cache rests on: a search cut off at a limit gives, for every
    /// node within it, exactly the distance and predecessor of the whole-graph search, and
    /// reaches nothing beyond it. Also: distances are shortest (Bellman-Ford), and each
    /// predecessor lies on a shortest path. Random graphs full of ties (few distinct weights,
    /// zeros, duplicate edges, self loops).
    #[test]
    fn cut_off_searches_agree_with_whole_searches() {
        let mut rng = Rng(7);
        for case in 0..400 {
            let n = 2 + rng.below(60) as usize;
            let m = rng.below(4 * n as u64) as usize;
            let weights = [0.0, 1.0, 1.0, 2.0, 2.5, 3.0];
            let edges: Vec<(u32, u32, f64)> = (0..m)
                .map(|_| (rng.below(n as u64) as u32, rng.below(n as u64) as u32, weights[rng.below(6) as usize]))
                .collect();
            let g = graph(n, &edges);
            // the graph as searched: duplicate edges summed into one, as SciPy builds it
            let edges: Vec<(u32, u32, f64)> = (0..n as u32)
                .flat_map(|u| {
                    let (to, w) = g.row(u);
                    to.iter().zip(w).map(move |(&v, &w)| (u, v, w)).collect::<Vec<_>>()
                })
                .collect();
            let (mut full, mut cut) = (Search::new(n), Search::new(n));
            for _ in 0..5 {
                let src = rng.below(n as u64) as u32;
                full.run(&g, src, f64::INFINITY);
                // Bellman-Ford distances
                let mut bf = vec![f64::INFINITY; n];
                bf[src as usize] = 0.0;
                for _ in 0..n {
                    for &(u, v, w) in &edges {
                        bf[v as usize] = bf[v as usize].min(bf[u as usize] + w);
                    }
                }
                for v in 0..n as u32 {
                    assert_eq!(full.dist(v), bf[v as usize], "case {case} src {src} node {v}");
                    let p = full.pred(v);
                    if p >= 0 {
                        let ok = edges
                            .iter()
                            .any(|&(a, b, w)| a == p as u32 && b == v && full.dist(p as u32) + w == full.dist(v));
                        assert!(ok, "case {case}: pred of {v} not on a shortest path");
                    }
                }
                let limit = rng.below(7) as f64 * 0.5;
                cut.run(&g, src, limit);
                for v in 0..n as u32 {
                    if full.dist(v) <= limit {
                        assert_eq!(
                            (cut.dist(v), cut.pred(v)),
                            (full.dist(v), full.pred(v)),
                            "case {case} node {v} limit {limit}"
                        );
                    } else {
                        assert_eq!((cut.dist(v), cut.pred(v)), (f64::INFINITY, NULL_PRED));
                    }
                }
                assert!(cut.reached().iter().all(|&v| full.dist(v) <= limit));
                // stopped early, the way back from each node waited for is the same
                let mut wanted: Vec<u32> = (0..1 + rng.below(4)).map(|_| rng.below(n as u64) as u32).collect();
                wanted.sort_unstable();
                wanted.dedup();
                cut.run_until(&g, src, &wanted);
                for &v in &wanted {
                    let mut at = v;
                    loop {
                        assert_eq!(
                            (cut.dist(at), cut.pred(at)),
                            (full.dist(at), full.pred(at)),
                            "case {case} from {v}"
                        );
                        if full.pred(at) < 0 {
                            break;
                        }
                        at = full.pred(at) as u32;
                    }
                }
            }
        }
    }
}
