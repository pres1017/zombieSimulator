//! Routes on the road network: the port of `zombiesim.world.Router`.
//!
//! Like the Python router this searches *from the destination* over reversed edges, so one
//! search answers "next hop toward dest" from everywhere, and keeps the most recently used
//! trees (`run.routing_cache_trees`, least recently used out first). Walking searches stop
//! at `max(3 km, 3 x the straight-line distance)` and search the whole map when the walker's
//! node lies beyond that; driving searches always cover the map. Closed roads cost
//! [`BLOCKED_COST`] seconds, and any change to them empties the cache.
//!
//! Every answer (`path`, `distance`) is a function of the roads, which are closed, and the
//! request alone. The cache and the cut-off searches change how many searches run, never an
//! answer: a search cut off at a distance settles the nodes within it in the same order, with
//! the same predecessors, as a whole-map search does. `RouterStats` counts searches so the
//! cache behaviour can still be compared with Python's call for call.

use crate::csr::Csr;
use crate::dijkstra::{Search, NULL_PRED};
use crate::error::Result;
use crate::roads::Roads;

/// The driving cost of a closed road, in seconds (as Python's `Router.BLOCKED_COST`).
pub const BLOCKED_COST: f32 = 1e9;
/// Python's default `max_nodes` for `path`.
pub const DEFAULT_MAX_NODES: usize = 4000;
/// A walking search reaches at least this far (metres).
pub const MIN_WALK_REACH: f64 = 3000.0;

/// How cached trees are held. Both give the same answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TreeStore {
    /// Every tree as two whole-map arrays, `f32` distances and `i32` predecessors, as Python
    /// stores them: about 8 bytes x nodes per tree (215 KB on the Navarro map).
    Dense,
    /// Whole-map trees as above; cut-off walking trees as just the nodes they reached.
    Compact,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct RouterStats {
    /// Dijkstra runs, as Python counts calls to `dijkstra`.
    pub searches: u64,
    /// Of those, walking searches cut off at a distance.
    pub limited: u64,
    /// Whole-map searches run because a cut-off search didn't reach the walker.
    pub retries: u64,
    /// Requests answered from a cached tree.
    pub hits: u64,
    /// Requests that found no tree for their destination.
    pub misses: u64,
    /// Requests that found a cut-off tree that didn't reach them.
    pub short: u64,
    /// Trees let go because the cache was full.
    pub evicted: u64,
}

enum TreeData {
    Dense {
        dist: Box<[f32]>,
        pred: Box<[i32]>,
    },
    /// Nodes in id order, with their distances and predecessors.
    Sparse {
        nodes: Box<[u32]>,
        dist: Box<[f32]>,
        pred: Box<[i32]>,
    },
}

struct Tree {
    reach: f64,
    data: TreeData,
}

impl Tree {
    fn from_search(s: &Search, reach: f64, store: TreeStore) -> Tree {
        let data = if reach == f64::INFINITY || store == TreeStore::Dense {
            let n = s.n_nodes() as u32;
            TreeData::Dense {
                dist: (0..n).map(|v| s.dist(v) as f32).collect(),
                pred: (0..n).map(|v| s.pred(v)).collect(),
            }
        } else {
            let mut nodes = s.reached().to_vec();
            nodes.sort_unstable();
            TreeData::Sparse {
                dist: nodes.iter().map(|&v| s.dist(v) as f32).collect(),
                pred: nodes.iter().map(|&v| s.pred(v)).collect(),
                nodes: nodes.into_boxed_slice(),
            }
        };
        Tree { reach, data }
    }

    #[inline]
    fn dist(&self, v: u32) -> f32 {
        match &self.data {
            TreeData::Dense { dist, .. } => dist[v as usize],
            TreeData::Sparse { nodes, dist, .. } => nodes.binary_search(&v).map_or(f32::INFINITY, |i| dist[i]),
        }
    }

    #[inline]
    fn pred(&self, v: u32) -> i32 {
        match &self.data {
            TreeData::Dense { pred, .. } => pred[v as usize],
            TreeData::Sparse { nodes, pred, .. } => nodes.binary_search(&v).map_or(NULL_PRED, |i| pred[i]),
        }
    }

