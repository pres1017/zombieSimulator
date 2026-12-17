//! `scipy.spatial.cKDTree` (scipy 1.18.1) for 2-D points: the same tree, answers, ties and order.
//!
//! A line-by-line port of scipy/spatial/ckdtree/src/{build,query,query_ball_point}.cxx,
//! rectangle.h and distance*.h, for the defaults the engine uses (leafsize 16,
//! `balanced_tree=True`, `compact_nodes=True`, p = 2, eps = 0, no periodic box).
//!
//! Build: each node with more than 16 points recomputes its bounding box from its points and
//! splits on the first dimension of largest spread (ties go to dimension 0). The split value is
//! the median: `std::nth_element` puts the element of rank n/2 in place, the split is its
//! coordinate, and `std::partition` of the lower half moves the points strictly below the split
//! to the front; that boundary is the cut. If none is below, the cut slides to just above the
//! minimum (`nextafter(min, +inf)`, partition of the whole range). A node whose points are all
//! identical (largest spread 0) stays a leaf, however many points it holds. The
//! wheel is built with GCC 14.2.1, so `nth_element` and `partition` are libstdc++'s
//! introselect and bidirectional partition, ported below; the permutation they leave in
//! `indices` fixes the order of ball queries and of tied neighbours.
//!
//! Distances are squared: `(0 + dx*dx) + dy*dy` with dx = data - query (no FMA: the wheel's
//! object code has none). k-nearest keeps points with `d2 < bound` (strict; bound = ub*ub, then
//! the current k-th distance once k are held) in scipy's own binary heap, and reports
//! `sqrt(d2)`. Ball queries keep `d2 <= r*r` and take whole subtrees whose box lies strictly
//! inside, pruning boxes strictly outside, with scipy's rectangle distance tracker.
//!
//! Verified bit for bit against scipy by `tests/phase3/geo/kdtree.zsfx`
//! (tools/phase3/kdtree_golden.py): the index permutation, every node, and every answer.

/// A tree node, in scipy's order (pre-order: a node, then its `less` subtree, then `greater`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Node {
    /// -1 for a leaf.
    pub split_dim: i64,
    pub split: f64,
    pub start: usize,
    pub end: usize,
    pub less: usize,
    pub greater: usize,
}

pub struct KdTree {
    pts: Vec<[f64; 2]>,
    indices: Vec<usize>,
    nodes: Vec<Node>,
    mins: [f64; 2],
    maxes: [f64; 2],
}

const LEAFSIZE: usize = 16;

impl KdTree {
    /// `cKDTree(points)` with the defaults (leafsize 16, balanced, compact).
    pub fn new(points: Vec<[f64; 2]>) -> KdTree {
        let n = points.len();
        // np.amax / np.amin over axis 0 (zeros for an empty tree)
        let (mut mins, mut maxes) = ([0.0; 2], [0.0; 2]);
        if let Some(p0) = points.first() {
            mins = *p0;
            maxes = *p0;
            for p in &points[1..] {
                for i in 0..2 {
                    if p[i] > maxes[i] {
                        maxes[i] = p[i];
                    }
                    if p[i] < mins[i] {
                        mins[i] = p[i];
                    }
                }
            }
        }
        let mut t = KdTree { pts: points, indices: (0..n).collect(), nodes: Vec::new(), mins, maxes };
        let (mut bmaxes, mut bmins) = (maxes, mins);
        t.build(0, n, &mut bmaxes, &mut bmins);
        t
    }

    pub fn len(&self) -> usize {
        self.pts.len()
    }

    pub fn is_empty(&self) -> bool {
        self.pts.is_empty()
    }

    /// The permutation the build leaves behind (scipy's `tree.indices`).
    pub fn indices(&self) -> &[usize] {
        &self.indices
    }

    /// The nodes in scipy's buffer order (pre-order), root first.
    pub fn nodes(&self) -> &[Node] {
        &self.nodes
    }