    fn bytes(&self) -> usize {
        match &self.data {
            TreeData::Dense { dist, .. } => dist.len() * 8,
            TreeData::Sparse { nodes, .. } => nodes.len() * 12,
        }
    }
}

const NONE: u32 = u32::MAX;

struct Slot {
    key: u32,
    tree: Tree,
    prev: u32,
    next: u32,
}

/// Trees by (destination, mode), least recently used first: a doubly linked list over slots,
/// found through a table indexed by key (no hashing, no iteration-order questions).
struct Lru {
    slot_of: Vec<u32>,
    slots: Vec<Slot>,
    free: Vec<u32>,
    head: u32,
    tail: u32,
    len: usize,
}

impl Lru {
    fn new(n_keys: usize) -> Lru {
        Lru { slot_of: vec![NONE; n_keys], slots: Vec::new(), free: Vec::new(), head: NONE, tail: NONE, len: 0 }
    }

    fn unlink(&mut self, s: u32) {
        let (p, n) = (self.slots[s as usize].prev, self.slots[s as usize].next);
        if p == NONE {
            self.head = n
        } else {
            self.slots[p as usize].next = n
        }
        if n == NONE {
            self.tail = p
        } else {
            self.slots[n as usize].prev = p
        }
    }

    fn push_back(&mut self, s: u32) {
        self.slots[s as usize].prev = self.tail;
        self.slots[s as usize].next = NONE;
        if self.tail == NONE {
            self.head = s
        } else {
            self.slots[self.tail as usize].next = s
        }
        self.tail = s;
    }

    /// The slot holding `key`, now the most recently used.
    fn touch(&mut self, key: u32) -> Option<u32> {
        let s = self.slot_of[key as usize];
        if s == NONE {
            return None;
        }
        if self.tail != s {
            self.unlink(s);
            self.push_back(s);
        }
        Some(s)
    }

    /// Store `tree` under `key`: in place if the key is there (its place in the order kept,
    /// as an `OrderedDict` assignment keeps it), else as the most recently used.
    fn put(&mut self, key: u32, tree: Tree) -> u32 {
        let s = self.slot_of[key as usize];
        if s != NONE {
            self.slots[s as usize].tree = tree;
            return s;
        }
        let slot = Slot { key, tree, prev: NONE, next: NONE };
        let s = match self.free.pop() {
            Some(s) => {
                self.slots[s as usize] = slot;
                s
            }
            None => {
                self.slots.push(slot);
                (self.slots.len() - 1) as u32
            }
        };
        self.slot_of[key as usize] = s;
        self.push_back(s);
        self.len += 1;
        s
    }

    fn pop_oldest(&mut self) {
        let s = self.head;
        if s == NONE {
            return;
        }
        self.unlink(s);
        let key = self.slots[s as usize].key;
        self.slot_of[key as usize] = NONE;
        // let the tree's memory go now; the slot is reused
        self.slots[s as usize].tree =
            Tree { reach: 0.0, data: TreeData::Sparse { nodes: Box::new([]), dist: Box::new([]), pred: Box::new([]) } };
        self.free.push(s);
        self.len -= 1;
    }

    fn clear(&mut self) {
        while self.len > 0 {
            self.pop_oldest();
        }
    }
}

/// Where the tree for the current request is: a cached slot, or the search just run.
#[derive(Clone, Copy)]
enum At {
    Slot(u32),
    Search,
}

/// One routing request, for [`Router::answer_batch`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request {
    Path { src: u32, dest: u32, drive: bool, max_nodes: usize },
    Distance { src: u32, dest: u32, drive: bool },
}

#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    Path(Option<Vec<u32>>),
    Distance(f32),
}

pub struct Router {
    roads: Roads,
    blocked: Vec<bool>,
    version: u64,
    max_cache: usize,
    store: TreeStore,
    drive_rev: Csr,
    walk_rev: Csr,
    cache: Lru,
    search: Search,
    pub stats: RouterStats,
}

impl Router {
    pub fn new(roads: Roads, max_cache: usize, store: TreeStore) -> Result<Router> {
        roads.validate()?;
        let n = roads.n_nodes();
        let blocked = vec![false; roads.n_edges()];
        let drive_rev = drive_graph(&roads, &blocked);
        let walk_rev = walk_graph(&roads);
        Ok(Router {
            cache: Lru::new(2 * n),
            search: Search::new(n),
            roads,
            blocked,
            version: 0,
            max_cache,
            store,
            drive_rev,
            walk_rev,
            stats: RouterStats::default(),
        })
    }