    /// build.cxx `build` with `_median = 1`, `_compact = 1`.
    fn build(&mut self, start: usize, end: usize, maxes: &mut [f64; 2], mins: &mut [f64; 2]) -> usize {
        let node_index = self.nodes.len();
        self.nodes.push(Node { split_dim: -1, split: 0.0, start, end, less: 0, greater: 0 });
        if end - start <= LEAFSIZE {
            return node_index;
        }
        // compact: recompute the box from the node's points
        let p0 = self.pts[self.indices[start]];
        *maxes = p0;
        *mins = p0;
        for j in start + 1..end {
            let q = self.pts[self.indices[j]];
            for i in 0..2 {
                let v = q[i];
                maxes[i] = if maxes[i] > v { maxes[i] } else { v };
                mins[i] = if mins[i] < v { mins[i] } else { v };
            }
        }
        let mut d = 0usize;
        let mut size = 0.0;
        for i in 0..2 {
            if maxes[i] - mins[i] > size {
                d = i;
                size = maxes[i] - mins[i];
            }
        }
        if maxes[d] == mins[d] {
            return node_index; // all points identical
        }
        let pts = &self.pts;
        let less = |a: usize, b: usize| pts[a][d] < pts[b][d];

        // median split. scipy partitions on `!(v >= split)`; the data are finite (cKDTree
        // rejects NaN and inf), so that is `v < split`
        let n_points = end - start;
        let mid = start + n_points / 2;
        nth_element(&mut self.indices[start..end], n_points / 2, &less);
        let mut split = pts[self.indices[mid]][d];
        let mut p = start + partition(&mut self.indices[start..mid], |a| pts[a][d] < split);

        if p == start {
            // no points below the split: slide it just above the minimum
            let min_idx = min_element(&self.indices[start..end], &less);
            split = next_up(pts[min_idx][d]);
            p = start + partition(&mut self.indices[start..end], |a| pts[a][d] < split);
        } else if p == end {
            let max_idx = max_element(&self.indices[start..end], &less);
            split = pts[max_idx][d];
            p = start + partition(&mut self.indices[start..end], |a| pts[a][d] < split);
        }
        // p == start || p == end cannot happen with compact nodes (scipy asserts !compact there)
        assert!(p != start && p != end, "kd-tree build: degenerate split");

        let l = self.build(start, p, maxes, mins);
        let g = self.build(p, end, maxes, mins);
        let n = &mut self.nodes[node_index];
        n.less = l;
        n.greater = g;
        n.split_dim = d as i64;
        n.split = split;
        node_index
    }

    /// `tree.query(x, k, distance_upper_bound=ub)`: k (distance, index) pairs nearest first,
    /// padded with `(inf, len())` where fewer than k lie within `ub`.
    pub fn query(&self, x: [f64; 2], k: usize, ub: f64) -> Vec<(f64, usize)> {
        let kmax = k;
        let mut out = Vec::with_capacity(k);
        if k == 0 {
            return out;
        }
        // node infos: (node, min_distance, side distances); ni1 is reused in place
        let mut pool: Vec<NodeInfo> = Vec::with_capacity(64);
        let mut q = Heap::new(12);
        let mut neighbors = Heap::new(kmax);

        let mut root = NodeInfo { node: 0, min_distance: 0.0, side: [0.0; 2] };
        for (i, &xi) in x.iter().enumerate() {
            let mut s = side_distance_from_min_max(xi, self.mins[i], self.maxes[i]);
            s *= s;
            root.side[i] = 0.0;
            root.update_side_distance(i, s);
        }
        pool.push(root);
        let mut ni1 = 0usize;
        let epsfac = 1.0f64; // 1 / (1 + 0)^2
        let mut dub = ub * ub;

        loop {
            let node = self.nodes[pool[ni1].node];
            if node.split_dim == -1 {
                for i in node.start..node.end {
                    let idx = self.indices[i];
                    let d = sqeuclid(self.pts[idx], x);
                    if d < dub {
                        if neighbors.n == kmax {
                            neighbors.remove();
                        }
                        neighbors.push(HeapItem { priority: -d, contents: idx });
                        if neighbors.n == kmax {
                            dub = -neighbors.peek().priority;
                        }
                    }
                }
                if q.n == 0 {
                    break;
                }
                ni1 = q.pop().contents;
            } else {
                let sd = node.split_dim as usize;
                let split = node.split;
                if pool[ni1].min_distance > dub * epsfac {
                    break;
                }
                let mut ni2v = pool[ni1];
                let side;
                if x[sd] < split {
                    pool[ni1].node = node.less;
                    ni2v.node = node.greater;
                    side = split - x[sd];
                } else {
                    pool[ni1].node = node.greater;
                    ni2v.node = node.less;
                    side = x[sd] - split;
                }
                ni2v.update_side_distance(sd, side * side);
                pool.push(ni2v);
                let mut ni2 = pool.len() - 1;
                if pool[ni1].min_distance > pool[ni2].min_distance {
                    std::mem::swap(&mut ni1, &mut ni2);
                }
                if pool[ni2].min_distance <= dub * epsfac {
                    q.push(HeapItem { priority: pool[ni2].min_distance, contents: ni2 });
                }
            }
        }

        // heapsort
        let nnb = neighbors.n;
        let mut sorted = vec![HeapItem { priority: 0.0, contents: 0 }; nnb];
        for i in (0..nnb).rev() {
            sorted[i] = neighbors.pop();
        }
        for it in &sorted {
            out.push(((-it.priority).sqrt(), it.contents));
        }
        out.resize(k, (f64::INFINITY, self.pts.len()));
        out
    }

    /// `tree.query_ball_point(x, r)` for one point: indices within r, in the tree's order
    /// (a many-point call sorts each list; sort the result for that).
    pub fn query_ball_point(&self, x: [f64; 2], r: f64) -> Vec<usize> {
        let mut results = Vec::new();
        let mut tr = Tracker::new(x, self.mins, self.maxes, r);
        self.traverse_checking(&mut results, 0, &mut tr);
        results
    }

    fn traverse_no_checking(&self, results: &mut Vec<usize>, node: usize) {
        let n = self.nodes[node];
        if n.split_dim == -1 {
            results.extend_from_slice(&self.indices[n.start..n.end]);
        } else {
            self.traverse_no_checking(results, n.less);
            self.traverse_no_checking(results, n.greater);
        }
    }

    fn traverse_checking(&self, results: &mut Vec<usize>, node: usize, tr: &mut Tracker) {
        let n = self.nodes[node];
        if tr.min_distance > tr.upper_bound * tr.epsfac {
        } else if tr.max_distance < tr.upper_bound / tr.epsfac {
            self.traverse_no_checking(results, node);
        } else if n.split_dim == -1 {
            let tub = tr.upper_bound;
            for i in n.start..n.end {
                let idx = self.indices[i];
                if sqeuclid(self.pts[idx], tr.point) <= tub {
                    results.push(idx);
                }
            }
        } else {
            tr.push(LESS, n.split_dim as usize, n.split);
            self.traverse_checking(results, n.less, tr);
            tr.pop();
            tr.push(GREATER, n.split_dim as usize, n.split);
            self.traverse_checking(results, n.greater, tr);
            tr.pop();
        }
    }
}

/// distance.h `sqeuclidean_distance_double(u = data point, v = query, 2)`: the four-lane
/// accumulator sums to 0, then the tail loop adds each squared difference in turn.
#[inline]
fn sqeuclid(u: [f64; 2], v: [f64; 2]) -> f64 {
    let mut s = 0.0 + 0.0 + 0.0 + 0.0;
    let d0 = u[0] - v[0];
    s += d0 * d0;
    let d1 = u[1] - v[1];
    s += d1 * d1;
    s
}

/// `PlainDist1D::side_distance_from_min_max`.
#[inline]
fn side_distance_from_min_max(x: f64, min: f64, max: f64) -> f64 {
    let mut s = 0.0;
    let mut t = x - max;
    if t > s {
        s = t;
    } else {
        t = min - x;
        if t > s {
            s = t;
        }
    }
    s
}

/// `std::nextafter(v, HUGE_VAL)` for finite v.
fn next_up(v: f64) -> f64 {
    if v == 0.0 {
        return f64::from_bits(1);
    }
    let b = v.to_bits();
    f64::from_bits(if v > 0.0 { b + 1 } else { b - 1 })
}

// ---- query.cxx: nodeinfo and the priority queue ---------------------------------------------

#[derive(Clone, Copy)]
struct NodeInfo {
    node: usize,
    min_distance: f64,
    side: [f64; 2],
}

impl NodeInfo {
    #[inline]
    fn update_side_distance(&mut self, d: usize, new_side: f64) {
        self.min_distance += new_side - self.side[d];
        self.side[d] = new_side;
    }
}

#[derive(Clone, Copy)]
struct HeapItem {
    priority: f64,
    contents: usize,
}

/// query.cxx `struct heap`: a binary min-heap on `priority`, with scipy's sift rules.
struct Heap {
    h: Vec<HeapItem>,
    n: usize,
}