    pub fn roads(&self) -> &Roads {
        &self.roads
    }

    /// Bumped on every change to which roads are closed.
    pub fn version(&self) -> u64 {
        self.version
    }

    pub fn max_cache(&self) -> usize {
        self.max_cache
    }

    pub fn cached_trees(&self) -> usize {
        self.cache.len
    }

    /// Bytes held by cached trees' distances and predecessors (or node lists).
    pub fn cache_bytes(&self) -> usize {
        let mut s = self.cache.head;
        let mut total = 0;
        while s != NONE {
            total += self.cache.slots[s as usize].tree.bytes();
            s = self.cache.slots[s as usize].next;
        }
        total
    }

    /// The reversed graphs as Dijkstra reads them (driving, walking).
    pub fn graphs(&self) -> (&Csr, &Csr) {
        (&self.drive_rev, &self.walk_rev)
    }

    pub fn search_counters(&self) -> (u64, u64) {
        (self.search.relaxed, self.search.popped)
    }

    pub fn is_blocked(&self, edge: usize) -> bool {
        self.blocked[edge]
    }

    /// A new cache size; a smaller one lets the oldest trees go now.
    pub fn set_capacity(&mut self, max_cache: usize) {
        self.max_cache = max_cache;
        while self.cache.len > self.max_cache {
            self.cache.pop_oldest();
            self.stats.evicted += 1;
        }
    }

    /// Close (or reopen) a road. A change empties the cache.
    pub fn set_blocked(&mut self, edge: usize, blocked: bool) {
        if self.blocked[edge] != blocked {
            self.blocked[edge] = blocked;
            self.version += 1;
            self.cache.clear();
            // only driving costs depend on closures; Python rebuilds both graphs, to the same walking one
            self.drive_rev = drive_graph(&self.roads, &self.blocked);
        }
    }

    /// Close or reopen several roads at once: the same result as calling `set_blocked` for
    /// each, with one rebuild of the driving graph (a loaded game restores its closures this way).
    pub fn set_blocked_many(&mut self, changes: impl IntoIterator<Item = (usize, bool)>) {
        let mut changed = false;
        for (edge, blocked) in changes {
            if self.blocked[edge] != blocked {
                self.blocked[edge] = blocked;
                self.version += 1;
                changed = true;
            }
        }
        if changed {
            self.cache.clear();
            self.drive_rev = drive_graph(&self.roads, &self.blocked);
        }
    }

    /// The straight-line distance between two nodes, in metres, as Python computes it:
    /// the coordinate differences in `f32`, then `math.hypot` in `f64`.
    pub fn crow(&self, a: u32, b: u32) -> f64 {
        let (r, a, b) = (&self.roads, a as usize, b as usize);
        hypot((r.node_x[a] - r.node_x[b]) as f64, (r.node_y[a] - r.node_y[b]) as f64)
    }

    /// How far a walking search toward `dest` reaches for a walker at `src`.
    pub fn walk_reach(&self, src: u32, dest: u32) -> f64 {
        MIN_WALK_REACH.max(3.0 * self.crow(src, dest))
    }

    fn tree(&mut self, dest: u32, drive: bool, src: Option<u32>) -> At {
        let key = dest * 2 + drive as u32;
        let mut cached_reach = None;
        if let Some(s) = self.cache.touch(key) {
            let t = &self.cache.slots[s as usize].tree;
            if src.is_none() || t.reach == f64::INFINITY || t.dist(src.unwrap()).is_finite() {
                self.stats.hits += 1;
                return At::Slot(s);
            }
            cached_reach = Some(t.reach);
            self.stats.short += 1;
        } else {
            self.stats.misses += 1;
        }
        let mut reach = match (drive, src) {
            (true, _) | (_, None) => f64::INFINITY,
            (false, Some(src)) => {
                let r = self.walk_reach(src, dest);
                match cached_reach {
                    Some(had) if had >= r => f64::INFINITY, // a second miss: the whole map
                    _ => r,
                }
            }
        };
        let g = if drive { &self.drive_rev } else { &self.walk_rev };
        self.search.run(g, dest, reach);
        self.stats.searches += 1;
        if reach < f64::INFINITY {
            self.stats.limited += 1;
            if !(self.search.dist(src.unwrap()) as f32).is_finite() {
                // farther by road than the search went: the whole map after all
                reach = f64::INFINITY;
                self.search.run(g, dest, reach);
                self.stats.searches += 1;
                self.stats.retries += 1;
            }
        }
        if self.max_cache == 0 {
            return At::Search;
        }
        let s = self.cache.put(key, Tree::from_search(&self.search, reach, self.store));
        while self.cache.len > self.max_cache {
            self.cache.pop_oldest();
            self.stats.evicted += 1;
        }
        // the new tree is the most recently used, so it survives unless the cache holds none
        At::Slot(s)
    }