impl Heap {
    fn new(cap: usize) -> Heap {
        Heap { h: Vec::with_capacity(cap), n: 0 }
    }

    #[inline]
    fn push(&mut self, item: HeapItem) {
        self.n += 1;
        let mut i = self.n - 1;
        if self.h.len() < self.n {
            self.h.push(item);
        } else {
            self.h[i] = item;
        }
        while i > 0 && self.h[i].priority < self.h[(i - 1) / 2].priority {
            self.h.swap(i, (i - 1) / 2);
            i = (i - 1) / 2;
        }
    }

    #[inline]
    fn peek(&self) -> HeapItem {
        self.h[0]
    }

    #[inline]
    fn remove(&mut self) {
        self.h[0] = self.h[self.n - 1];
        self.n -= 1;
        let nn = self.n;
        let (mut i, mut j, mut k) = (0usize, 1usize, 2usize);
        while (j < nn && self.h[i].priority > self.h[j].priority) || (k < nn && self.h[i].priority > self.h[k].priority)
        {
            let l = if k < nn && self.h[j].priority > self.h[k].priority { k } else { j };
            self.h.swap(l, i);
            i = l;
            j = 2 * i + 1;
            k = 2 * i + 2;
        }
    }

    #[inline]
    fn pop(&mut self) -> HeapItem {
        let it = self.h[0];
        self.remove();
        it
    }
}

// ---- rectangle.h: the rectangle-rectangle distance tracker (rect1 = the point) --------------

const LESS: u8 = 1;
const GREATER: u8 = 2;

struct StackItem {
    split_dim: usize,
    min_along_dim: f64,
    max_along_dim: f64,
    min_distance: f64,
    max_distance: f64,
}

struct Tracker {
    point: [f64; 2],
    /// rect2: the tree's box, narrowed as the traversal descends
    mins: [f64; 2],
    maxes: [f64; 2],
    epsfac: f64,
    upper_bound: f64,
    min_distance: f64,
    max_distance: f64,
    inaccurate_distance_limit: f64,
    stack: Vec<StackItem>,
}

impl Tracker {
    fn new(point: [f64; 2], mins: [f64; 2], maxes: [f64; 2], r: f64) -> Tracker {
        let mut t = Tracker {
            point,
            mins,
            maxes,
            epsfac: 1.0, // 1 / (1 + eps)^2 with eps = 0
            upper_bound: r * r,
            min_distance: 0.0,
            max_distance: 0.0,
            inaccurate_distance_limit: 0.0,
            stack: Vec::with_capacity(32),
        };
        let (mn, mx) = t.rect_rect();
        t.min_distance = mn;
        t.max_distance = mx;
        t.inaccurate_distance_limit = mx;
        t
    }

    /// `PlainDist1D::interval_interval` between the point and rect2 along k.
    #[inline]
    fn interval(&self, k: usize) -> (f64, f64) {
        let p = self.point[k];
        let min = 0.0f64.max((p - self.maxes[k]).max(self.mins[k] - p));
        let max = (p - self.mins[k]).max(self.maxes[k] - p);
        (min, max)
    }

    /// `BaseMinkowskiDistP2::interval_interval_p`.
    #[inline]
    fn interval_p(&self, k: usize) -> (f64, f64) {
        let (mn, mx) = self.interval(k);
        (mn * mn, mx * mx)
    }

    /// `BaseMinkowskiDistP2::rect_rect_p`.
    #[inline]
    fn rect_rect(&self) -> (f64, f64) {
        let (mut mn, mut mx) = (0.0, 0.0);
        for i in 0..2 {
            let (a, b) = self.interval_p(i);
            mn += a;
            mx += b;
        }
        (mn, mx)
    }

    fn push(&mut self, direction: u8, split_dim: usize, split_val: f64) {
        self.stack.push(StackItem {
            split_dim,
            min_along_dim: self.mins[split_dim],
            max_along_dim: self.maxes[split_dim],
            min_distance: self.min_distance,
            max_distance: self.max_distance,
        });
        let (min1, max1) = self.interval_p(split_dim);
        if direction == LESS {
            self.maxes[split_dim] = split_val;
        } else {
            self.mins[split_dim] = split_val;
        }
        let (min2, max2) = self.interval_p(split_dim);
        let lim = self.inaccurate_distance_limit;
        let subnomial = (self.min_distance < lim || self.max_distance < lim)
            || ((min1 != 0.0 && min1 < lim) || max1 < lim)
            || ((min2 != 0.0 && min2 < lim) || max2 < lim);
        if subnomial {
            let (mn, mx) = self.rect_rect();
            self.min_distance = mn;
            self.max_distance = mx;
        } else {
            self.min_distance += min2 - min1;
            self.max_distance += max2 - max1;
        }
    }

    fn pop(&mut self) {
        let it = self.stack.pop().expect("tracker stack underflow");
        self.min_distance = it.min_distance;
        self.max_distance = it.max_distance;
        self.mins[it.split_dim] = it.min_along_dim;
        self.maxes[it.split_dim] = it.max_along_dim;
    }
}

// ---- libstdc++ (GCC 14) algorithms, on index slices with a `less` on indices ----------------

/// `std::partition` (bidirectional version); returns the boundary within `v`.
fn partition(v: &mut [usize], pred: impl Fn(usize) -> bool) -> usize {
    let mut first = 0usize;
    let mut last = v.len();
    loop {
        loop {
            if first == last {
                return first;
            } else if pred(v[first]) {
                first += 1;
            } else {
                break;
            }
        }
        last -= 1;
        loop {
            if first == last {
                return first;
            } else if !pred(v[last]) {
                last -= 1;
            } else {
                break;
            }
        }
        v.swap(first, last);
        first += 1;
    }
}

/// `std::min_element`: the first smallest.
fn min_element(v: &[usize], less: &impl Fn(usize, usize) -> bool) -> usize {
    let mut r = v[0];
    for &x in &v[1..] {
        if less(x, r) {
            r = x;
        }
    }
    r
}

/// `std::max_element`: the first largest.
fn max_element(v: &[usize], less: &impl Fn(usize, usize) -> bool) -> usize {
    let mut r = v[0];
    for &x in &v[1..] {
        if less(r, x) {
            r = x;
        }
    }
    r
}

/// `std::nth_element(v.begin(), v.begin() + nth, v.end(), less)`.
fn nth_element(v: &mut [usize], nth: usize, less: &impl Fn(usize, usize) -> bool) {
    let len = v.len();
    if len == 0 || nth == len {
        return;
    }
    let lg = (usize::BITS - 1 - len.leading_zeros()) as usize;
    introselect(v, nth, lg * 2, less);
}

fn introselect(v: &mut [usize], nth: usize, mut depth_limit: usize, less: &impl Fn(usize, usize) -> bool) {
    let mut first = 0usize;
    let mut last = v.len();
    while last - first > 3 {
        if depth_limit == 0 {
            heap_select(&mut v[first..last], nth + 1 - first, less);
            v.swap(first, nth);
            return;
        }
        depth_limit -= 1;
        let cut = unguarded_partition_pivot(v, first, last, less);
        if cut <= nth {
            first = cut;
        } else {
            last = cut;
        }
    }
    insertion_sort(&mut v[first..last], less);
}

fn move_median_to_first(
    v: &mut [usize],
    result: usize,
    a: usize,
    b: usize,
    c: usize,
    less: &impl Fn(usize, usize) -> bool,
) {
    if less(v[a], v[b]) {
        if less(v[b], v[c]) {
            v.swap(result, b);
        } else if less(v[a], v[c]) {
            v.swap(result, c);
        } else {
            v.swap(result, a);
        }
    } else if less(v[a], v[c]) {
        v.swap(result, a);
    } else if less(v[b], v[c]) {
        v.swap(result, c);
    } else {
        v.swap(result, b);
    }
}

fn unguarded_partition_pivot(
    v: &mut [usize],
    first: usize,
    last: usize,
    less: &impl Fn(usize, usize) -> bool,
) -> usize {
    let mid = first + (last - first) / 2;
    move_median_to_first(v, first, first + 1, mid, last - 1, less);
    unguarded_partition(v, first + 1, last, first, less)
}

fn unguarded_partition(
    v: &mut [usize],
    mut first: usize,
    mut last: usize,
    pivot: usize,
    less: &impl Fn(usize, usize) -> bool,
) -> usize {
    loop {
        while less(v[first], v[pivot]) {
            first += 1;
        }
        last -= 1;
        while less(v[pivot], v[last]) {
            last -= 1;
        }
        if first >= last {
            return first;
        }
        v.swap(first, last);
        first += 1;
    }
}