    #[inline]
    fn dist_at(&self, at: At, v: u32) -> f32 {
        match at {
            At::Slot(s) => self.cache.slots[s as usize].tree.dist(v),
            At::Search => self.search.dist(v) as f32,
        }
    }

    #[inline]
    fn pred_at(&self, at: At, v: u32) -> i32 {
        match at {
            At::Slot(s) => self.cache.slots[s as usize].tree.pred(v),
            At::Search => self.search.pred(v),
        }
    }

    fn walk_back(&self, at: At, src: u32, dest: u32, max_nodes: usize) -> Option<Vec<u32>> {
        let d = self.dist_at(at, src);
        if !d.is_finite() || d >= BLOCKED_COST {
            return None;
        }
        let mut out = vec![src];
        let mut cur = src;
        while cur != dest && out.len() < max_nodes {
            let p = self.pred_at(at, cur);
            if p < 0 {
                return None;
            }
            cur = p as u32;
            out.push(cur);
        }
        (cur == dest).then_some(out)
    }

    /// The nodes from `src` to `dest`, both included, or `None` if there's no way (or only
    /// through a closed road, or the way is longer than `max_nodes` nodes).
    pub fn path(&mut self, src: u32, dest: u32, drive: bool, max_nodes: usize) -> Option<Vec<u32>> {
        if src == dest {
            return Some(vec![src]);
        }
        let at = self.tree(dest, drive, Some(src));
        self.walk_back(at, src, dest, max_nodes)
    }

    /// The drives to `dest` from each of `srcs` (sorted, each once), as [`Router::path`] gives them
    /// one by one, from one search that goes no further than the farthest of them. The cache is
    /// neither used nor changed.
    pub fn drives_to(&mut self, srcs: &[u32], dest: u32, max_nodes: usize) -> Vec<Option<Vec<u32>>> {
        self.search.run_until(&self.drive_rev, dest, srcs);
        self.stats.searches += 1;
        srcs.iter().map(|&s| self.walk_back(At::Search, s, dest, max_nodes)).collect()
    }

    /// Travel cost from `src` to `dest`: seconds driving, metres walking; `inf` if no way.
    /// A closed road on the way shows as a cost of 1e9 or more.
    pub fn distance(&mut self, src: u32, dest: u32, drive: bool) -> f32 {
        let at = self.tree(dest, drive, Some(src));
        self.dist_at(at, src)
    }