fn insertion_sort(v: &mut [usize], less: &impl Fn(usize, usize) -> bool) {
    if v.is_empty() {
        return;
    }
    for i in 1..v.len() {
        if less(v[i], v[0]) {
            let val = v[i];
            v.copy_within(0..i, 1);
            v[0] = val;
        } else {
            // __unguarded_linear_insert
            let val = v[i];
            let mut last = i;
            let mut next = i - 1;
            while less(val, v[next]) {
                v[last] = v[next];
                last = next;
                next -= 1;
            }
            v[last] = val;
        }
    }
}

/// `std::__heap_select(first, middle, last)`: v = [first, last), middle = first + m.
fn heap_select(v: &mut [usize], m: usize, less: &impl Fn(usize, usize) -> bool) {
    make_heap(&mut v[..m], less);
    for i in m..v.len() {
        if less(v[i], v[0]) {
            // __pop_heap(first, middle, i)
            let value = v[i];
            v[i] = v[0];
            adjust_heap(&mut v[..m], 0, value, less);
        }
    }
}

fn make_heap(v: &mut [usize], less: &impl Fn(usize, usize) -> bool) {
    let len = v.len();
    if len < 2 {
        return;
    }
    let mut parent = (len - 2) / 2;
    loop {
        let value = v[parent];
        adjust_heap(v, parent, value, less);
        if parent == 0 {
            return;
        }
        parent -= 1;
    }
}

fn adjust_heap(v: &mut [usize], mut hole: usize, value: usize, less: &impl Fn(usize, usize) -> bool) {
    let len = v.len();
    let top = hole;
    let mut second = hole;
    while second < (len - 1) / 2 {
        second = 2 * (second + 1);
        if less(v[second], v[second - 1]) {
            second -= 1;
        }
        v[hole] = v[second];
        hole = second;
    }
    if len & 1 == 0 && second == (len - 2) / 2 {
        second = 2 * (second + 1);
        v[hole] = v[second - 1];
        hole = second - 1;
    }
    // __push_heap(first, hole, top, value)
    let mut parent = hole.wrapping_sub(1) / 2;
    while hole > top && less(v[parent], value) {
        v[hole] = v[parent];
        hole = parent;
        parent = hole.wrapping_sub(1) / 2;
    }
    v[hole] = value;
}

/// Replays `tests/phase3/geo/kdtree.zsfx` (tools/phase3/kdtree_golden.py): scipy's trees and
/// answers, compared bit for bit.
#[cfg(test)]
mod golden {
    use super::*;
    use crate::fixture::Fixture;
    use std::path::PathBuf;

    struct Golden {
        cases: Vec<(String, usize, usize)>,
        pts: Vec<f64>,
        indices: Vec<i32>,
        node_dim: Vec<i32>,
        node_split: Vec<f64>,
        node_children: Vec<i32>,
        knn_case: Vec<i32>,
        knn_q: Vec<f64>,
        knn_k: Vec<i32>,
        knn_ub: Vec<f64>,
        knn_d: Vec<f64>,
        knn_i: Vec<i32>,
        ball_case: Vec<i32>,
        ball_q: Vec<f64>,
        ball_r: Vec<f64>,
        ball_len: Vec<i32>,
        ball_i: Vec<i32>,
    }

    fn load() -> Golden {
        // ZSIM_KDTREE_GOLDEN names another recording (a larger stress run); the default is the
        // committed fixture
        let p = std::env::var_os("ZSIM_KDTREE_GOLDEN")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/phase3/geo/kdtree.zsfx"));
        let fx = Fixture::open(&p).unwrap();
        assert_eq!(fx.head_str("schema"), Some("kdtree-golden"));
        let cases = fx.header["cases"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| {
                let n = c["n"].as_u64().unwrap() as usize;
                let nodes = c["nodes"].as_u64().unwrap() as usize;
                (c["name"].as_str().unwrap().to_string(), n, nodes)
            })
            .collect();
        Golden {
            cases,
            pts: fx.f64s("pts").unwrap(),
            indices: fx.i32s("indices").unwrap(),
            node_dim: fx.i32s("node_dim").unwrap(),
            node_split: fx.f64s("node_split").unwrap(),
            node_children: fx.i32s("node_children").unwrap(),
            knn_case: fx.i32s("knn_case").unwrap(),
            knn_q: fx.f64s("knn_q").unwrap(),
            knn_k: fx.i32s("knn_k").unwrap(),
            knn_ub: fx.f64s("knn_ub").unwrap(),
            knn_d: fx.f64s("knn_d").unwrap(),
            knn_i: fx.i32s("knn_i").unwrap(),
            ball_case: fx.i32s("ball_case").unwrap(),
            ball_q: fx.f64s("ball_q").unwrap(),
            ball_r: fx.f64s("ball_r").unwrap(),
            ball_len: fx.i32s("ball_len").unwrap(),
            ball_i: fx.i32s("ball_i").unwrap(),
        }
    }

    #[derive(Debug, Default, PartialEq)]
    struct Totals {
        trees: usize,
        nodes: usize,
        knn: usize,
        knn_answers: usize,
        ball: usize,
        ball_answers: usize,
    }

    /// Every comparison, in file order; the first difference is named.
    fn check(g: &Golden) -> std::result::Result<Totals, String> {
        let mut t = Totals::default();
        let (mut po, mut no) = (0usize, 0usize);
        let mut trees = Vec::new();
        for (name, n, nn) in &g.cases {
            let pts: Vec<[f64; 2]> = (0..*n).map(|i| [g.pts[2 * (po + i)], g.pts[2 * (po + i) + 1]]).collect();
            let tree = KdTree::new(pts);
            for i in 0..*n {
                if tree.indices()[i] as i64 != g.indices[po + i] as i64 {
                    return Err(format!(
                        "case {name}: indices[{i}] = {} vs scipy {}",
                        tree.indices()[i],
                        g.indices[po + i]
                    ));
                }
            }
            if tree.nodes().len() != *nn {
                return Err(format!("case {name}: {} nodes vs scipy {nn}", tree.nodes().len()));
            }
            for (j, nd) in tree.nodes().iter().enumerate() {
                let (d, s, c) = (g.node_dim[no + j], g.node_split[no + j], g.node_children[no + j]);
                let split = if nd.split_dim == -1 { 0.0 } else { nd.split };
                if nd.split_dim != d as i64 || split.to_bits() != s.to_bits() || nd.end - nd.start != c as usize {
                    return Err(format!(
                        "case {name}: node {j} (pre-order) is dim {} split {:e} with {} points; scipy: dim {d} split {s:e} with {c}",
                        nd.split_dim,
                        split,
                        nd.end - nd.start
                    ));
                }
            }
            t.trees += 1;
            t.nodes += nn;
            po += n;
            no += nn;
            trees.push(tree);
        }
        let mut o = 0usize;
        for q in 0..g.knn_k.len() {
            let c = g.knn_case[q] as usize;
            let x = [g.knn_q[2 * q], g.knn_q[2 * q + 1]];
            let (k, ub) = (g.knn_k[q] as usize, g.knn_ub[q]);
            let got = trees[c].query(x, k, ub);
            for (j, &(d, i)) in got.iter().enumerate() {
                let (wd, wi) = (g.knn_d[o + j], g.knn_i[o + j]);
                if d.to_bits() != wd.to_bits() || i as i64 != wi as i64 {
                    return Err(format!(
                        "case {}: knn query {q} x={x:?} k={k} ub={ub:e}: answer {j} is ({d:e}, {i}); scipy ({wd:e}, {wi})",
                        g.cases[c].0
                    ));
                }
            }
            o += k;
            t.knn += 1;
            t.knn_answers += k;
        }
        assert_eq!(o, g.knn_i.len());
        let mut o = 0usize;
        for q in 0..g.ball_r.len() {
            let c = g.ball_case[q] as usize;
            let x = [g.ball_q[2 * q], g.ball_q[2 * q + 1]];
            let r = g.ball_r[q];
            let want = &g.ball_i[o..o + g.ball_len[q] as usize];
            let got = trees[c].query_ball_point(x, r);
            let first = got.iter().zip(want).position(|(&a, &b)| a as i64 != b as i64);
            if first.is_some() || got.len() != want.len() {
                let j = first.unwrap_or(got.len().min(want.len()));
                return Err(format!(
                    "case {}: ball query {q} x={x:?} r={r:e}: {} indices vs scipy {}; first difference at {j}: {:?} vs {:?}",
                    g.cases[c].0,
                    got.len(),
                    want.len(),
                    got.get(j),
                    want.get(j)
                ));
            }
            o += want.len();
            t.ball += 1;
            t.ball_answers += want.len();
        }
        Ok(t)
    }