    /// Answer a set of requests made on the same roads, in their order, with at most one
    /// cut-off and one whole-map search per destination and mode. The answers are those the
    /// requests get one by one; the cache is neither used nor changed.
    ///
    /// Experimental. The engine asks for routes one at a time today, each decision before the
    /// next; this measures what asking for a tick's routes together would save
    /// (`docs/engine-phase3.md`). A recorded trace already knows every request. Live, later
    /// requests can depend on earlier answers: in `_walk_roads` four walking distances choose
    /// the destination node of the path asked for next. A live batch must keep that order.
    pub fn answer_batch(&mut self, requests: &[Request]) -> Vec<Answer> {
        let mut out: Vec<Option<Answer>> = vec![None; requests.len()];
        let mut order: Vec<u32> = (0..requests.len() as u32).collect();
        let key = |r: &Request| match *r {
            Request::Path { dest, drive, .. } | Request::Distance { dest, drive, .. } => dest * 2 + drive as u32,
        };
        // group by destination and mode; stable, so each group keeps request order
        order.sort_by_key(|&i| key(&requests[i as usize]));
        let mut k = 0;
        while k < order.len() {
            let first = &requests[order[k] as usize];
            let mut end = k + 1;
            while end < order.len() && key(&requests[order[end] as usize]) == key(first) {
                end += 1;
            }
            let group = &order[k..end];
            let (dest, drive) = match *first {
                Request::Path { dest, drive, .. } | Request::Distance { dest, drive, .. } => (dest, drive),
            };
            let srcs = group.iter().filter_map(|&i| match requests[i as usize] {
                Request::Path { src, .. } if src == dest => None,
                Request::Path { src, .. } | Request::Distance { src, .. } => Some(src),
            });
            let reach =
                if drive { f64::INFINITY } else { srcs.clone().map(|s| self.walk_reach(s, dest)).fold(0.0, f64::max) };
            let needs_search = srcs.clone().next().is_some();
            if needs_search {
                let g = if drive { &self.drive_rev } else { &self.walk_rev };
                self.search.run(g, dest, reach);
                self.stats.searches += 1;
                if reach < f64::INFINITY {
                    self.stats.limited += 1;
                    if srcs.clone().any(|s| !(self.search.dist(s) as f32).is_finite()) {
                        self.search.run(g, dest, f64::INFINITY);
                        self.stats.searches += 1;
                        self.stats.retries += 1;
                    }
                }
            }
            for &i in group {
                out[i as usize] = Some(match requests[i as usize] {
                    Request::Path { src, .. } if src == dest => Answer::Path(Some(vec![src])),
                    Request::Path { src, max_nodes, .. } => {
                        Answer::Path(self.walk_back(At::Search, src, dest, max_nodes))
                    }
                    Request::Distance { src, .. } => {
                        Answer::Distance(self.search_dist_or_zero(src, dest, needs_search))
                    }
                });
            }
            k = end;
        }
        out.into_iter().map(|a| a.expect("every request answered")).collect()
    }

    fn search_dist_or_zero(&self, src: u32, dest: u32, searched: bool) -> f32 {
        if !searched {
            debug_assert_eq!(src, dest);
            return 0.0; // only same-node requests in the group: no search ran
        }
        self.search.dist(src) as f32
    }
}

fn drive_graph(roads: &Roads, blocked: &[bool]) -> Csr {
    let t: Vec<f32> = (0..roads.n_edges())
        .map(|e| if blocked[e] { BLOCKED_COST } else { roads.e_len[e] / roads.e_speed[e] })
        .collect();
    Csr::from_edges(roads.n_nodes(), &roads.e_v, &roads.e_u, &t)
}

fn walk_graph(roads: &Roads) -> Csr {
    let len: Vec<f64> = roads.e_len.iter().map(|&l| l as f64).collect();
    Csr::from_edges(roads.n_nodes(), &roads.e_v, &roads.e_u, &len)
}