    #[test]
    fn rust_matches_scipy_on_every_tree_and_answer() {
        let g = load();
        match check(&g) {
            Ok(t) => {
                assert_eq!(t.trees, g.cases.len());
                assert!(t.knn > 1000 && t.ball > 1000, "{t:?}");
                eprintln!("{t:?}");
            }
            Err(e) => panic!("first difference from scipy: {e}"),
        }
    }

    /// Negative controls: one changed answer, of each kind, is caught and named.
    #[test]
    fn a_perturbed_answer_is_caught() {
        let g = load();
        // a distance one ulp off
        let mut p = load();
        let j = g.knn_d.iter().position(|d| d.is_finite() && *d > 0.0).unwrap();
        p.knn_d[j] = f64::from_bits(p.knn_d[j].to_bits() + 1);
        let e = check(&p).unwrap_err();
        assert!(e.contains("knn query"), "{e}");
        // two tied neighbours exchanged (same distance, different index)
        let mut p = load();
        let j = (0..g.knn_d.len() - 1)
            .find(|&j| g.knn_d[j].is_finite() && g.knn_d[j] == g.knn_d[j + 1] && g.knn_i[j] != g.knn_i[j + 1])
            .expect("the fixture holds tied neighbours");
        p.knn_i.swap(j, j + 1);
        let e = check(&p).unwrap_err();
        assert!(e.contains("knn query"), "{e}");
        // a ball answer in another order (the same set)
        let mut p = load();
        let mut o = 0usize;
        let mut done = false;
        for q in 0..g.ball_len.len() {
            let l = g.ball_len[q] as usize;
            if l >= 2 && g.ball_i[o] != g.ball_i[o + 1] {
                p.ball_i.swap(o, o + 1);
                done = true;
                break;
            }
            o += l;
        }
        assert!(done);
        let e = check(&p).unwrap_err();
        assert!(e.contains("ball query"), "{e}");
        // the build's permutation
        let mut p = load();
        let n0: usize = g.cases.iter().take_while(|c| c.1 < 17).map(|c| c.1).sum();
        p.indices.swap(n0, n0 + 1);
        let e = check(&p).unwrap_err();
        assert!(e.contains("indices["), "{e}");
    }

    /// Building over 40k points and querying is fast (a release build: well under a second).
    #[test]
    fn large_tree_is_fast() {
        let mut s: u64 = 7;
        let mut r = || {
            s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (s >> 11) as f64 / (1u64 << 53) as f64 * 70000.0
        };
        let pts: Vec<[f64; 2]> = (0..40000).map(|_| [r(), r()]).collect();
        let t0 = std::time::Instant::now();
        let tree = KdTree::new(pts);
        let mut acc = 0usize;
        for _ in 0..20000 {
            let x = [r(), r()];
            acc += tree.query(x, 8, 3000.0).len();
            acc += tree.query_ball_point(x, 1000.0).len();
        }
        let el = t0.elapsed();
        eprintln!("40k build + 20k knn(k=8) + 20k ball(1 km): {el:?} ({acc})");
        assert!(el.as_secs_f64() < 20.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The libstdc++ ports must at least be correct selections, including the heap fallback.
    #[test]
    fn nth_element_selects() {
        let mut s: u64 = 12345;
        for len in [1usize, 2, 3, 4, 5, 17, 100, 1000] {
            for depth in [0usize, 1, 100] {
                let vals: Vec<f64> = (0..len)
                    .map(|_| {
                        s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                        ((s >> 33) % 7) as f64
                    })
                    .collect();
                let less = |a: usize, b: usize| vals[a] < vals[b];
                let nth = len / 2;
                let mut v: Vec<usize> = (0..len).collect();
                if len > 0 {
                    introselect(&mut v, nth, depth, &less);
                }
                let mut sorted = vals.clone();
                sorted.sort_by(f64::total_cmp);
                assert_eq!(vals[v[nth]], sorted[nth]);
                assert!(v[..nth].iter().all(|&i| vals[i] <= vals[v[nth]]));
                assert!(v[nth..].iter().all(|&i| vals[i] >= vals[v[nth]]));
                let mut p = v.clone();
                p.sort();
                assert_eq!(p, (0..len).collect::<Vec<_>>());
            }
        }
    }
}