/// `sqrt(x*x + y*y)` rounded once, as Python's `math.hypot` gives it for two arguments.
///
/// The router's inputs are `f32` differences, whose squares are exact in `f64`; their sum is
/// kept exactly as a pair (two-sum), and one Newton step with a fused multiply-add corrects
/// the square root of the rounded sum. `tests/phase3` compares this with Python on a million
/// map coordinate pairs (`docs/engine-phase3.md`).
pub fn hypot(x: f64, y: f64) -> f64 {
    let (x, y) = (x.abs(), y.abs());
    if x == 0.0 || y == 0.0 {
        return x.max(y);
    }
    let (a, b) = (x * x, y * y);
    if !(a.is_finite() && b.is_finite()) || a < f64::MIN_POSITIVE || b < f64::MIN_POSITIVE {
        return x.hypot(y); // outside what a map produces: the platform's hypot
    }
    // exact products' rounding errors (zero for f32 inputs, kept for generality)
    let (ea, eb) = (x.mul_add(x, -a), y.mul_add(y, -b));
    let s = a + b;
    let bb = s - a;
    let es = (a - (s - bb)) + (b - bb) + ea + eb;
    let h = s.sqrt();
    // residual s + es - h*h, with h*h's rounding error taken by fma
    let r = (s - h * h) - h.mul_add(h, -(h * h)) + es;
    h + r / (2.0 * h)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hypot_known() {
        assert_eq!(hypot(3.0, 4.0), 5.0);
        assert_eq!(hypot(0.0, -2.5), 2.5);
        assert_eq!(hypot(1.0, 1.0), std::f64::consts::SQRT_2);
    }

    fn chain(n: u32) -> Roads {
        let mut u = vec![];
        let mut v = vec![];
        for i in 0..n - 1 {
            u.extend([i as i32, i as i32 + 1]);
            v.extend([i as i32 + 1, i as i32]);
        }
        let m = u.len();
        Roads::new(
            (0..n).map(|i| i as f32 * 100.0).collect(),
            vec![0.0; n as usize],
            &u,
            &v,
            vec![100.0; m],
            vec![10.0; m],
        )
        .unwrap()
    }

    #[test]
    fn lru_keeps_the_most_recent() {
        let mut r = Router::new(chain(10), 2, TreeStore::Compact).unwrap();
        r.path(0, 9, true, DEFAULT_MAX_NODES);
        r.path(0, 8, true, DEFAULT_MAX_NODES);
        r.path(1, 9, true, DEFAULT_MAX_NODES); // hit: 9 is now the most recent
        r.path(0, 7, true, DEFAULT_MAX_NODES); // evicts 8
        assert_eq!(r.stats.searches, 3);
        r.path(2, 9, true, DEFAULT_MAX_NODES);
        assert_eq!(r.stats.searches, 3);
        r.path(2, 8, true, DEFAULT_MAX_NODES);
        assert_eq!(r.stats.searches, 4);
        assert_eq!(r.cached_trees(), 2);
    }

    #[test]
    fn closures_cost_and_reopen() {
        let mut r = Router::new(chain(4), 150, TreeStore::Compact).unwrap();
        let e = 2; // 1 -> 2
        assert_eq!(r.path(0, 3, true, 10), Some(vec![0, 1, 2, 3]));
        r.set_blocked(e, true);
        assert_eq!(r.version(), 1);
        assert_eq!(r.path(0, 3, true, 10), None);
        assert!(r.distance(0, 3, true) >= BLOCKED_COST);
        assert_eq!(r.path(0, 3, false, 10), Some(vec![0, 1, 2, 3]), "walkers ignore closures");
        r.set_blocked(e, true);
        assert_eq!(r.version(), 1, "closing a closed road changes nothing");
        r.set_blocked(e, false);
        assert_eq!(r.path(0, 3, true, 10), Some(vec![0, 1, 2, 3]));
    }

    #[test]
    fn closing_many_at_once_is_closing_one_by_one() {
        let (mut a, mut b) = (
            Router::new(chain(9), 4, TreeStore::Compact).unwrap(),
            Router::new(chain(9), 4, TreeStore::Compact).unwrap(),
        );
        let changes = [(2, true), (5, true), (2, false), (7, true), (7, true)];
        for &(e, on) in &changes {
            a.set_blocked(e, on);
        }
        b.set_blocked_many(changes);
        assert_eq!(a.version(), b.version());
        assert_eq!(a.graphs(), b.graphs());
    }

    #[test]
    fn batch_answers_match_one_by_one() {
        let roads = chain(60);
        let reqs: Vec<Request> = (0..200u32)
            .map(|i| {
                let (src, dest, drive) = ((i * 37) % 60, (i * 11) % 7, i % 3 == 0);
                if i % 4 == 0 {
                    Request::Distance { src, dest, drive }
                } else {
                    Request::Path { src, dest, drive, max_nodes: 40 }
                }
            })
            .collect();
        let mut one = Router::new(roads.clone(), 0, TreeStore::Compact).unwrap();
        let want: Vec<Answer> = reqs
            .iter()
            .map(|r| match *r {
                Request::Path { src, dest, drive, max_nodes } => Answer::Path(one.path(src, dest, drive, max_nodes)),
                Request::Distance { src, dest, drive } => Answer::Distance(one.distance(src, dest, drive)),
            })
            .collect();
        let mut batch = Router::new(roads, 0, TreeStore::Compact).unwrap();
        assert_eq!(batch.answer_batch(&reqs), want);
        assert!(batch.stats.searches < one.stats.searches);
    }
}
